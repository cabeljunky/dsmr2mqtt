//! Health of the program, for container platforms: startup, liveness and
//! readiness, a status page and metrics, served over plain HTTP.
//!
//! | Path        | 200 when                                                        |
//! |-------------|-----------------------------------------------------------------|
//! | `/startupz` | the settings are applied, the meter is open, MQTT is set up     |
//! | `/livez`    | the main loop ran within [`LIVE_TIMEOUT`]                       |
//! | `/readyz`   | started, MQTT connected, and a telegram within `telegram_timeout` |
//! | `/status`   | always: the state as JSON                                       |
//! | `/metrics`  | always: counters in the Prometheus text format                  |
//!
//! Otherwise the checks answer 503 with the reason. [`probe`] asks a running
//! program, for `dsmr2mqtt probe <check>`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use log::{debug, info, warn};

use crate::data::MeterData;
use crate::metrics::{self, Measurement, Own};

/// The main loop wakes at least every second (the serial read timeout), so
/// this long without a round means it is stuck.
pub const LIVE_TIMEOUT: Duration = Duration::from_secs(60);

/// Time allowed to answer one request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

/// What a check is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Check {
    Startup,
    Live,
    Ready,
}

impl Check {
    pub fn path(self) -> &'static str {
        match self {
            Check::Startup => "/startupz",
            Check::Live => "/livez",
            Check::Ready => "/readyz",
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Counters {
    pub telegrams: u64,
    pub rejected: u64,
    pub parse_errors: u64,
    pub messages: u64,
    pub dropped: u64,
}

#[derive(Debug)]
struct State {
    started: bool,
    stopping: bool,
    mqtt_connected: bool,
    last_loop: Instant,
    last_telegram: Option<Instant>,
    telegram_timeout: Duration,
    counters: Counters,
    data: Option<MeterData>,
}

/// Shared between the main loop, which reports, and the HTTP server, which answers.
#[derive(Debug)]
pub struct Health {
    since: Instant,
    state: Mutex<State>,
}

impl Health {
    pub fn new(telegram_timeout: Duration, now: Instant) -> Self {
        Self {
            since: now,
            state: Mutex::new(State {
                started: false,
                stopping: false,
                mqtt_connected: false,
                last_loop: now,
                last_telegram: None,
                telegram_timeout,
                counters: Counters::default(),
                data: None,
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // The state stays consistent even if a holder panicked: every update is one field.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_started(&self) {
        self.state().started = true;
    }

    pub fn set_stopping(&self) {
        self.state().stopping = true;
    }

    pub fn set_telegram_timeout(&self, timeout: Duration) {
        self.state().telegram_timeout = timeout;
    }

    /// One round of the main loop.
    pub fn tick(&self, now: Instant, mqtt_connected: bool) {
        let mut s = self.state();
        s.last_loop = now;
        s.mqtt_connected = mqtt_connected;
    }

    /// A valid telegram arrived.
    pub fn telegram(&self, now: Instant) {
        self.state().last_telegram = Some(now);
    }

    /// The meter's latest values, for the metrics.
    pub fn set_data(&self, data: &MeterData) {
        self.state().data = Some(data.clone());
    }

    pub fn count(&self, f: impl FnOnce(&mut Counters)) {
        f(&mut self.state().counters);
    }

    /// `Ok` if the check passes, else the reason it does not.
    pub fn check(&self, check: Check, now: Instant) -> Result<(), String> {
        let s = self.state();
        if !s.started {
            return Err("starting".into());
        }
        match check {
            Check::Startup => Ok(()),
            Check::Live => {
                let quiet = now.saturating_duration_since(s.last_loop);
                if quiet > LIVE_TIMEOUT {
                    return Err(format!("main loop stuck for {}s", quiet.as_secs()));
                }
                Ok(())
            }
            Check::Ready => {
                if s.stopping {
                    return Err("stopping".into());
                }
                if !s.mqtt_connected {
                    return Err("not connected to the MQTT broker".into());
                }
                match s.last_telegram {
                    None => Err("no telegram from the meter yet".into()),
                    Some(t) if now.saturating_duration_since(t) > s.telegram_timeout => {
                        Err(format!("no telegram for {}s", now.saturating_duration_since(t).as_secs()))
                    }
                    Some(_) => Ok(()),
                }
            }
        }
    }

    /// The state as JSON.
    pub fn status_json(&self, now: Instant) -> String {
        let check = |c| self.check(c, now).is_ok();
        let (startup, live, ready) = (check(Check::Startup), check(Check::Live), check(Check::Ready));
        let s = self.state();
        let ago =
            s.last_telegram.map_or("null".to_string(), |t| now.saturating_duration_since(t).as_secs().to_string());
        let c = s.counters;
        format!(
            concat!(
                "{{\"version\":\"{}\",\"uptime_seconds\":{},\"startup\":{},\"live\":{},\"ready\":{},",
                "\"mqtt_connected\":{},\"last_telegram_seconds_ago\":{},\"telegrams\":{},\"rejected\":{},",
                "\"parse_errors\":{},\"messages\":{},\"dropped\":{}}}\n"
            ),
            crate::VERSION,
            now.saturating_duration_since(self.since).as_secs(),
            startup,
            live,
            ready,
            s.mqtt_connected,
            ago,
            c.telegrams,
            c.rejected,
            c.parse_errors,
            c.messages,
            c.dropped
        )
    }

    /// Every measurement: the program's own and the meter's latest values.
    pub fn measurements(&self, now: Instant) -> Vec<Measurement> {
        let ready = self.check(Check::Ready, now).is_ok();
        let s = self.state();
        let c = s.counters;
        let own = Own {
            telegrams: c.telegrams,
            rejected: c.rejected,
            parse_errors: c.parse_errors,
            messages: c.messages,
            dropped: c.dropped,
            mqtt_connected: s.mqtt_connected,
            ready,
            telegram_age: s.last_telegram.map(|t| now.saturating_duration_since(t).as_secs_f64()),
            uptime: now.saturating_duration_since(self.since).as_secs_f64(),
        };
        metrics::measurements(&own, s.data.as_ref())
    }

    /// Counters, state and meter values in the Prometheus text format.
    pub fn metrics(&self, now: Instant) -> String {
        metrics::prometheus(&self.measurements(now))
    }

    /// Status code, content type and body for a request for `path`.
    pub fn respond(&self, path: &str, now: Instant) -> (u16, &'static str, String) {
        let path = path.split('?').next().unwrap_or_default();
        let check = match path {
            "/startupz" => Check::Startup,
            "/livez" | "/healthz" => Check::Live,
            "/readyz" => Check::Ready,
            "/status" => return (200, "application/json", self.status_json(now)),
            "/metrics" => return (200, "text/plain; version=0.0.4", self.metrics(now)),
            _ => return (404, "text/plain", "not found; try /startupz, /livez, /readyz, /status or /metrics\n".into()),
        };
        match self.check(check, now) {
            Ok(()) => (200, "text/plain", "ok\n".into()),
            Err(reason) => (503, "text/plain", format!("{reason}\n")),
        }
    }
}

/// The HTTP server, on its own thread. Dropping it stops it.
pub struct HealthServer {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl HealthServer {
    pub fn start(address: &str, health: Arc<Health>) -> Result<Self> {
        let listener = TcpListener::bind(address).with_context(|| format!("listening on {address}"))?;
        let address = listener.local_addr()?;
        // Not blocking, so that the thread sees the stop flag.
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new().name("health".into()).spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if let Err(e) = answer(stream, &health) {
                            debug!("Health request: {e:#}");
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(50))
                    }
                    Err(e) => {
                        warn!("Health server: {e}");
                        std::thread::sleep(Duration::from_millis(500));
                    }
                }
            }
        })?;
        info!("Health checks on http://{address}/ (startupz, livez, readyz, status, metrics)");
        Ok(Self { address, stop, thread: Some(thread) })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for HealthServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn answer(stream: TcpStream, health: &Health) -> Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(REQUEST_TIMEOUT))?;
    stream.set_write_timeout(Some(REQUEST_TIMEOUT))?;
    let mut reader = BufReader::new(stream.take(8192));
    let mut line = String::new();
    reader.read_line(&mut line)?;
    // Read the headers, so the client does not see a reset
    let mut header = String::new();
    while reader.read_line(&mut header)? > 2 {
        header.clear();
    }
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let (code, kind, body) = match method {
        "GET" | "HEAD" => health.respond(path, Instant::now()),
        _ => (405, "text/plain", "only GET\n".to_string()),
    };
    let reason = match code {
        200 => "OK",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Service Unavailable",
    };
    let mut stream = reader.into_inner().into_inner();
    write!(
        stream,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    if method != "HEAD" {
        stream.write_all(body.as_bytes())?;
    }
    stream.flush()?;
    Ok(())
}

/// Ask the program listening on `listen` (the `[health] listen` setting) for
/// a check. `Ok` with the answer if it passes.
pub fn probe(listen: &str, check: Check, timeout: Duration) -> Result<String> {
    let address = local_address(listen)?;
    let mut stream =
        TcpStream::connect_timeout(&address, timeout).with_context(|| format!("connecting to {address}"))?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    write!(stream, "GET {} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n", check.path())?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    let status = response.split_whitespace().nth(1).unwrap_or_default();
    let body = response.split_once("\r\n\r\n").map_or("", |(_, b)| b).trim_end().to_string();
    if status != "200" {
        bail!("{}: {}", check.path(), if body.is_empty() { status } else { &body });
    }
    Ok(body)
}

/// Where to reach a server listening on `listen`: an address on all
/// interfaces is reached on the loopback address.
fn local_address(listen: &str) -> Result<SocketAddr> {
    let mut address = listen
        .to_socket_addrs()
        .with_context(|| format!("health address {listen:?}"))?
        .next()
        .with_context(|| format!("health address {listen:?}"))?;
    if address.ip().is_unspecified() {
        address.set_ip(if address.is_ipv4() { [127, 0, 0, 1].into() } else { std::net::Ipv6Addr::LOCALHOST.into() });
    }
    Ok(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(60);

    fn at(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    #[test]
    fn nothing_passes_before_start() {
        let t = Instant::now();
        let h = Health::new(TIMEOUT, t);
        for c in [Check::Startup, Check::Live, Check::Ready] {
            assert_eq!(h.check(c, t), Err("starting".into()));
        }
    }

    #[test]
    fn ready_needs_mqtt_and_a_recent_telegram() {
        let t = Instant::now();
        let h = Health::new(TIMEOUT, t);
        h.set_started();
        assert_eq!(h.check(Check::Startup, t), Ok(()));
        assert_eq!(h.check(Check::Live, t), Ok(()));
        assert_eq!(h.check(Check::Ready, t), Err("not connected to the MQTT broker".into()));

        h.tick(t, true);
        assert_eq!(h.check(Check::Ready, t), Err("no telegram from the meter yet".into()));

        h.telegram(at(t, 1));
        assert_eq!(h.check(Check::Ready, at(t, 61)), Ok(()));
        h.tick(at(t, 90), true);
        assert_eq!(h.check(Check::Ready, at(t, 90)), Err("no telegram for 89s".into()));

        h.set_telegram_timeout(Duration::from_secs(120));
        assert_eq!(h.check(Check::Ready, at(t, 90)), Ok(()), "a new timeout applies at once");

        h.set_stopping();
        assert_eq!(h.check(Check::Ready, at(t, 90)), Err("stopping".into()));
    }

    #[test]
    fn live_fails_when_the_loop_is_stuck() {
        let t = Instant::now();
        let h = Health::new(TIMEOUT, t);
        h.set_started();
        h.tick(at(t, 10), false);
        assert_eq!(h.check(Check::Live, at(t, 70)), Ok(()));
        assert_eq!(h.check(Check::Live, at(t, 71)), Err("main loop stuck for 61s".into()));
        assert_eq!(h.check(Check::Startup, at(t, 71)), Ok(()), "once started, always started");
    }

    #[test]
    fn responses() {
        let t = Instant::now();
        let h = Health::new(TIMEOUT, t);
        h.set_started();
        h.tick(t, true);
        h.count(|c| c.telegrams += 3);
        h.telegram(t);
        assert_eq!(h.respond("/readyz", t), (200, "text/plain", "ok\n".into()));
        assert_eq!(h.respond("/livez?verbose", t).0, 200);
        assert_eq!(h.respond("/nope", t).0, 404);
        let (code, kind, body) = h.respond("/status", at(t, 5));
        assert_eq!((code, kind), (200, "application/json"));
        assert!(body.contains("\"ready\":true") && body.contains("\"telegrams\":3"), "{body}");
        assert!(body.contains("\"last_telegram_seconds_ago\":5"), "{body}");
        let (_, _, metrics) = h.respond("/metrics", t);
        assert!(metrics.contains("\ndsmr2mqtt_telegrams_total 3\n"), "{metrics}");
        assert!(!metrics.contains("dsmr_energy"), "no meter values without data");
        h.set_data(&MeterData::default());
        assert!(h.metrics(t).contains("dsmr_energy"), "meter values once there is data");
        assert!(metrics.contains("\ndsmr2mqtt_ready 1\n"), "{metrics}");
    }

    #[test]
    fn status_before_any_telegram() {
        let t = Instant::now();
        let h = Health::new(TIMEOUT, t);
        assert!(h.status_json(t).contains("\"last_telegram_seconds_ago\":null"));
        assert!(!h.metrics(t).contains("dsmr2mqtt_last_telegram_age_seconds"));
    }

    #[test]
    fn server_and_probe() {
        let h = Arc::new(Health::new(TIMEOUT, Instant::now()));
        let server = HealthServer::start("127.0.0.1:0", h.clone()).unwrap();
        let listen = server.address().to_string();
        let wait = Duration::from_secs(2);

        let err = probe(&listen, Check::Startup, wait).unwrap_err();
        assert_eq!(format!("{err}"), "/startupz: starting");
        h.set_started();
        assert_eq!(probe(&listen, Check::Startup, wait).unwrap(), "ok");
        assert_eq!(
            format!("{}", probe(&listen, Check::Ready, wait).unwrap_err()),
            "/readyz: not connected to the MQTT broker"
        );

        drop(server);
        assert!(probe(&listen, Check::Live, wait).is_err(), "stopped");
    }

    #[test]
    fn any_address_is_reached_on_loopback() {
        assert_eq!(local_address("0.0.0.0:8080").unwrap(), "127.0.0.1:8080".parse().unwrap());
        assert_eq!(local_address("[::]:8080").unwrap(), "[::1]:8080".parse().unwrap());
        assert_eq!(local_address("192.0.2.1:9").unwrap(), "192.0.2.1:9".parse().unwrap());
        assert!(local_address("no-port").is_err());
    }
}
