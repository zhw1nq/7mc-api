use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use moka::future::Cache;
use tokio::sync::{Mutex, watch};
use tokio::task::JoinHandle;
use twilight_gateway::{
    CloseFrame, ConfigBuilder, Event, EventTypeFlags, Intents, Shard, ShardId, StreamExt as _,
};
use twilight_model::gateway::payload::incoming::GuildCreate;
use twilight_model::gateway::payload::outgoing::{
    RequestGuildMembers, update_presence::UpdatePresencePayload,
};
use twilight_model::gateway::presence::{Activity, Presence, Status};
use twilight_model::id::Id;
use twilight_model::id::marker::GuildMarker;

use crate::features::discord::dto::{
    DiscordActivity, DiscordActivityAssets, DiscordActivityEmoji, DiscordActivityTimestamps,
    DiscordClientStatus, DiscordGatewayStatus, DiscordPresence,
};
use crate::infra::config::DiscordSettings;

type GatewayControl = Arc<Mutex<Option<(watch::Sender<bool>, JoinHandle<()>)>>>;

#[derive(Clone)]
pub struct DiscordGateway {
    settings: DiscordSettings,
    presence_cache: Cache<String, DiscordPresence>,
    connected: Arc<AtomicBool>,
    reconnect_attempts: Arc<AtomicU32>,
    control: GatewayControl,
}

impl DiscordGateway {
    pub fn new(settings: DiscordSettings, presence_cache_capacity: u64) -> Self {
        let capacity = presence_cache_capacity.max(1);
        let presence_cache = Cache::builder().max_capacity(capacity).build();
        Self {
            settings,
            presence_cache,
            connected: Arc::new(AtomicBool::new(false)),
            reconnect_attempts: Arc::new(AtomicU32::new(0)),
            control: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn get_presence(&self, user_id: &str) -> Option<DiscordPresence> {
        self.presence_cache.get(user_id).await
    }

    pub async fn status(&self) -> DiscordGatewayStatus {
        self.presence_cache.run_pending_tasks().await;
        DiscordGatewayStatus {
            connected: self.connected.load(Ordering::Acquire),
            presence_cache_size: self.presence_cache.entry_count(),
            reconnect_attempts: self.reconnect_attempts.load(Ordering::Acquire),
        }
    }

    pub async fn start(&self) {
        if !self.settings.gateway_enabled {
            tracing::info!("Discord Gateway disabled (DISCORD_GATEWAY_ENABLED=false)");
            return;
        }

        let Some(raw_token) = self.settings.bot_token.as_deref() else {
            tracing::warn!("DISCORD_BOT_TOKEN is not configured; skipping Discord Gateway");
            return;
        };
        let token = format_bot_token(raw_token);
        if token.is_empty() {
            return;
        }

        let target_guild_id = self
            .settings
            .guild_id
            .as_deref()
            .and_then(|raw| raw.trim().parse::<u64>().ok())
            .filter(|id| *id > 0)
            .map(Id::<GuildMarker>::new);

        let mut guard = self.control.lock().await;
        if guard.is_some() {
            return;
        }

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let gateway = self.clone();
        let handle = tokio::spawn(async move {
            gateway.run_loop(token, target_guild_id, shutdown_rx).await;
        });
        *guard = Some((shutdown_tx, handle));
    }

    pub async fn stop(&self) {
        let taken = self.control.lock().await.take();
        if let Some((shutdown_tx, handle)) = taken {
            let _ = shutdown_tx.send(true);
            let _ = handle.await;
        }
        self.connected.store(false, Ordering::Release);
    }

    async fn run_loop(
        self,
        token: String,
        target_guild_id: Option<Id<GuildMarker>>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        let intents = Intents::GUILDS | Intents::GUILD_PRESENCES | Intents::GUILD_MEMBERS;
        let builder = ConfigBuilder::new(token, intents);
        let builder = match UpdatePresencePayload::new(vec![], false, None, Status::Invisible) {
            Ok(presence) => builder.presence(presence),
            Err(_) => builder,
        };
        let mut shard = Shard::with_config(ShardId::ONE, builder.build());

        let wanted = EventTypeFlags::READY
            | EventTypeFlags::GUILD_CREATE
            | EventTypeFlags::MEMBER_CHUNK
            | EventTypeFlags::PRESENCE_UPDATE;

        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        shard.close(CloseFrame::NORMAL);
                        let _ = tokio::time::timeout(
                            Duration::from_millis(500),
                            drain_close_frame(&mut shard, wanted),
                        )
                        .await;
                        break;
                    }
                }
                item = shard.next_event(wanted) => {
                    let Some(result) = item else {
                        break;
                    };
                    match result {
                        Ok(event) => {
                            if let Some(guild_id) = self.handle_event(event, target_guild_id).await
                            {
                                request_guild_members(&shard, guild_id);
                            }
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "Discord Gateway receive error");
                        }
                    }
                }
            }
        }

        self.connected.store(false, Ordering::Release);
    }

    async fn handle_event(
        &self,
        event: Event,
        target_guild_id: Option<Id<GuildMarker>>,
    ) -> Option<Id<GuildMarker>> {
        match event {
            Event::Ready(_) => {
                self.connected.store(true, Ordering::Release);
                self.reconnect_attempts.store(0, Ordering::Release);
                tracing::info!("Discord Bot Gateway READY");
                target_guild_id
            }
            Event::GuildCreate(guild_create) => {
                if let GuildCreate::Available(guild) = *guild_create {
                    self.cache_presences(&guild.presences).await;
                    Some(guild.id)
                } else {
                    None
                }
            }
            Event::MemberChunk(chunk) => {
                self.cache_presences(&chunk.presences).await;
                None
            }
            Event::PresenceUpdate(presence_update) => {
                let mapped = map_twilight_presence(&presence_update.0);
                let user_id = presence_update.0.user.id().to_string();
                self.presence_cache.insert(user_id, mapped).await;
                None
            }
            Event::GatewayClose(_) => {
                self.connected.store(false, Ordering::Release);
                self.reconnect_attempts.fetch_add(1, Ordering::AcqRel);
                None
            }
            _ => None,
        }
    }

    async fn cache_presences(&self, presences: &[Presence]) {
        for presence in presences {
            let user_id = presence.user.id().to_string();
            self.presence_cache
                .insert(user_id, map_twilight_presence(presence))
                .await;
        }
    }
}

