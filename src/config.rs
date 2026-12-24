//! Settings: from a TOML config file, the command line and environment
//! variables, and defaults.
//!
//! A value given on the command line (or with its `DSMR_*` environment
//! variable) wins over the config file, which wins over the default. The
//! config file is watched: when it changes, the settings are worked out again
//! and the program switches to them without restarting.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use chrono_tz::Tz;
use log::LevelFilter;
use serde::Deserialize;

use crate::mqtt::MqttConfig;
use crate::otel::{self, OtelSettings};
use crate::publisher::Format;

pub const DEFAULT_DEVICE: &str = "/dev/ttyUSB0";
pub const DEFAULT_MQTT_HOST: &str = "localhost";
pub const DEFAULT_MQTT_PORT: u16 = 1883;
pub const DEFAULT_MQTT_TLS_PORT: u16 = 8883;
pub const DEFAULT_TOPIC_PREFIX: &str = "dsmr";
pub const DEFAULT_TIMEZONE: Tz = chrono_tz::Europe::Amsterdam;
pub const DEFAULT_HEALTH_LISTEN: &str = "0.0.0.0:8080";
/// DSMR 4 and older send a telegram every 10 seconds, DSMR 5 every second.
pub const DEFAULT_TELEGRAM_TIMEOUT: Duration = Duration::from_secs(60);

