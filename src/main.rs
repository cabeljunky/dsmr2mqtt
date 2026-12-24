use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use chrono_tz::Tz;
use clap::{Parser, Subcommand};
use log::{debug, error, info, warn};

use dsmr2mqtt::config::{ConfigWatcher, Partial, Settings};
use dsmr2mqtt::data::MeterData;
use dsmr2mqtt::health::{self, Check, Health, HealthServer};
use dsmr2mqtt::logging::{self, Statistics};
use dsmr2mqtt::mqtt::Mqtt;
use dsmr2mqtt::otel::Otel;
use dsmr2mqtt::publisher::{Format, Publisher};
use dsmr2mqtt::reader::{ReadOutcome, TelegramReader};
use dsmr2mqtt::source::{READ_TIMEOUT, Source};
use dsmr2mqtt::telegram::accept;

/// Without a telegram for this long, try the other baud rate.
const BAUD_SWITCH_AFTER: Duration = Duration::from_secs(15);

/// How often the config file is checked for changes.
const CONFIG_CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// Time a probe waits for the answer.
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// Read telegrams from a DSMR smart meter and publish them to an MQTT broker.
///
/// Settings come from the command line, the environment variables shown, and
/// a config file (--config), in that order. Changes to the config file are
/// picked up while running.
#[derive(Parser, Debug)]
#[command(version = dsmr2mqtt::VERSION, about)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,

    /// TOML config file; watched for changes
    #[arg(long, env = "DSMR_CONFIG")]
    config: Option<PathBuf>,

    /// Serial device of the P1 port, or a file with recorded telegrams [default: /dev/ttyUSB0]
    #[arg(short = 'd', long, env = "DSMR_SERIAL")]
    device: Option<String>,

    /// Host name of the MQTT broker [default: localhost]
    #[arg(short = 'm', long, env = "DSMR_MQTT_URL")]
    mqtt_host: Option<String>,

    /// Port of the MQTT broker [default: 1883, with TLS 8883]
    #[arg(short = 'p', long, env = "DSMR_MQTT_PORT")]
    mqtt_port: Option<u16>,

    /// MQTT user name
    #[arg(short = 'u', long, env = "DSMR_MQTT_USER")]
    mqtt_user: Option<String>,

    /// MQTT password
    #[arg(short = 'w', long, env = "DSMR_MQTT_PASSWORD", hide_env_values = true)]
    mqtt_password: Option<String>,

    /// File holding the MQTT password (e.g. a Docker secret)
    #[arg(long, env = "DSMR_MQTT_PASSWORD_FILE")]
    mqtt_password_file: Option<String>,

    /// Use TLS; without --mqtt-ca the system's root certificates are trusted
    #[arg(long, env = "DSMR_MQTT_TLS", num_args = 0..=1, default_missing_value = "true")]
    mqtt_tls: Option<bool>,

    /// CA certificate (PEM) of the broker; turns on TLS
    #[arg(short = 'a', long, env = "DSMR_MQTT_CA")]
    mqtt_ca: Option<String>,

    /// Client certificate (PEM) for TLS
    #[arg(short = 'c', long, env = "DSMR_MQTT_CRT")]
    mqtt_cert: Option<String>,

    /// Private key (PEM) of the client certificate
    #[arg(short = 'k', long, env = "DSMR_MQTT_KEY")]
    mqtt_key: Option<String>,

    /// MQTT client ID [default: dsmr2mqtt-<process id>]
    #[arg(long, env = "DSMR_MQTT_CLIENT_ID")]
    client_id: Option<String>,

    /// First level of every topic [default: dsmr]
    #[arg(short = 't', long, env = "DSMR_MQTT_TOPIC")]
    topic_prefix: Option<String>,

    /// How values are written: as dsmr-reader does, or as the original C dsmr2mqtt [default: dsmr-reader]
    #[arg(short = 'f', long, env = "DSMR_FORMAT", value_enum)]
    format: Option<Format>,

    /// Time zone of the meter's clock, also used to decide when a day starts [default: Europe/Amsterdam]
    #[arg(long, env = "DSMR_TIMEZONE")]
    timezone: Option<Tz>,

    /// Log level: error, warn, info, debug or trace [default: info]
    #[arg(long, env = "DSMR_LOG_LEVEL")]
    log_level: Option<String>,

    /// Log every telegram read from the meter
    #[arg(long, env = "DSMR_LOG_TELEGRAMS", num_args = 0..=1, default_missing_value = "true")]
    log_telegrams: Option<bool>,

    /// Log every MQTT message sent
    #[arg(long, env = "DSMR_LOG_MESSAGES", num_args = 0..=1, default_missing_value = "true")]
    log_messages: Option<bool>,

    /// Log a summary every this many seconds (0: off) [default: 0]
    #[arg(long, env = "DSMR_STATISTICS_INTERVAL")]
    statistics_interval: Option<u64>,

    /// Same as --log-level debug
    #[arg(short = 'v', long)]
    verbose: bool,

    /// Address of the health checks and metrics (HTTP), or "off" [default: 0.0.0.0:8080]
    #[arg(long, env = "DSMR_HEALTH_LISTEN")]
    health_listen: Option<String>,

    /// Not ready when no telegram came for this many seconds [default: 60]
    #[arg(long, env = "DSMR_TELEGRAM_TIMEOUT")]
    telegram_timeout: Option<u64>,

    /// Export to OpenTelemetry [default: on when an endpoint is set]
    #[arg(long, env = "DSMR_OTEL", num_args = 0..=1, default_missing_value = "true")]
    otel: Option<bool>,

    /// OTLP/HTTP collector, e.g. http://collector:4318; turns on the export [default: OTEL_EXPORTER_OTLP_ENDPOINT]
    #[arg(long, env = "DSMR_OTEL_ENDPOINT")]
    otel_endpoint: Option<String>,

    /// Send metrics to OpenTelemetry every this many seconds [default: 60]
    #[arg(long, env = "DSMR_OTEL_INTERVAL")]
    otel_interval: Option<u64>,

    /// Send the log to OpenTelemetry too
    #[arg(long, env = "DSMR_OTEL_LOGS", num_args = 0..=1, default_missing_value = "true")]
    otel_logs: Option<bool>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Ask the running program for a health check; exit code 0 when it passes.
    /// For a container HEALTHCHECK or a Kubernetes exec probe.
    Probe {
        /// startup: started; live: not stuck; ready: MQTT connected and telegrams arriving
        #[arg(value_enum, default_value = "ready")]
        check: Check,
        /// Address to ask [default: the health listen setting]
        #[arg(long)]
        address: Option<String>,
    },
}

