use std::fmt::{self, Write as _};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, IsTerminal, Write as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result};
use chrono::{Local, NaiveDate, SecondsFormat};
use owo_colors::OwoColorize;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::filter::{LevelFilter, filter_fn};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, MakeWriter};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

use crate::infra::config::LoggingSettings;

const CRATE_NAME: &str = env!("CARGO_CRATE_NAME");
const LOG_CHANNEL_CAPACITY: usize = 8_192;

pub struct LogGuard {
    sender: Option<SyncSender<LogCommand>>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for LogGuard {
    fn drop(&mut self) {
        if let Some(tx) = self.sender.take() {
            let _ = tx.send(LogCommand::Shutdown);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Clone, Copy)]
enum LogStream {
    App,
    Http,
    Error,
}

enum LogCommand {
    Write {
        stream: LogStream,
        date: NaiveDate,
        bytes: Vec<u8>,
    },
    Shutdown,
}

#[derive(Clone)]
struct StreamMakeWriter {
    sender: SyncSender<LogCommand>,
    stream: LogStream,
}

struct StreamLineWriter {
    sender: SyncSender<LogCommand>,
    stream: LogStream,
    buffer: Vec<u8>,
}

impl<'a> MakeWriter<'a> for StreamMakeWriter {
    type Writer = StreamLineWriter;

    fn make_writer(&'a self) -> Self::Writer {
        StreamLineWriter {
            sender: self.sender.clone(),
            stream: self.stream,
            buffer: Vec::with_capacity(256),
        }
    }
}

impl io::Write for StreamLineWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let msg = LogCommand::Write {
            stream: self.stream,
            date: Local::now().date_naive(),
            bytes: std::mem::take(&mut self.buffer),
        };
        if let Err(TrySendError::Disconnected(_)) = self.sender.try_send(msg) {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "Log writer thread closed",
            ));
        }
        Ok(())
    }
}

impl Drop for StreamLineWriter {
    fn drop(&mut self) {
        let _ = io::Write::flush(self);
    }
}

struct DailyWriterState {
    dir: PathBuf,
    retention_days: u16,
    current_date: NaiveDate,
    app: Option<BufWriter<File>>,
    http: Option<BufWriter<File>>,
    error: Option<BufWriter<File>>,
}

impl DailyWriterState {
    fn open_stream(dir: &Path, date: NaiveDate, stream: LogStream) -> io::Result<BufWriter<File>> {
        let path = log_file_path(dir, date, stream);
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(BufWriter::new(file))
    }

    fn ensure_stream(
        &mut self,
        stream: LogStream,
        date: NaiveDate,
    ) -> io::Result<&mut BufWriter<File>> {
        if date != self.current_date {
            self.flush_all();
            self.app = None;
            self.http = None;
            self.error = None;
            self.current_date = date;
            cleanup_old_logs(&self.dir, date, self.retention_days);
        }

        let slot = match stream {
            LogStream::App => &mut self.app,
            LogStream::Http => &mut self.http,
            LogStream::Error => &mut self.error,
        };
        if slot.is_none() {
            *slot = Some(Self::open_stream(&self.dir, date, stream)?);
        }
        match slot.as_mut() {
            Some(writer) => Ok(writer),
            None => Err(io::Error::other("Missing log stream handle")),
        }
    }

    fn write_entry(&mut self, stream: LogStream, date: NaiveDate, bytes: &[u8]) {
        match self.ensure_stream(stream, date) {
            Ok(writer) => {
                if let Err(err) = writer.write_all(bytes).and_then(|()| writer.flush()) {
                    eprintln!("Log writer flush error: {err}");
                }
            }
            Err(err) => {
                eprintln!("Log writer open error: {err}");
            }
        }
    }

    fn flush_all(&mut self) {
        if let Some(writer) = &mut self.app {
            let _ = writer.flush();
        }
        if let Some(writer) = &mut self.http {
            let _ = writer.flush();
        }
        if let Some(writer) = &mut self.error {
            let _ = writer.flush();
        }
    }
}

