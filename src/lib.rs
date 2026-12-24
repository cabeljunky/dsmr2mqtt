//! Read DSMR P1 telegrams from a smart meter and publish them over MQTT.

/// The release, `yyyymm.index` (index from 0 in every month), given at build time in `DSMR2MQTT_VERSION`; `dev` for a
/// build that is not a release (docs/versions.md).
pub const VERSION: &str = match option_env!("DSMR2MQTT_VERSION") {
    Some(v) => v,
    None => "dev",
};

pub mod config;
pub mod crc;
pub mod data;
pub mod health;
pub mod logging;
pub mod metrics;
pub mod mqtt;
pub mod otel;
pub mod parser;
pub mod publisher;
pub mod reader;
pub mod source;
pub mod telegram;
