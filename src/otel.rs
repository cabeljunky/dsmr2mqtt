//! Export to OpenTelemetry: the [measurements](crate::metrics) as OTLP
//! metrics, and optionally the program's log, over OTLP/HTTP (protobuf).
//!
//! The usual `OTEL_*` environment variables work as well
//! (`OTEL_EXPORTER_OTLP_ENDPOINT`, `OTEL_EXPORTER_OTLP_HEADERS`,
//! `OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES`, ...); a value in the
//! dsmr2mqtt settings wins over them.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use log::{info, warn};
use opentelemetry::KeyValue;
use opentelemetry::metrics::{AsyncInstrument, MeterProvider as _};
use opentelemetry_otlp::{LogExporter, MetricExporter, WithExportConfig, WithHttpConfig};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::logs::SdkLoggerProvider;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider};

use crate::health::Health;
use crate::metrics::{self, Kind, Measurement};

pub const DEFAULT_INTERVAL: Duration = Duration::from_secs(60);
pub const DEFAULT_SERVICE_NAME: &str = "dsmr2mqtt";
const EXPORT_TIMEOUT: Duration = Duration::from_secs(10);

/// Environment variables of the OpenTelemetry SDK that name a collector.
pub const ENDPOINT_VARIABLES: &[&str] =
    &["OTEL_EXPORTER_OTLP_ENDPOINT", "OTEL_EXPORTER_OTLP_METRICS_ENDPOINT", "OTEL_EXPORTER_OTLP_LOGS_ENDPOINT"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtelSettings {
    /// Base URL of the collector, e.g. `http://collector:4318`. `None`: from
    /// the `OTEL_EXPORTER_OTLP_*ENDPOINT` variables, else `http://localhost:4318`.
    pub endpoint: Option<String>,
    /// How often metrics are sent.
    pub interval: Duration,
    /// Send the log too.
    pub logs: bool,
    /// HTTP headers for every request, e.g. an API key.
    pub headers: BTreeMap<String, String>,
    /// `None`: `OTEL_SERVICE_NAME`, else "dsmr2mqtt".
    pub service_name: Option<String>,
}

impl OtelSettings {
    /// The URL for one signal (`metrics` or `logs`), when an endpoint is set.
    fn signal_url(&self, signal: &str) -> Option<String> {
        self.endpoint.as_ref().map(|e| format!("{}/v1/{signal}", e.trim_end_matches('/')))
    }
}

/// A running export. Dropping it sends what is left and stops.
pub struct Otel {
    meters: SdkMeterProvider,
    logs: Option<SdkLoggerProvider>,
}

impl Otel {
    pub fn start(settings: &OtelSettings, health: Arc<Health>) -> Result<Self> {
        let resource = resource(settings);
        let headers: HashMap<_, _> = settings.headers.clone().into_iter().collect();

        let mut exporter =
            MetricExporter::builder().with_http().with_timeout(EXPORT_TIMEOUT).with_headers(headers.clone());
        if let Some(url) = settings.signal_url("metrics") {
            exporter = exporter.with_endpoint(url);
        }
        let exporter = exporter.build().context("OpenTelemetry metrics exporter")?;
        let reader = PeriodicReader::builder(exporter).with_interval(settings.interval).build();
        let meters = SdkMeterProvider::builder().with_reader(reader).with_resource(resource.clone()).build();
        register(&meters, health);

        let logs = if settings.logs {
            let mut exporter = LogExporter::builder().with_http().with_timeout(EXPORT_TIMEOUT).with_headers(headers);
            if let Some(url) = settings.signal_url("logs") {
                exporter = exporter.with_endpoint(url);
            }
            let exporter = exporter.build().context("OpenTelemetry log exporter")?;
            let provider = SdkLoggerProvider::builder().with_batch_exporter(exporter).with_resource(resource).build();
            crate::logging::set_otel(Some(Box::new(opentelemetry_appender_log::OpenTelemetryLogBridge::new(
                &provider,
            ))));
            Some(provider)
        } else {
            None
        };

        let to = settings.endpoint.as_deref().unwrap_or("the OTEL_EXPORTER_OTLP endpoint");
        info!(
            "OpenTelemetry: metrics every {}s{} to {to}",
            settings.interval.as_secs(),
            if settings.logs { " and the log" } else { "" }
        );
        Ok(Self { meters, logs })
    }
}

impl Drop for Otel {
    fn drop(&mut self) {
        if self.logs.is_some() {
            crate::logging::set_otel(None);
        }
        if let Err(e) = self.meters.shutdown() {
            warn!("OpenTelemetry metrics: {e}");
        }
        if let Some(logs) = &self.logs
            && let Err(e) = logs.shutdown()
        {
            warn!("OpenTelemetry log: {e}");
        }
    }
}

fn resource(settings: &OtelSettings) -> Resource {
    // Resource::builder() reads OTEL_SERVICE_NAME and OTEL_RESOURCE_ATTRIBUTES
    let mut builder = Resource::builder().with_attribute(KeyValue::new("service.version", crate::VERSION));
    match &settings.service_name {
        Some(name) => builder = builder.with_service_name(name.clone()),
        None if std::env::var_os("OTEL_SERVICE_NAME").is_none() => {
            builder = builder.with_service_name(DEFAULT_SERVICE_NAME)
        }
        None => {}
    }
    builder.build()
}

/// One instrument per metric. When the SDK collects, each reads the current
/// measurements from `health`.
fn register(provider: &SdkMeterProvider, health: Arc<Health>) {
    let meter = provider.meter("dsmr2mqtt");
    for metric in metrics::ALL {
        let health = health.clone();
        let callback = move |observer: &dyn AsyncInstrument<f64>| {
            for m in health.measurements(Instant::now()).iter().filter(|m| m.metric == *metric) {
                observer.observe(m.value, &attributes(m));
            }
        };
        // The SDK keeps the callbacks for as long as the provider lives.
        match metric.kind {
            Kind::Counter => {
                meter
                    .f64_observable_counter(metric.name)
                    .with_unit(metric.unit)
                    .with_description(metric.help)
                    .with_callback(callback)
                    .build();
            }
            Kind::Gauge => {
                meter
                    .f64_observable_gauge(metric.name)
                    .with_unit(metric.unit)
                    .with_description(metric.help)
                    .with_callback(callback)
                    .build();
            }
        }
    }
}

fn attributes(m: &Measurement) -> Vec<KeyValue> {
    m.labels.iter().map(|(k, v)| KeyValue::new(*k, v.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(endpoint: Option<&str>) -> OtelSettings {
        OtelSettings {
            endpoint: endpoint.map(String::from),
            interval: DEFAULT_INTERVAL,
            logs: false,
            headers: BTreeMap::new(),
            service_name: Some("test".into()),
        }
    }

    #[test]
    fn signal_urls() {
        assert_eq!(settings(Some("http://c:4318")).signal_url("metrics").as_deref(), Some("http://c:4318/v1/metrics"));
        assert_eq!(settings(Some("https://c/otlp/")).signal_url("logs").as_deref(), Some("https://c/otlp/v1/logs"));
        assert_eq!(settings(None).signal_url("metrics"), None);
    }

    #[test]
    fn attributes_from_labels() {
        let m = Measurement { metric: metrics::VOLTAGE, labels: vec![("phase", "l1".into())], value: 1.0 };
        assert_eq!(attributes(&m), vec![KeyValue::new("phase", "l1")]);
    }

    #[test]
    fn resource_names_the_service() {
        let r = resource(&settings(None));
        let get = |k: &'static str| r.get(&opentelemetry::Key::from_static_str(k)).map(|v| v.to_string());
        assert_eq!(get("service.name").as_deref(), Some("test"));
        assert_eq!(get("service.version").as_deref(), Some(crate::VERSION));
    }

    /// Exports to a tiny OTLP/HTTP receiver: the request arrives at
    /// /v1/metrics as protobuf, with the meter values in it.
    #[test]
    fn exports_metrics() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let receiver = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut request = Vec::new();
            let mut buf = [0; 8192];
            // Read until the body named by Content-Length is complete
            loop {
                let n = stream.read(&mut buf).unwrap();
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).to_lowercase();
                if let Some((head, _)) = text.split_once("\r\n\r\n") {
                    let length: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .map_or(0, |v| v.trim().parse().unwrap());
                    if request.len() >= head.len() + 4 + length {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            request
        });

        let health = Arc::new(Health::new(Duration::from_secs(60), Instant::now()));
        health.set_data(&crate::data::MeterData { e_in: [0.0, 42.0, 0.0], ..Default::default() });
        let mut s = settings(Some(&endpoint));
        s.headers.insert("x-api-key".into(), "secret".into());
        drop(Otel::start(&s, health).unwrap()); // shutting down exports once

        let request = receiver.join().unwrap();
        let text = String::from_utf8_lossy(&request);
        assert!(text.starts_with("POST /v1/metrics "), "{text}");
        assert!(text.to_lowercase().contains("x-api-key: secret"), "{text}");
        assert!(text.contains("application/x-protobuf"), "{text}");
        assert!(text.contains("dsmr.energy") && text.contains("dsmr2mqtt.telegrams"), "{text}");
    }
}