pub fn init(is_production: bool, app_name: &str, settings: &LoggingSettings) -> Result<LogGuard> {
    let env_filter = build_env_filter(is_production, settings.http_access);
    let (file_sender, worker) = if settings.to_file {
        let (tx, handle) = start_file_writer(Path::new(&settings.dir), settings.retention_days)?;
        (Some(tx), Some(handle))
    } else {
        (None, None)
    };

    let stdout_is_tty = io::stdout().is_terminal();
    let stdout_layer = if is_production {
        tracing_subscriber::fmt::layer()
            .json()
            .with_ansi(false)
            .with_current_span(true)
            .with_span_list(false)
            .flatten_event(true)
            .boxed()
    } else {
        tracing_subscriber::fmt::layer()
            .with_ansi(stdout_is_tty)
            .event_format(PrettyDevFormatter {
                app_name: app_name.to_owned(),
            })
            .boxed()
    };

    let app_file_layer = file_sender.as_ref().map(|sender| {
        tracing_subscriber::fmt::layer()
            .json()
            .with_ansi(false)
            .with_current_span(true)
            .with_span_list(false)
            .flatten_event(true)
            .with_writer(StreamMakeWriter {
                sender: sender.clone(),
                stream: LogStream::App,
            })
    });
    let http_file_layer = file_sender.as_ref().map(|sender| {
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .event_format(HttpAccessFormatter)
            .with_writer(StreamMakeWriter {
                sender: sender.clone(),
                stream: LogStream::Http,
            })
            .with_filter(filter_fn(|meta| meta.target() == "http"))
    });
    let error_file_layer = file_sender.as_ref().map(|sender| {
        tracing_subscriber::fmt::layer()
            .json()
            .with_ansi(false)
            .with_current_span(true)
            .with_span_list(false)
            .flatten_event(true)
            .with_writer(StreamMakeWriter {
                sender: sender.clone(),
                stream: LogStream::Error,
            })
            .with_filter(LevelFilter::WARN)
    });

    tracing_subscriber::registry()
        .with(env_filter)
        .with(stdout_layer)
        .with(app_file_layer)
        .with(http_file_layer)
        .with(error_file_layer)
        .init();

    Ok(LogGuard {
        sender: file_sender,
        worker,
    })
}

fn start_file_writer(
    dir: &Path,
    retention_days: u16,
) -> Result<(SyncSender<LogCommand>, JoinHandle<()>)> {
    fs::create_dir_all(dir)
        .with_context(|| format!("Failed to create log directory {}", dir.display()))?;
    let today = Local::now().date_naive();
    cleanup_old_logs(dir, today, retention_days);

    let probe = DailyWriterState::open_stream(dir, today, LogStream::App)
        .with_context(|| format!("Failed to open log file in {}", dir.display()))?;

    let dir_buf = dir.to_path_buf();
    let (tx, rx) = mpsc::sync_channel::<LogCommand>(LOG_CHANNEL_CAPACITY);
    let worker_tx = tx.clone();
    let handle = thread::Builder::new()
        .name(String::from("log-writer"))
        .spawn(move || {
            let mut state = DailyWriterState {
                dir: dir_buf,
                retention_days,
                current_date: today,
                app: Some(probe),
                http: None,
                error: None,
            };
            while let Ok(cmd) = rx.recv() {
                match cmd {
                    LogCommand::Write {
                        stream,
                        date,
                        bytes,
                    } => {
                        state.write_entry(stream, date, &bytes);
                    }
                    LogCommand::Shutdown => break,
                }
            }
            state.flush_all();
        })
        .context("Failed to spawn log writer thread")?;

    drop(worker_tx);
    Ok((tx, handle))
}

fn build_env_filter(is_production: bool, http_access: bool) -> EnvFilter {
    if let Ok(env_filter) = EnvFilter::try_from_default_env() {
        return env_filter;
    }
    let http_directive = if http_access {
        "http=info"
    } else {
        "http=warn"
    };
    if is_production {
        EnvFilter::new(format!("{http_directive},info"))
    } else {
        EnvFilter::new(format!(
            "{CRATE_NAME}=debug,{http_directive},tower_http=warn,hyper=warn,sqlx=warn,info"
        ))
    }
}

fn log_file_path(dir: &Path, date: NaiveDate, stream: LogStream) -> PathBuf {
    let date_text = date.format("%Y-%m-%d");
    let filename = match stream {
        LogStream::App => format!("app-{date_text}.jsonl"),
        LogStream::Http => format!("http-{date_text}.log"),
        LogStream::Error => format!("error-{date_text}.jsonl"),
    };
    dir.join(filename)
}

fn extract_log_date(file_name: &str) -> Option<NaiveDate> {
    let date_part = file_name
        .strip_prefix("app-")
        .and_then(|s| s.strip_suffix(".jsonl"))
        .or_else(|| {
            file_name
                .strip_prefix("error-")
                .and_then(|s| s.strip_suffix(".jsonl"))
        })
        .or_else(|| {
            file_name
                .strip_prefix("http-")
                .and_then(|s| s.strip_suffix(".log"))
        })?;
    NaiveDate::parse_from_str(date_part, "%Y-%m-%d").ok()
}