impl Args {
    /// What the command line and environment set. An empty environment
    /// variable (e.g. `DSMR_MQTT_USER=` in a compose file) means "not set".
    fn overrides(&self) -> Partial {
        let s = |v: &Option<String>| v.clone().filter(|s| !s.is_empty());
        let mut p = Partial::default();
        p.serial.device = s(&self.device);
        p.mqtt.host = s(&self.mqtt_host);
        p.mqtt.port = self.mqtt_port;
        p.mqtt.username = s(&self.mqtt_user);
        p.mqtt.password = s(&self.mqtt_password);
        p.mqtt.password_file = s(&self.mqtt_password_file);
        p.mqtt.tls = self.mqtt_tls;
        p.mqtt.ca = s(&self.mqtt_ca);
        p.mqtt.cert = s(&self.mqtt_cert);
        p.mqtt.key = s(&self.mqtt_key);
        p.mqtt.client_id = s(&self.client_id);
        p.mqtt.topic_prefix = s(&self.topic_prefix);
        p.output.format = self.format;
        p.output.timezone = self.timezone;
        p.logging.level = s(&self.log_level).or_else(|| self.verbose.then(|| "debug".to_string()));
        p.logging.telegrams = self.log_telegrams;
        p.logging.messages = self.log_messages;
        p.logging.statistics_interval = self.statistics_interval;
        p.health.listen = s(&self.health_listen);
        p.health.telegram_timeout = self.telegram_timeout;
        p.opentelemetry.enabled = self.otel;
        p.opentelemetry.endpoint = s(&self.otel_endpoint);
        p.opentelemetry.interval = self.otel_interval;
        p.opentelemetry.logs = self.otel_logs;
        p
    }
}

fn main() {
    let args = Args::parse();
    if let Some(Command::Probe { check, address }) = &args.command {
        std::process::exit(probe(&args, *check, address.as_deref()));
    }
    logging::init();
    if let Err(e) = run(args) {
        error!("{e:#}");
        std::process::exit(1);
    }
}

/// `dsmr2mqtt probe`: prints the answer, and returns the exit code.
fn probe(args: &Args, check: Check, address: Option<&str>) -> i32 {
    let listen = match address {
        Some(a) => Some(a.to_string()),
        None => {
            // The config file can set the address; a broken file is no reason to fail the probe
            let file = args.config.as_deref().and_then(|p| Partial::load(p).ok()).unwrap_or_default();
            Settings::health_listen(&args.overrides(), &file)
        }
    };
    let Some(listen) = listen else {
        eprintln!("The health checks are off (health.listen)");
        return 2;
    };
    match health::probe(&listen, check, PROBE_TIMEOUT) {
        Ok(answer) => {
            println!("{answer}");
            0
        }
        Err(e) => {
            eprintln!("{e:#}");
            1
        }
    }
}