async fn drain_close_frame(shard: &mut Shard, wanted: EventTypeFlags) {
    while let Some(item) = shard.next_event(wanted).await {
        if matches!(item, Ok(Event::GatewayClose(_)) | Err(_)) {
            break;
        }
    }
}

fn request_guild_members(shard: &Shard, guild_id: Id<GuildMarker>) {
    let req = RequestGuildMembers::builder(guild_id)
        .presences(true)
        .query("", None);
    shard.command(&req);
}

fn format_bot_token(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("Bot ") {
        trimmed.to_owned()
    } else {
        format!("Bot {trimmed}")
    }
}

const fn status_as_str(status: Status) -> &'static str {
    match status {
        Status::Online => "online",
        Status::DoNotDisturb => "dnd",
        Status::Idle => "idle",
        Status::Invisible => "invisible",
        Status::Offline => "offline",
    }
}

fn map_twilight_presence(presence: &Presence) -> DiscordPresence {
    let client_status = DiscordClientStatus {
        desktop: presence
            .client_status
            .desktop
            .map(|s| status_as_str(s).to_owned()),
        mobile: presence
            .client_status
            .mobile
            .map(|s| status_as_str(s).to_owned()),
        web: presence
            .client_status
            .web
            .map(|s| status_as_str(s).to_owned()),
        embedded: None,
    };

    let activities = presence
        .activities
        .iter()
        .map(map_twilight_activity)
        .collect();

    DiscordPresence {
        status: status_as_str(presence.status).to_owned(),
        client_status: Some(client_status),
        activities,
    }
}

fn map_twilight_activity(act: &Activity) -> DiscordActivity {
    DiscordActivity {
        id: act.id.clone(),
        name: act.name.clone(),
        kind: u8::from(act.kind),
        state: act.state.clone(),
        details: act.details.clone(),
        created_at: act.created_at,
        timestamps: act.timestamps.as_ref().map(|ts| DiscordActivityTimestamps {
            start: ts.start,
            end: ts.end,
        }),
        assets: act.assets.as_ref().map(|assets| DiscordActivityAssets {
            large_image: assets.large_image.clone(),
            large_text: assets.large_text.clone(),
            small_image: assets.small_image.clone(),
            small_text: assets.small_text.clone(),
        }),
        emoji: act.emoji.as_ref().map(|emoji| DiscordActivityEmoji {
            id: emoji.id.clone(),
            name: Some(emoji.name.clone()),
            animated: emoji.animated,
        }),
    }
}
