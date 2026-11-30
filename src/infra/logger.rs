use std::fmt::{self, Write as _};

use chrono::Local;
use owo_colors::OwoColorize;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::registry::LookupSpan;

const CRATE_NAME: &str = env!("CARGO_CRATE_NAME");

pub fn init(is_production: bool, app_name: &str) {
    let filter = match EnvFilter::try_from_default_env() {
        Ok(env_filter) => env_filter,
        Err(_) if is_production => EnvFilter::new("http=warn,info"),
        Err(_) => EnvFilter::new(format!(
            "{CRATE_NAME}=debug,http=info,tower_http=warn,hyper=warn,sqlx=warn,info"
        )),
    };

    if is_production {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .with_current_span(true)
            .with_span_list(false)
            .flatten_event(true)
            .init();
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .event_format(PrettyDevFormatter {
                app_name: app_name.to_owned(),
            })
            .init();
    }
}

struct PrettyDevFormatter {
    app_name: String,
}

impl<S, N> FormatEvent<S, N> for PrettyDevFormatter
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let has_ansi = writer.has_ansi_escapes();
        let meta = event.metadata();
        let level = *meta.level();
        let now = Local::now().format("%H:%M:%S%.3f");

        if has_ansi {
            write!(writer, "{} ", now.bright_black())?;
        } else {
            write!(writer, "{now} ")?;
        }

        write_level(&mut writer, level, has_ansi)?;
        write_target(&mut writer, meta.target(), &self.app_name, has_ansi)?;

        if let Some(scope) = ctx.event_scope() {
            let mut spans = scope.from_root().peekable();
            if spans.peek().is_some() {
                write!(writer, " ")?;
                for (idx, span) in spans.enumerate() {
                    if idx > 0 {
                        write!(writer, ">")?;
                    }
                    let name = span.name();
                    if has_ansi {
                        write!(writer, "{}", name.bright_blue().bold())?;
                    } else {
                        write!(writer, "{name}")?;
                    }
                }
            }
        }

        let mut visitor = EventFieldCollector::default();
        event.record(&mut visitor);

        if let Some(message) = visitor.message {
            if has_ansi {
                match level {
                    Level::ERROR => write!(writer, " {}", message.bright_red().bold())?,
                    Level::WARN => write!(writer, " {}", message.bright_yellow().bold())?,
                    Level::INFO => write!(writer, " {}", message.bright_white().bold())?,
                    _ => write!(writer, " {}", message.white())?,
                }
            } else {
                write!(writer, " {message}")?;
            }
        }

        for (key, value) in visitor.fields {
            if has_ansi {
                write!(writer, " {}{}", key.bright_white(), "=".bright_black())?;
                if key == "error" {
                    write!(writer, "{}", value.bright_red())?;
                } else {
                    write!(writer, "{}", value.bright_cyan())?;
                }
            } else {
                write!(writer, " {key}={value}")?;
            }
        }

        writeln!(writer)
    }
}

fn write_target(
    writer: &mut Writer<'_>,
    target: &str,
    app_name: &str,
    has_ansi: bool,
) -> fmt::Result {
    let (prefix, suffix) = if target == CRATE_NAME {
        (app_name, "")
    } else if let Some(rest) = target
        .strip_prefix(CRATE_NAME)
        .and_then(|s| s.strip_prefix("::"))
    {
        (app_name, rest)
    } else {
        (target, "")
    };

    let sep = if suffix.is_empty() { "" } else { "::" };

    if !has_ansi {
        return write!(writer, " [{prefix}{sep}{suffix}]");
    }

    if target == "http" {
        write!(
            writer,
            " {}",
            format_args!("[{prefix}]").bright_blue().bold()
        )
    } else {
        write!(
            writer,
            " {}",
            format_args!("[{prefix}{sep}{suffix}]")
                .bright_magenta()
                .bold()
        )
    }
}

fn write_level(writer: &mut Writer<'_>, level: Level, has_ansi: bool) -> fmt::Result {
    if !has_ansi {
        return write!(writer, "{level:<5}");
    }

    match level {
        Level::ERROR => write!(writer, "{}", " ERROR ".on_bright_red().white().bold()),
        Level::WARN => write!(writer, "{}", " WARN  ".on_bright_yellow().black().bold()),
        Level::INFO => write!(writer, "{}", " INFO  ".on_bright_green().black().bold()),
        Level::DEBUG => write!(writer, "{}", " DEBUG ".on_bright_cyan().black().bold()),
        Level::TRACE => write!(writer, "{}", " TRACE ".on_bright_magenta().black().bold()),
    }
}

#[derive(Default)]
struct EventFieldCollector {
    message: Option<String>,
    fields: Vec<(&'static str, String)>,
}

impl Visit for EventFieldCollector {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(value.to_owned());
        } else {
            self.fields.push((field.name(), value.to_owned()));
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let mut rendered = String::new();
        let _ = write!(rendered, "{value:?}");
        if field.name() == "message" {
            self.message = Some(rendered);
        } else {
            self.fields.push((field.name(), rendered));
        }
    }
}