fn run(args: Args) -> Result<()> {
    let running = Arc::new(AtomicBool::new(true));
    {
        let running = running.clone();
        ctrlc::set_handler(move || running.store(false, Ordering::Relaxed)).context("installing signal handler")?;
    }

    let cli = args.overrides();
    let (file, mut watcher) = match &args.config {
        Some(path) => {
            let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
            let file = Partial::parse(&text).with_context(|| format!("in {}", path.display()))?;
            (file, Some(ConfigWatcher::new(path, CONFIG_CHECK_INTERVAL, Some(text))))
        }
        None => (Partial::default(), None),
    };
    let mut settings = Settings::resolve(&cli, &file)?;
    logging::apply(&settings.logging);
    if let Some(w) = &watcher {
        info!("Using config file {}", w.path().display());
    }
    home_assistant_notes(&settings).iter().for_each(|n| warn!("{n}"));

    let health = Arc::new(Health::new(settings.health.telegram_timeout, Instant::now()));
    // Before the rest, so that a startup probe sees it while starting
    let mut server = start_health(settings.health.listen.as_deref(), &health);
    let mut otel = start_otel(&settings, &health);

    let mut mqtt = Mqtt::connect(&settings.mqtt)?;
    let mut reader = open_reader(&settings.device)?;
    let mut publisher = Publisher::new(&settings.topic_prefix, settings.timezone, settings.format);
    health.set_started();
    let mut data = MeterData::default();
    let mut idle = Duration::ZERO;
    let mut stats = Statistics::default();

    while running.load(Ordering::Relaxed) {
        health.tick(Instant::now(), mqtt.is_connected());

        // Config file changed: switch to the new settings, part by part.
        if let Some(changed) = watcher.as_mut().and_then(ConfigWatcher::poll) {
            match changed.and_then(|file| Settings::resolve(&cli, &file)) {
                Ok(new) => {
                    let mut parts = Parts {
                        mqtt: &mut mqtt,
                        reader: &mut reader,
                        publisher: &mut publisher,
                        health: &health,
                        server: &mut server,
                        otel: &mut otel,
                    };
                    apply_settings(&settings, &new, &mut parts);
                    settings = new;
                }
                Err(e) => error!("Config file not applied, keeping the current settings: {e:#}"),
            }
        }

        match reader.read_telegram().context("reading telegram")? {
            ReadOutcome::Telegram(telegram) => {
                idle = Duration::ZERO;
                if settings.logging.telegrams {
                    info!("Telegram:\n{}", String::from_utf8_lossy(&telegram).trim_end());
                }
                match accept(&telegram, &data, settings.timezone, unix_now()) {
                    Ok((new, report)) => {
                        stats.telegrams += 1;
                        health.telegram(Instant::now());
                        health.set_data(&new);
                        health.count(|c| {
                            c.telegrams += 1;
                            c.parse_errors += u64::from(report.errors > 0);
                        });
                        if report.errors > 0 {
                            stats.parse_errors += 1;
                            warn!("{} line(s) of the telegram could not be parsed", report.errors);
                        }
                        data = new;
                        if mqtt.take_resend() {
                            publisher.reset();
                        }
                        for message in publisher.messages(&data) {
                            if settings.logging.messages {
                                info!("{} = {}", message.topic, message.payload);
                            } else {
                                debug!("{} = {}", message.topic, message.payload);
                            }
                            let sent = mqtt.publish(&message);
                            if sent {
                                stats.messages += 1;
                            } else {
                                stats.dropped += 1;
                            }
                            health.count(|c| if sent { c.messages += 1 } else { c.dropped += 1 });
                        }
                    }
                    Err(rejected) => {
                        stats.rejected += 1;
                        publisher.count_rejected();
                        health.count(|c| c.rejected += 1);
                        warn!("{rejected}, skipped");
                    }
                }
            }
            ReadOutcome::NoData => {
                idle += READ_TIMEOUT;
                if reader.get_mut().is_serial() && idle >= BAUD_SWITCH_AFTER {
                    idle = Duration::ZERO;
                    switch_baud_rate(&mut reader, "no data")?;
                }
            }
            ReadOutcome::Garbage => switch_baud_rate(&mut reader, "no valid telegrams")?,
            ReadOutcome::Eof => {
                info!("End of {}", settings.device);
                // Give the MQTT thread a moment to send what is queued.
                std::thread::sleep(Duration::from_secs(2));
                break;
            }
        }

        if let Some(interval) = settings.logging.statistics_interval
            && let Some(line) = stats.summary(interval, Instant::now(), mqtt.is_connected())
        {
            info!("{line}");
        }
    }

    info!("Stopping");
    health.set_stopping();
    mqtt.disconnect();
    // Sends the last metrics and log
    drop(otel);
    drop(server);
    Ok(())
}

