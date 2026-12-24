//! MQTT connection: publishes messages and watches Home Assistant's status.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use log::{debug, error, info, warn};
use rumqttc::{Client, Event, MqttOptions, Packet, QoS, TlsConfiguration, Transport};

use crate::publisher::Message;

/// Home Assistant publishes `online` here when it (re)starts.
pub const HOMEASSISTANT_STATUS: &str = "homeassistant/status";

/// Where Linux distributions keep the bundle of trusted root certificates
/// (Debian/Ubuntu/Alpine, Alpine/OpenSSL, Fedora/RHEL).
const SYSTEM_CA_BUNDLES: [&str; 3] =
    ["/etc/ssl/certs/ca-certificates.crt", "/etc/ssl/cert.pem", "/etc/pki/tls/certs/ca-bundle.crt"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MqttConfig {
    pub host: String,
    pub port: u16,
    pub client_id: String,
    pub username: Option<String>,
    pub password: Option<String>,
    /// Use TLS. Without `ca`, the system's root certificates are trusted.
    pub tls: bool,
    /// PEM files: CA certificate of the broker, and optionally a client
    /// certificate and its key.
    pub ca: Option<String>,
    pub cert: Option<String>,
    pub key: Option<String>,
}

impl MqttConfig {
    /// Check that the options fit together (files are read on connecting).
    pub fn validate(&self) -> Result<()> {
        if self.password.is_some() && self.username.is_none() {
            bail!("an MQTT password needs a user name");
        }
        match (&self.cert, &self.key) {
            (Some(_), None) | (None, Some(_)) => bail!("an MQTT client certificate and its key go together"),
            (Some(_), Some(_)) if !self.tls => bail!("an MQTT client certificate needs TLS"),
            _ => Ok(()),
        }
    }

    fn transport(&self) -> Result<Option<Transport>> {
        if !self.tls {
            return Ok(None);
        }
        let read = |path: &str| std::fs::read(path).with_context(|| format!("reading {path}"));
        let ca = match &self.ca {
            Some(path) => read(path)?,
            None => {
                let bundle = SYSTEM_CA_BUNDLES.iter().find(|p| Path::new(p).exists()).context(
                    "TLS without a CA certificate needs the system's root certificates, but none were found",
                )?;
                read(bundle)?
            }
        };
        let client_auth = match (&self.cert, &self.key) {
            (Some(cert), Some(key)) => Some((read(cert)?, read(key)?)),
            _ => None,
        };
        Ok(Some(Transport::tls_with_config(TlsConfiguration::Simple { ca, alpn: None, client_auth })))
    }
}

pub struct Mqtt {
    client: Client,
    /// Set when everything should be published again: after (re)connecting,
    /// or when Home Assistant comes online.
    resend: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
    /// Tells the connection thread to finish.
    stop: Arc<AtomicBool>,
}

impl Mqtt {
    /// Connect in the background. The connection is kept up, with retries,
    /// until [`Mqtt::disconnect`] (or drop).
    pub fn connect(config: &MqttConfig) -> Result<Self> {
        config.validate()?;
        let mut options = MqttOptions::new(&config.client_id, &config.host, config.port);
        options.set_keep_alive(Duration::from_secs(60));
        options.set_clean_session(true);
        if let Some(user) = &config.username {
            options.set_credentials(user, config.password.clone().unwrap_or_default());
        }
        if let Some(transport) = config.transport()? {
            options.set_transport(transport);
        }

        let (client, mut connection) = Client::new(options, 200);
        let resend = Arc::new(AtomicBool::new(true));
        let connected = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let subscriber = client.clone();
        let (flag, up, done) = (resend.clone(), connected.clone(), stop.clone());
        let broker = format!("{}:{}{}", config.host, config.port, if config.tls { " (TLS)" } else { "" });
        thread::Builder::new().name("mqtt".into()).spawn(move || {
            for event in connection.iter() {
                if done.load(Ordering::Relaxed) {
                    break;
                }
                match event {
                    Ok(Event::Incoming(Packet::ConnAck(_))) => {
                        info!("Connected to MQTT broker on {broker}");
                        up.store(true, Ordering::Relaxed);
                        if let Err(e) = subscriber.try_subscribe(HOMEASSISTANT_STATUS, QoS::AtMostOnce) {
                            warn!("Could not subscribe to {HOMEASSISTANT_STATUS}: {e}");
                        }
                        flag.store(true, Ordering::Relaxed);
                    }
                    Ok(Event::Incoming(Packet::Publish(p))) => {
                        let payload = String::from_utf8_lossy(&p.payload);
                        debug!("Received '{payload}' on {}", p.topic);
                        if p.topic == HOMEASSISTANT_STATUS {
                            match payload.as_ref() {
                                "online" => {
                                    info!("Home Assistant is online, sending all values");
                                    flag.store(true, Ordering::Relaxed);
                                }
                                "offline" => info!("Home Assistant is offline"),
                                _ => {}
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        up.store(false, Ordering::Relaxed);
                        error!("MQTT connection to {broker}: {e}; retrying");
                        thread::sleep(Duration::from_secs(5));
                    }
                }
            }
            debug!("MQTT connection to {broker} closed");
        })?;

        Ok(Self { client, resend, connected, stop })
    }

    /// True once after every (re)connect and every time Home Assistant comes online.
    pub fn take_resend(&self) -> bool {
        self.resend.swap(false, Ordering::Relaxed)
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    /// Queue a message. Never blocks: while the broker is unreachable,
    /// messages beyond the queue are dropped, as new readings will follow.
    /// Returns whether the message was queued.
    pub fn publish(&self, message: &Message) -> bool {
        let result = self.client.try_publish(
            message.topic.as_str(),
            QoS::AtMostOnce,
            message.retain,
            message.payload.as_bytes(),
        );
        if let Err(e) = &result {
            debug!("Dropped message for {}: {e}", message.topic);
        }
        result.is_ok()
    }

    pub fn disconnect(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.client.try_disconnect();
    }
}

impl Drop for Mqtt {
    fn drop(&mut self) {
        self.disconnect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> MqttConfig {
        MqttConfig { host: "localhost".into(), port: 1883, client_id: "test".into(), ..Default::default() }
    }

    #[test]
    fn plain_connection_has_no_tls() {
        assert!(config().transport().unwrap().is_none());
        assert!(config().validate().is_ok());
    }

    #[test]
    fn credentials_must_fit_together() {
        let c = MqttConfig { password: Some("x".into()), ..config() };
        assert!(c.validate().is_err(), "password without user");
        let c = MqttConfig { username: Some("u".into()), ..config() };
        assert!(c.validate().is_ok(), "user without password");
    }

    #[test]
    fn client_certificate_rules() {
        let c = MqttConfig { tls: true, cert: Some("c".into()), ..config() };
        assert!(c.validate().is_err(), "certificate without key");
        let c = MqttConfig { tls: true, key: Some("k".into()), ..config() };
        assert!(c.validate().is_err(), "key without certificate");
        let c = MqttConfig { cert: Some("c".into()), key: Some("k".into()), ..config() };
        assert!(c.validate().is_err(), "certificate without TLS");
        let c = MqttConfig { tls: true, cert: Some("c".into()), key: Some("k".into()), ..config() };
        assert!(c.validate().is_ok());
    }

    #[test]
    fn tls_reads_the_given_files() {
        let dir = std::env::temp_dir().join(format!("dsmr2mqtt-mqtt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ca = dir.join("ca.pem");
        std::fs::write(&ca, "-----BEGIN CERTIFICATE-----\n-----END CERTIFICATE-----\n").unwrap();
        let c = MqttConfig { tls: true, ca: Some(ca.display().to_string()), ..config() };
        assert!(c.transport().unwrap().is_some());

        let c = MqttConfig { tls: true, ca: Some("/does/not/exist".into()), ..config() };
        let Err(err) = c.transport() else { panic!("a missing CA file must fail") };
        let err = format!("{err:#}");
        assert!(err.contains("/does/not/exist"), "{err}");
    }

    #[test]
    fn connect_refuses_invalid_config() {
        let c = MqttConfig { password: Some("x".into()), ..config() };
        assert!(Mqtt::connect(&c).is_err());
    }
}
