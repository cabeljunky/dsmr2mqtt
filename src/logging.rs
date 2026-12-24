//! Logging: the level can change while running, and some extra logging can
//! be switched on separately (see [`crate::config::LogSettings`]).

use std::sync::RwLock;
use std::time::{Duration, Instant};

use log::{LevelFilter, Log, Metadata, Record};

use crate::config::LogSettings;

/// Where records also go when the log is exported (see [`crate::otel`]).
static OTEL: RwLock<Option<Box<dyn Log>>> = RwLock::new(None);

/// Writes to stderr, and the program's own records to OpenTelemetry when on.
struct Fanout {
    stderr: env_logger::Logger,
}

/// Only this program's records are exported: those of the exporter's own
/// HTTP client would cause more records while exporting.
fn exported(target: &str) -> bool {
    target == "dsmr2mqtt" || target.starts_with("dsmr2mqtt::")
}

impl Log for Fanout {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.stderr.enabled(metadata) || exported(metadata.target())
    }

    fn log(&self, record: &Record) {
        if self.stderr.matches(record) {
            self.stderr.log(record);
        }
        if exported(record.target())
            && let Ok(otel) = OTEL.read()
            && let Some(otel) = otel.as_ref()
        {
            otel.log(record);
        }
    }

    fn flush(&self) {
        self.stderr.flush();
        if let Ok(otel) = OTEL.read()
            && let Some(otel) = otel.as_ref()
        {
            otel.flush();
        }
    }
}

/// Start logging. With `RUST_LOG` set, it decides what is logged, as usual;
/// otherwise this program logs at the configured level and libraries only
/// warnings.
pub fn init() {
    let mut builder = env_logger::Builder::new();
    builder.format_timestamp_secs();
    match std::env::var("RUST_LOG") {
        Ok(filter) if !filter.is_empty() => {
            builder.parse_filters(&filter);
        }
        _ => {
            builder.filter_level(LevelFilter::Warn).filter_module("dsmr2mqtt", LevelFilter::Trace);
        }
    }
    let stderr = builder.build();
    let level = stderr.filter();
    if log::set_boxed_logger(Box::new(Fanout { stderr })).is_ok() {
        log::set_max_level(level);
    }
}

/// Also send the log to `logger` (an OpenTelemetry bridge), or stop that with `None`.
pub fn set_otel(logger: Option<Box<dyn Log>>) {
    if let Ok(mut otel) = OTEL.write() {
        *otel = logger;
    }
}

/// Apply the logging settings. Can be called again at any time.
pub fn apply(settings: &LogSettings) {
    log::set_max_level(settings.level);
}

/// Counts what happened, for the periodic summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statistics {
    pub telegrams: u64,
    pub rejected: u64,
    pub parse_errors: u64,
    pub messages: u64,
    pub dropped: u64,
    since: Instant,
}

impl Default for Statistics {
    fn default() -> Self {
        Self::new(Instant::now())
    }
}

impl Statistics {
    pub fn new(now: Instant) -> Self {
        Self { telegrams: 0, rejected: 0, parse_errors: 0, messages: 0, dropped: 0, since: now }
    }

    /// The summary line, and the counters start again, if `interval` has
    /// passed since the last summary.
    pub fn summary(&mut self, interval: Duration, now: Instant, connected: bool) -> Option<String> {
        let elapsed = now.duration_since(self.since);
        if elapsed < interval {
            return None;
        }
        let line = format!(
            "Last {}s: {} telegrams ({} rejected, {} with parse errors), {} messages ({} dropped), MQTT {}",
            elapsed.as_secs(),
            self.telegrams,
            self.rejected,
            self.parse_errors,
            self.messages,
            self.dropped,
            if connected { "connected" } else { "disconnected" }
        );
        *self = Self::new(now);
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_own_records_are_exported() {
        assert!(exported("dsmr2mqtt") && exported("dsmr2mqtt::mqtt"));
        assert!(!exported("reqwest") && !exported("dsmr2mqtt_other") && !exported("opentelemetry_sdk"));
    }

    #[test]
    fn level_can_change() {
        let mut s =
            LogSettings { level: LevelFilter::Debug, telegrams: false, messages: false, statistics_interval: None };
        apply(&s);
        assert_eq!(log::max_level(), LevelFilter::Debug);
        s.level = LevelFilter::Error;
        apply(&s);
        assert_eq!(log::max_level(), LevelFilter::Error);
    }

    #[test]
    fn summary_after_interval() {
        let start = Instant::now();
        let mut stats = Statistics::new(start);
        stats.telegrams = 10;
        stats.rejected = 1;
        stats.messages = 300;
        stats.dropped = 2;
        let interval = Duration::from_secs(60);
        assert_eq!(stats.summary(interval, start + Duration::from_secs(59), true), None);

        let line = stats.summary(interval, start + Duration::from_secs(60), true).unwrap();
        assert_eq!(
            line,
            "Last 60s: 10 telegrams (1 rejected, 0 with parse errors), 300 messages (2 dropped), MQTT connected"
        );
        assert_eq!(stats.telegrams, 0, "counters start again");

        let line = stats.summary(interval, start + Duration::from_secs(120), false).unwrap();
        assert!(line.ends_with("MQTT disconnected"), "{line}");
    }
}