/// Everything that can be set, each value optional. Used both for the
/// config file and for what the command line sets.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Partial {
    pub serial: SerialSection,
    pub mqtt: MqttSection,
    pub output: OutputSection,
    pub logging: LoggingSection,
    pub health: HealthSection,
    pub opentelemetry: OtelSection,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SerialSection {
    /// Serial device of the P1 port, or a file with recorded telegrams.
    pub device: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MqttSection {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub client_id: Option<String>,
    pub topic_prefix: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    /// File holding the password (e.g. a Docker or Kubernetes secret).
    pub password_file: Option<String>,
    /// Use TLS. Implied by `ca`; without `ca` the system's root certificates are trusted.
    pub tls: Option<bool>,
    /// CA certificate (PEM) of the broker.
    pub ca: Option<String>,
    /// Client certificate (PEM), for brokers that require one.
    pub cert: Option<String>,
    /// Private key (PEM) of the client certificate.
    pub key: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OutputSection {
    pub format: Option<Format>,
    pub timezone: Option<Tz>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LoggingSection {
    /// error, warn, info, debug or trace
    pub level: Option<String>,
    /// Log every telegram read from the meter.
    pub telegrams: Option<bool>,
    /// Log every MQTT message sent.
    pub messages: Option<bool>,
    /// Log a summary every this many seconds; 0 turns it off.
    pub statistics_interval: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HealthSection {
    /// Address of the health checks, e.g. "0.0.0.0:8080"; "off" for none.
    pub listen: Option<String>,
    /// Not ready when no telegram came for this many seconds.
    pub telegram_timeout: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OtelSection {
    /// Export to OpenTelemetry. On by default when an endpoint is set (here
    /// or with OTEL_EXPORTER_OTLP_ENDPOINT).
    pub enabled: Option<bool>,
    /// Base URL of the OTLP/HTTP collector, e.g. "http://collector:4318".
    pub endpoint: Option<String>,
    /// Send metrics every this many seconds.
    pub interval: Option<u64>,
    /// Send the log too.
    pub logs: Option<bool>,
    /// HTTP headers, e.g. for an API key.
    pub headers: Option<BTreeMap<String, String>>,
    pub service_name: Option<String>,
}

impl Partial {
    /// Read a config file.
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("in {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        Ok(toml::from_str(text)?)
    }
}

/// The settings in use, with every value worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub device: String,
    pub mqtt: MqttConfig,
    pub topic_prefix: String,
    pub format: Format,
    pub timezone: Tz,
    pub logging: LogSettings,
    pub health: HealthSettings,
    /// `None`: no export.
    pub otel: Option<OtelSettings>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthSettings {
    /// `None`: no health checks.
    pub listen: Option<String>,
    pub telegram_timeout: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogSettings {
    pub level: LevelFilter,
    pub telegrams: bool,
    pub messages: bool,
    /// `None`: no statistics.
    pub statistics_interval: Option<Duration>,
}

impl Settings {
    /// Combine what the command line sets (`cli`) with the config file
    /// (`file`) and the defaults.
    pub fn resolve(cli: &Partial, file: &Partial) -> Result<Self> {
        Self::resolve_with(cli, file, |name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
    }

    /// [`Self::resolve`], with `env_set` telling which environment variables are set.
    pub fn resolve_with(cli: &Partial, file: &Partial, env_set: impl Fn(&str) -> bool) -> Result<Self> {
        macro_rules! pick {
            ($section:ident . $field:ident) => {
                cli.$section.$field.clone().or_else(|| file.$section.$field.clone())
            };
        }

        let ca = pick!(mqtt.ca);
        let tls = pick!(mqtt.tls).unwrap_or(false) || ca.is_some();
        let default_port = if tls { DEFAULT_MQTT_TLS_PORT } else { DEFAULT_MQTT_PORT };

        // A password given directly wins over a password file at the same level.
        let password = match (&cli.mqtt.password, &cli.mqtt.password_file) {
            (Some(p), _) => Some(p.clone()),
            (None, Some(f)) => Some(read_password(f)?),
            (None, None) => match (&file.mqtt.password, &file.mqtt.password_file) {
                (Some(p), _) => Some(p.clone()),
                (None, Some(f)) => Some(read_password(f)?),
                (None, None) => None,
            },
        };

        let level = match pick!(logging.level) {
            Some(l) => LevelFilter::from_str(&l)
                .map_err(|_| anyhow::anyhow!("unknown log level {l:?} (error, warn, info, debug, trace)"))?,
            None => LevelFilter::Info,
        };

        let positive = |name: &str, v: Option<u64>, default: Duration| match v {
            Some(0) => bail!("{name} must be more than 0 seconds"),
            Some(s) => Ok(Duration::from_secs(s)),
            None => Ok(default),
        };
        let health = HealthSettings {
            listen: Self::health_listen(cli, file),
            telegram_timeout: positive(
                "health.telegram_timeout",
                pick!(health.telegram_timeout),
                DEFAULT_TELEGRAM_TIMEOUT,
            )?,
        };

        let endpoint = pick!(opentelemetry.endpoint);
        let otel_default = endpoint.is_some() || otel::ENDPOINT_VARIABLES.iter().any(|v| env_set(v));
        let otel = if pick!(opentelemetry.enabled).unwrap_or(otel_default) {
            if let Some(e) = &endpoint
                && !(e.starts_with("http://") || e.starts_with("https://"))
            {
                bail!("opentelemetry.endpoint {e:?} must start with http:// or https://");
            }
            Some(OtelSettings {
                endpoint,
                interval: positive("opentelemetry.interval", pick!(opentelemetry.interval), otel::DEFAULT_INTERVAL)?,
                logs: pick!(opentelemetry.logs).unwrap_or(false),
                headers: pick!(opentelemetry.headers).unwrap_or_default(),
                service_name: pick!(opentelemetry.service_name),
            })
        } else {
            None
        };

        let settings = Settings {
            device: pick!(serial.device).unwrap_or_else(|| DEFAULT_DEVICE.to_string()),
            mqtt: MqttConfig {
                host: pick!(mqtt.host).unwrap_or_else(|| DEFAULT_MQTT_HOST.to_string()),
                port: pick!(mqtt.port).unwrap_or(default_port),
                client_id: pick!(mqtt.client_id).unwrap_or_else(|| format!("dsmr2mqtt-{}", std::process::id())),
                username: pick!(mqtt.username),
                password,
                tls,
                ca,
                cert: pick!(mqtt.cert),
                key: pick!(mqtt.key),
            },
            topic_prefix: pick!(mqtt.topic_prefix).unwrap_or_else(|| DEFAULT_TOPIC_PREFIX.to_string()),
            format: pick!(output.format).unwrap_or_default(),
            timezone: pick!(output.timezone).unwrap_or(DEFAULT_TIMEZONE),
            logging: LogSettings {
                level,
                telegrams: pick!(logging.telegrams).unwrap_or(false),
                messages: pick!(logging.messages).unwrap_or(false),
                statistics_interval: pick!(logging.statistics_interval).filter(|&s| s > 0).map(Duration::from_secs),
            },
            health,
            otel,
        };
        settings.mqtt.validate()?;
        Ok(settings)
    }

    /// Where the health checks listen, `None` for nowhere. Needs only the
    /// health settings, so `dsmr2mqtt probe` works whatever else is set.
    pub fn health_listen(cli: &Partial, file: &Partial) -> Option<String> {
        let listen = cli.health.listen.clone().or_else(|| file.health.listen.clone());
        match listen.as_deref().map(str::trim) {
            None => Some(DEFAULT_HEALTH_LISTEN.to_string()),
            Some("" | "off" | "false" | "none") => None,
            Some(l) => Some(l.to_string()),
        }
    }

    /// Short names of the parts that differ, for logging.
    pub fn changes(&self, new: &Settings) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if self.device != new.device {
            changed.push("serial device");
        }
        if self.mqtt != new.mqtt {
            changed.push("MQTT connection");
        }
        if (&self.topic_prefix, self.format, self.timezone) != (&new.topic_prefix, new.format, new.timezone) {
            changed.push("output");
        }
        if self.logging != new.logging {
            changed.push("logging");
        }
        if self.health != new.health {
            changed.push("health checks");
        }
        if self.otel != new.otel {
            changed.push("OpenTelemetry");
        }
        changed
    }
}

fn read_password(path: &str) -> Result<String> {
    let text = fs::read_to_string(path).with_context(|| format!("reading MQTT password file {path}"))?;
    let password = text.trim_end_matches(['\r', '\n']);
    if password.is_empty() {
        bail!("MQTT password file {path} is empty");
    }
    Ok(password.to_string())
}

/// Notices when the config file changes, checking at most every `interval`.
pub struct ConfigWatcher {
    path: PathBuf,
    interval: Duration,
    last_check: Instant,
    last_text: Option<String>,
}

impl ConfigWatcher {
    /// `current` is the text the settings in use were read from.
    pub fn new(path: impl Into<PathBuf>, interval: Duration, current: Option<String>) -> Self {
        Self { path: path.into(), interval, last_check: Instant::now(), last_text: current }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The new contents, parsed, if the file changed since the last call.
    /// A file that cannot be read or parsed is reported once per change.
    pub fn poll(&mut self) -> Option<Result<Partial>> {
        if self.last_check.elapsed() < self.interval {
            return None;
        }
        self.check()
    }

    /// Like [`Self::poll`], without waiting for the interval.
    pub fn check(&mut self) -> Option<Result<Partial>> {
        self.last_check = Instant::now();
        let text = match fs::read_to_string(&self.path) {
            Ok(t) => Some(t),
            // A file being replaced may be missing for a moment: wait for it.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(e) => {
                let err = anyhow::Error::new(e).context(format!("reading {}", self.path.display()));
                return Some(Err(err));
            }
        };
        if text == self.last_text {
            return None;
        }
        self.last_text = text;
        let text = self.last_text.as_deref().unwrap_or_default();
        Some(Partial::parse(text).with_context(|| format!("in {}", self.path.display())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str, content: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dsmr2mqtt-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn defaults() {
        let s = Settings::resolve(&Partial::default(), &Partial::default()).unwrap();
        assert_eq!(s.device, "/dev/ttyUSB0");
        assert_eq!((s.mqtt.host.as_str(), s.mqtt.port, s.mqtt.tls), ("localhost", 1883, false));
        assert_eq!(s.topic_prefix, "dsmr");
        assert_eq!(s.format, Format::DsmrReader);
        assert_eq!(s.timezone, chrono_tz::Europe::Amsterdam);
        assert_eq!(
            s.logging,
            LogSettings { level: LevelFilter::Info, telegrams: false, messages: false, statistics_interval: None }
        );
    }

    #[test]
    fn full_config_file() {
        let file = Partial::parse(
            r#"
            [serial]
            device = "/dev/ttyAMA0"

            [mqtt]
            host = "broker.lan"
            port = 1884
            client_id = "meter"
            topic_prefix = "home/dsmr"
            username = "dsmr"
            password = "secret"

            [output]
            format = "legacy"
            timezone = "Europe/Brussels"

            [logging]
            level = "debug"
            telegrams = true
            messages = true
            statistics_interval = 300
            "#,
        )
        .unwrap();
        let s = Settings::resolve(&Partial::default(), &file).unwrap();
        assert_eq!(s.device, "/dev/ttyAMA0");
        assert_eq!((s.mqtt.host.as_str(), s.mqtt.port, s.mqtt.client_id.as_str()), ("broker.lan", 1884, "meter"));
        assert_eq!((s.mqtt.username.as_deref(), s.mqtt.password.as_deref()), (Some("dsmr"), Some("secret")));
        assert_eq!(s.topic_prefix, "home/dsmr");
        assert_eq!((s.format, s.timezone), (Format::Legacy, chrono_tz::Europe::Brussels));
        assert_eq!(s.logging.level, LevelFilter::Debug);
        assert!(s.logging.telegrams && s.logging.messages);
        assert_eq!(s.logging.statistics_interval, Some(Duration::from_secs(300)));
    }

    #[test]
    fn health_settings() {
        let s = Settings::resolve(&Partial::default(), &Partial::default()).unwrap();
        assert_eq!(
            s.health,
            HealthSettings { listen: Some("0.0.0.0:8080".into()), telegram_timeout: Duration::from_secs(60) }
        );
        let file = Partial::parse("[health]\nlisten = \"off\"\ntelegram_timeout = 30").unwrap();
        let s = Settings::resolve(&Partial::default(), &file).unwrap();
        assert_eq!(s.health, HealthSettings { listen: None, telegram_timeout: Duration::from_secs(30) });
        let mut cli = Partial::default();
        cli.health.listen = Some("127.0.0.1:9000".into());
        assert_eq!(Settings::health_listen(&cli, &file).as_deref(), Some("127.0.0.1:9000"));
        let zero = Partial::parse("[health]\ntelegram_timeout = 0").unwrap();
        assert!(Settings::resolve(&Partial::default(), &zero).is_err());
    }

    #[test]
    fn opentelemetry_settings() {
        let none = |_: &str| false;
        let resolve = |text: &str, env: &dyn Fn(&str) -> bool| {
            Settings::resolve_with(&Partial::default(), &Partial::parse(text).unwrap(), env)
        };
        assert_eq!(resolve("", &none).unwrap().otel, None, "off without an endpoint");

        let o = resolve(
            "[opentelemetry]\nendpoint = \"http://c:4318\"\ninterval = 15\nlogs = true\nheaders = { authorization = \"Bearer x\" }",
            &none,
        )
        .unwrap()
        .otel
        .unwrap();
        assert_eq!(o.endpoint.as_deref(), Some("http://c:4318"));
        assert_eq!((o.interval, o.logs), (Duration::from_secs(15), true));
        assert_eq!(o.headers["authorization"], "Bearer x");

        let from_env = |v: &str| v == "OTEL_EXPORTER_OTLP_ENDPOINT";
        let o = resolve("", &from_env).unwrap().otel.unwrap();
        assert_eq!(
            (o.endpoint, o.interval, o.logs),
            (None, Duration::from_secs(60), false),
            "the SDK reads the variable"
        );
        assert_eq!(resolve("[opentelemetry]\nenabled = false", &from_env).unwrap().otel, None);
        assert!(resolve("[opentelemetry]\nenabled = true", &none).unwrap().otel.is_some(), "default endpoint");

        assert!(resolve("[opentelemetry]\nendpoint = \"collector:4318\"", &none).is_err(), "needs a scheme");
        assert!(resolve("[opentelemetry]\nendpoint = \"http://c\"\ninterval = 0", &none).is_err());
    }

    #[test]
    fn command_line_wins_over_file() {
        let file = Partial::parse("[mqtt]\nhost = \"file\"\nport = 1\n[logging]\nlevel = \"warn\"").unwrap();
        let mut cli = Partial::default();
        cli.mqtt.host = Some("cli".into());
        cli.logging.level = Some("trace".into());
        let s = Settings::resolve(&cli, &file).unwrap();
        assert_eq!((s.mqtt.host.as_str(), s.mqtt.port), ("cli", 1));
        assert_eq!(s.logging.level, LevelFilter::Trace);
    }

    #[test]
    fn rejects_mistakes() {
        assert!(Partial::parse("[mqtt]\nhots = \"x\"").is_err(), "unknown key");
        assert!(Partial::parse("[mqtt]\nport = \"x\"").is_err(), "wrong type");
        assert!(Partial::parse("[output]\nformat = \"xml\"").is_err());
        assert!(Partial::parse("[output]\ntimezone = \"Mars/Base\"").is_err());
        let file = Partial::parse("[logging]\nlevel = \"loud\"").unwrap();
        assert!(Settings::resolve(&Partial::default(), &file).is_err());
    }

    #[test]
    fn tls_settings() {
        let file = Partial::parse("[mqtt]\ntls = true").unwrap();
        let s = Settings::resolve(&Partial::default(), &file).unwrap();
        assert!(s.mqtt.tls);
        assert_eq!(s.mqtt.port, 8883, "TLS default port");

        let file = Partial::parse("[mqtt]\nca = \"/certs/ca.crt\"\ncert = \"/c.crt\"\nkey = \"/c.key\"").unwrap();
        let s = Settings::resolve(&Partial::default(), &file).unwrap();
        assert!(s.mqtt.tls, "a CA implies TLS");
        assert_eq!(s.mqtt.cert.as_deref(), Some("/c.crt"));

        let file = Partial::parse("[mqtt]\ncert = \"/c.crt\"").unwrap();
        assert!(Settings::resolve(&Partial::default(), &file).is_err(), "certificate without key");
        let file = Partial::parse("[mqtt]\npassword = \"x\"").unwrap();
        assert!(Settings::resolve(&Partial::default(), &file).is_err(), "password without user");
    }

    #[test]
    fn password_file() {
        let path = temp_file("password", "s3cret\n");
        let file = Partial::parse(&format!("[mqtt]\nusername = \"u\"\npassword_file = {:?}", path)).unwrap();
        let s = Settings::resolve(&Partial::default(), &file).unwrap();
        assert_eq!(s.mqtt.password.as_deref(), Some("s3cret"));

        let empty = temp_file("empty-password", "\n");
        let file = Partial::parse(&format!("[mqtt]\nusername = \"u\"\npassword_file = {:?}", empty)).unwrap();
        assert!(Settings::resolve(&Partial::default(), &file).is_err());

        let file = Partial::parse("[mqtt]\nusername = \"u\"\npassword_file = \"/does/not/exist\"").unwrap();
        assert!(Settings::resolve(&Partial::default(), &file).is_err());
    }

    #[test]
    fn statistics_zero_is_off() {
        let file = Partial::parse("[logging]\nstatistics_interval = 0").unwrap();
        assert_eq!(Settings::resolve(&Partial::default(), &file).unwrap().logging.statistics_interval, None);
    }

    #[test]
    fn changes_are_named() {
        let a = Settings::resolve(&Partial::default(), &Partial::default()).unwrap();
        let mut b = a.clone();
        assert!(a.changes(&b).is_empty());
        b.mqtt.port = 1;
        b.logging.messages = true;
        b.format = Format::Legacy;
        assert_eq!(a.changes(&b), vec!["MQTT connection", "output", "logging"]);
    }

    #[test]
    fn watcher_reports_each_change_once() {
        let path = temp_file("watch.toml", "[mqtt]\nport = 1\n");
        let mut w = ConfigWatcher::new(&path, Duration::ZERO, Some("[mqtt]\nport = 1\n".into()));
        assert!(w.check().is_none(), "unchanged");

        fs::write(&path, "[mqtt]\nport = 2\n").unwrap();
        let changed = w.check().unwrap().unwrap();
        assert_eq!(changed.mqtt.port, Some(2));
        assert!(w.check().is_none(), "reported once");

        fs::write(&path, "[mqtt\n").unwrap();
        assert!(w.check().unwrap().is_err(), "broken file");
        assert!(w.check().is_none(), "broken file reported once");

        fs::remove_file(&path).unwrap();
        assert!(w.check().is_none(), "missing file: wait for it to come back");
    }

    #[test]
    fn watcher_waits_for_interval() {
        let path = temp_file("interval.toml", "");
        let mut w = ConfigWatcher::new(&path, Duration::from_secs(3600), None);
        fs::write(&path, "[mqtt]\nport = 3\n").unwrap();
        assert!(w.poll().is_none(), "too soon");
        assert!(w.check().is_some());
    }
}