fn cleanup_old_logs(dir: &Path, today: NaiveDate, retention_days: u16) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let max_age = i64::from(retention_days);
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(file_date) = extract_log_date(name) else {
            continue;
        };
        if today.signed_duration_since(file_date).num_days() >= max_age {
            let _ = fs::remove_file(path);
        }
    }
}

struct HttpAccessFormatter;

impl<S, N> FormatEvent<S, N> for HttpAccessFormatter
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let level = *event.metadata().level();
        let timestamp = Local::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut visitor = EventFieldCollector::default();
        event.record(&mut visitor);

        write!(writer, "{timestamp} {level:<5}")?;
        if let Some(message) = visitor.message {
            write!(writer, " {message}")?;
        }
        for (key, value) in visitor.fields {
            write!(writer, " {key}={value}")?;
        }
        writeln!(writer)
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
        write_spans(&mut writer, ctx, has_ansi)?;

        let mut visitor = EventFieldCollector::default();
        event.record(&mut visitor);
        write_event_fields(&mut writer, level, visitor, has_ansi)?;

        writeln!(writer)
    }
}

fn write_spans<S, N>(
    writer: &mut Writer<'_>,
    ctx: &FmtContext<'_, S, N>,
    has_ansi: bool,
) -> fmt::Result
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    let Some(scope) = ctx.event_scope() else {
        return Ok(());
    };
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
    Ok(())
}

fn write_event_fields(
    writer: &mut Writer<'_>,
    level: Level,
    visitor: EventFieldCollector,
    has_ansi: bool,
) -> fmt::Result {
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
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_log_date_parses_known_prefixes_and_rejects_unrelated_files() {
        assert_eq!(
            extract_log_date("app-2026-12-02.jsonl"),
            NaiveDate::from_ymd_opt(2026, 12, 2)
        );
        assert_eq!(
            extract_log_date("http-2026-12-02.log"),
            NaiveDate::from_ymd_opt(2026, 12, 2)
        );
        assert_eq!(
            extract_log_date("error-2026-12-02.jsonl"),
            NaiveDate::from_ymd_opt(2026, 12, 2)
        );
        assert_eq!(extract_log_date("random-2026-12-02.log"), None);
        assert_eq!(extract_log_date("http-invalid.log"), None);
    }

    #[test]
    fn cleanup_old_logs_removes_only_expired_stream_files() {
        let unique = format!("7mc-log-test-{}", std::process::id());
        let dir = std::env::temp_dir().join(unique);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let today = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let expired = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let fresh = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();

        let expired_http = log_file_path(&dir, expired, LogStream::Http);
        let fresh_app = log_file_path(&dir, fresh, LogStream::App);
        let unrelated = dir.join("notes.txt");

        File::create(&expired_http).unwrap();
        File::create(&fresh_app).unwrap();
        File::create(&unrelated).unwrap();

        cleanup_old_logs(&dir, today, 14);

        assert!(!expired_http.exists());
        assert!(fresh_app.exists());
        assert!(unrelated.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn daily_writer_persists_all_streams_and_flushes_on_guard_drop() {
        let unique = format!("7mc-log-streams-{}", std::process::id());
        let dir = std::env::temp_dir().join(unique);
        let _ = fs::remove_dir_all(&dir);

        let (tx, worker) = start_file_writer(&dir, 14).unwrap();
        let guard = LogGuard {
            sender: Some(tx.clone()),
            worker: Some(worker),
        };

        for (stream, line) in [
            (LogStream::App, b"{\"msg\":\"app-ok\"}\n".as_slice()),
            (
                LogStream::Http,
                b"2026-12-02 INFO client_ip=1.1.1.1\n".as_slice(),
            ),
            (LogStream::Error, b"{\"level\":\"ERROR\"}\n".as_slice()),
        ] {
            let maker = StreamMakeWriter {
                sender: tx.clone(),
                stream,
            };
            let mut writer = maker.make_writer();
            io::Write::write_all(&mut writer, line).unwrap();
            io::Write::flush(&mut writer).unwrap();
        }

        drop(guard);

        let today = Local::now().date_naive();
        let app_text = fs::read_to_string(log_file_path(&dir, today, LogStream::App)).unwrap();
        let http_text = fs::read_to_string(log_file_path(&dir, today, LogStream::Http)).unwrap();
        let error_text = fs::read_to_string(log_file_path(&dir, today, LogStream::Error)).unwrap();

        assert!(app_text.contains("app-ok"));
        assert!(http_text.contains("client_ip=1.1.1.1"));
        assert!(error_text.contains("ERROR"));

        let _ = fs::remove_dir_all(&dir);
    }
}