/// What runs with the settings, for [`apply_settings`].
struct Parts<'a> {
    mqtt: &'a mut Mqtt,
    reader: &'a mut TelegramReader<Source>,
    publisher: &'a mut Publisher,
    health: &'a Arc<Health>,
    server: &'a mut Option<HealthServer>,
    otel: &'a mut Option<Otel>,
}

/// What Home Assistant's DSMR Reader integration cannot read with these settings: it reads kW, ISO
/// times and retained values, under `dsmr/` only.
fn home_assistant_notes(settings: &Settings) -> Vec<String> {
    let mut notes = Vec::new();
    if settings.format == Format::Legacy {
        notes.push(
            "format legacy: the sensors of Home Assistant's DSMR Reader show power 1000 times too high, no times, \
             and nothing after a restart until a value changes; use format dsmr-reader for them"
                .to_string(),
        );
    }
    if settings.topic_prefix.trim_end_matches('/') != "dsmr" {
        notes.push(format!(
            "topic_prefix {}: Home Assistant's DSMR Reader only reads the topics under dsmr/",
            settings.topic_prefix
        ));
    }
    notes
}

/// Switch from `old` to `new` settings. A part that fails to start (e.g. a
/// serial device that does not exist) keeps running with its old settings.
fn apply_settings(old: &Settings, new: &Settings, parts: &mut Parts) {
    let changes = old.changes(new);
    if changes.is_empty() {
        debug!("Config file changed, settings did not");
        return;
    }
    info!("Config file changed: applying new {}", changes.join(", "));

    if old.logging != new.logging {
        logging::apply(&new.logging);
    }
    if old.mqtt != new.mqtt {
        match Mqtt::connect(&new.mqtt) {
            // Replacing the old connection drops it, which closes it
            Ok(connection) => *parts.mqtt = connection,
            Err(e) => error!("New MQTT settings not applied: {e:#}"),
        }
    }
    if old.device != new.device {
        match open_reader(&new.device) {
            Ok(r) => *parts.reader = r,
            Err(e) => error!("Keeping {}: {e:#}", old.device),
        }
    }
    if (&old.topic_prefix, old.format, old.timezone) != (&new.topic_prefix, new.format, new.timezone) {
        parts.publisher.reconfigure(&new.topic_prefix, new.timezone, new.format);
        home_assistant_notes(new).iter().for_each(|n| warn!("{n}"));
    }
    parts.health.set_telegram_timeout(new.health.telegram_timeout);
    if old.health.listen != new.health.listen {
        // Stop the old server first, so the new one can take the same port
        *parts.server = None;
        *parts.server = start_health(new.health.listen.as_deref(), parts.health);
    }
    if old.otel != new.otel {
        // Stop the old export first: it sends what it has, and gives up the log
        *parts.otel = None;
        *parts.otel = start_otel(new, parts.health);
    }
}

/// The health server, or `None` when it is off or cannot start: the
/// program keeps running without it.
fn start_health(listen: Option<&str>, health: &Arc<Health>) -> Option<HealthServer> {
    let listen = listen?;
    match HealthServer::start(listen, health.clone()) {
        Ok(server) => Some(server),
        Err(e) => {
            error!("No health checks: {e:#}");
            None
        }
    }
}

/// The OpenTelemetry export, or `None` when it is off or cannot start.
fn start_otel(settings: &Settings, health: &Arc<Health>) -> Option<Otel> {
    let otel = settings.otel.as_ref()?;
    match Otel::start(otel, health.clone()) {
        Ok(o) => Some(o),
        Err(e) => {
            error!("No OpenTelemetry export: {e:#}");
            None
        }
    }
}

