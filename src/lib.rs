//! Read DSMR P1 telegrams from a smart meter and publish them over MQTT.

/// The release, `yyyy.m.index` (index from 0 in every month): the version of the Cargo package, which the build of a release
/// sets (Containerfile, docs/versions.md); `dev` for any other build, whose package version is the `0.0.0` of `Cargo.toml`.
pub const VERSION: &str = if is_dev(env!("CARGO_PKG_VERSION")) { "dev" } else { env!("CARGO_PKG_VERSION") };

const fn is_dev(version: &str) -> bool {
    matches!(version.as_bytes(), b"0.0.0")
}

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