fn open_reader(device: &str) -> Result<TelegramReader<Source>> {
    let source = Source::open(device)?;
    info!("Reading telegrams from {device}");
    Ok(TelegramReader::new(source))
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn switch_baud_rate(reader: &mut TelegramReader<Source>, reason: &str) -> Result<()> {
    if let Some(mode) = reader.get_mut().toggle_line_mode()? {
        info!("{reason}, switching to {mode}");
        reader.discard_buffer();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_on_settings_home_assistant_cannot_read() {
        let mut s = Settings::resolve(&Partial::default(), &Partial::default()).unwrap();
        assert!(home_assistant_notes(&s).is_empty(), "the defaults suit Home Assistant");
        s.format = Format::Legacy;
        s.topic_prefix = "home/meter".into();
        let notes = home_assistant_notes(&s);
        assert!(notes[0].contains("format legacy") && notes[1].contains("home/meter"), "{notes:?}");
    }

    #[test]
    fn version_is_dev_or_a_release() {
        let v = dsmr2mqtt::VERSION;
        // semver numbers: digits, no leading 0
        let number =
            |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && (n == "0" || !n.starts_with('0'));
        let parts: Vec<&str> = v.split('.').collect();
        let release = matches!(parts[..], [year, month, index]
            if number(year) && year.len() == 4 && number(month)
                && (1..=12).contains(&month.parse::<u8>().unwrap_or(0)) && number(index));
        assert!(v == "dev" || release, "version {v:?} is not dev or yyyy.m.index");
    }

    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        Args::command().debug_assert();
    }

    fn no_dsmr_env() -> bool {
        std::env::vars().all(|(k, _)| !k.starts_with("DSMR_"))
    }

    #[test]
    fn overrides_from_arguments() {
        let args = Args::try_parse_from([
            "dsmr2mqtt",
            "-d",
            "/dev/ttyAMA0",
            "-m",
            "broker",
            "-p",
            "8883",
            "--mqtt-tls",
            "-u",
            "user",
            "-f",
            "legacy",
            "--log-messages",
            "--statistics-interval",
            "60",
            "-v",
        ])
        .unwrap();
        let p = args.overrides();
        assert_eq!(p.serial.device.as_deref(), Some("/dev/ttyAMA0"));
        assert_eq!((p.mqtt.host.as_deref(), p.mqtt.port, p.mqtt.tls), (Some("broker"), Some(8883), Some(true)));
        assert_eq!(p.mqtt.username.as_deref(), Some("user"));
        assert_eq!(p.output.format, Some(Format::Legacy));
        assert_eq!(p.logging.messages, Some(true));
        assert_eq!(p.logging.statistics_interval, Some(60));
        assert_eq!(p.logging.level.as_deref(), Some("debug"));
    }

    #[test]
    fn nothing_given_overrides_nothing() {
        // Only meaningful where no DSMR_* environment variables are set
        if no_dsmr_env() {
            assert_eq!(Args::try_parse_from(["dsmr2mqtt"]).unwrap().overrides(), Partial::default());
        }
    }

    #[test]
    fn empty_strings_are_unset() {
        let args = Args::try_parse_from(["dsmr2mqtt", "-u", "", "-t", ""]).unwrap();
        let p = args.overrides();
        assert_eq!((p.mqtt.username, p.mqtt.topic_prefix), (None, None));
    }

    #[test]
    fn health_and_opentelemetry_options() {
        let args = Args::try_parse_from([
            "dsmr2mqtt",
            "--health-listen",
            "off",
            "--telegram-timeout",
            "30",
            "--otel-endpoint",
            "http://collector:4318",
            "--otel-interval",
            "10",
            "--otel-logs",
        ])
        .unwrap();
        let p = args.overrides();
        assert_eq!((p.health.listen.as_deref(), p.health.telegram_timeout), (Some("off"), Some(30)));
        assert_eq!(p.opentelemetry.endpoint.as_deref(), Some("http://collector:4318"));
        assert_eq!(
            (p.opentelemetry.interval, p.opentelemetry.logs, p.opentelemetry.enabled),
            (Some(10), Some(true), None)
        );
    }

    #[test]
    fn probe_command() {
        let args = Args::try_parse_from(["dsmr2mqtt", "probe"]).unwrap();
        assert!(
            matches!(args.command, Some(Command::Probe { check: Check::Ready, address: None })),
            "ready by default"
        );
        let args = Args::try_parse_from(["dsmr2mqtt", "probe", "live", "--address", "127.0.0.1:9"]).unwrap();
        let Some(Command::Probe { check, address }) = args.command else { panic!("no probe") };
        assert_eq!((check, address.as_deref()), (Check::Live, Some("127.0.0.1:9")));
        assert!(Args::try_parse_from(["dsmr2mqtt", "probe", "sometimes"]).is_err());
    }

    #[test]
    fn bool_flags_take_an_optional_value() {
        let args = Args::try_parse_from(["dsmr2mqtt", "--mqtt-tls", "false", "--log-telegrams"]).unwrap();
        let p = args.overrides();
        assert_eq!((p.mqtt.tls, p.logging.telegrams), (Some(false), Some(true)));
    }
}
