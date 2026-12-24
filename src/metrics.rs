//! The measurements this program reports: the meter's readings and its own
//! counters. One list, written out by the Prometheus page (`/metrics`) and the
//! OpenTelemetry export, so that both have the same values.

use crate::data::MeterData;
use crate::publisher::gas_device;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Only goes up (a meter register, a count).
    Counter,
    /// Goes up and down.
    Gauge,
}

/// What a measurement is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metric {
    /// OpenTelemetry name.
    pub name: &'static str,
    /// Prometheus name.
    pub prometheus: &'static str,
    pub kind: Kind,
    /// UCUM unit, as OpenTelemetry wants it.
    pub unit: &'static str,
    pub help: &'static str,
}

macro_rules! metric {
    ($id:ident, $name:literal, $prom:literal, $kind:ident, $unit:literal, $help:literal) => {
        pub const $id: Metric = Metric { name: $name, prometheus: $prom, kind: Kind::$kind, unit: $unit, help: $help };
    };
}

metric!(
    TELEGRAMS,
    "dsmr2mqtt.telegrams",
    "dsmr2mqtt_telegrams_total",
    Counter,
    "{telegram}",
    "Valid telegrams read from the meter."
);
metric!(
    REJECTED,
    "dsmr2mqtt.telegrams.rejected",
    "dsmr2mqtt_telegrams_rejected_total",
    Counter,
    "{telegram}",
    "Telegrams skipped: incomplete or a wrong CRC."
);
metric!(
    PARSE_ERRORS,
    "dsmr2mqtt.telegrams.parse_errors",
    "dsmr2mqtt_telegrams_parse_errors_total",
    Counter,
    "{telegram}",
    "Telegrams with lines that could not be read."
);
metric!(
    MESSAGES,
    "dsmr2mqtt.messages",
    "dsmr2mqtt_messages_total",
    Counter,
    "{message}",
    "MQTT messages handed to the client."
);
metric!(
    DROPPED,
    "dsmr2mqtt.messages.dropped",
    "dsmr2mqtt_messages_dropped_total",
    Counter,
    "{message}",
    "MQTT messages that could not be queued."
);
metric!(
    MQTT_CONNECTED,
    "dsmr2mqtt.mqtt.connected",
    "dsmr2mqtt_mqtt_connected",
    Gauge,
    "1",
    "1 when connected to the MQTT broker."
);
metric!(READY, "dsmr2mqtt.ready", "dsmr2mqtt_ready", Gauge, "1", "1 when the readiness check passes.");
metric!(
    TELEGRAM_AGE,
    "dsmr2mqtt.telegram.age",
    "dsmr2mqtt_last_telegram_age_seconds",
    Gauge,
    "s",
    "Seconds since the last valid telegram."
);
metric!(UPTIME, "dsmr2mqtt.uptime", "dsmr2mqtt_uptime_seconds", Gauge, "s", "Seconds since the program started.");
metric!(
    ENERGY,
    "dsmr.energy",
    "dsmr_energy_kilowatthours_total",
    Counter,
    "kW.h",
    "Meter register: energy delivered to or returned by the home, per tariff."
);
metric!(POWER, "dsmr.power", "dsmr_power_kilowatts", Gauge, "kW", "Power delivered to or returned by the home now.");
metric!(PHASE_POWER, "dsmr.phase.power", "dsmr_phase_power_kilowatts", Gauge, "kW", "Power per phase.");
metric!(VOLTAGE, "dsmr.phase.voltage", "dsmr_phase_voltage_volts", Gauge, "V", "Voltage per phase.");
metric!(CURRENT, "dsmr.phase.current", "dsmr_phase_current_amperes", Gauge, "A", "Current per phase.");
metric!(TARIFF, "dsmr.tariff", "dsmr_tariff", Gauge, "1", "The tariff in use (1 or 2).");
metric!(
    POWER_FAILURES,
    "dsmr.power_failures",
    "dsmr_power_failures_total",
    Counter,
    "{failure}",
    "Power failures counted by the meter, short or long."
);
metric!(
    VOLTAGE_EVENTS,
    "dsmr.voltage_events",
    "dsmr_voltage_events_total",
    Counter,
    "{event}",
    "Voltage sags and swells per phase counted by the meter."
);
metric!(
    GAS,
    "dsmr.gas",
    "dsmr_gas_cubic_meters_total",
    Counter,
    "m3",
    "Meter reading of the gas meter (or the M-bus meter used instead)."
);

/// Every metric, in the order they are written.
pub const ALL: &[Metric] = &[
    TELEGRAMS,
    REJECTED,
    PARSE_ERRORS,
    MESSAGES,
    DROPPED,
    MQTT_CONNECTED,
    READY,
    TELEGRAM_AGE,
    UPTIME,
    ENERGY,
    POWER,
    PHASE_POWER,
    VOLTAGE,
    CURRENT,
    TARIFF,
    POWER_FAILURES,
    VOLTAGE_EVENTS,
    GAS,
];

/// One value of a metric.
#[derive(Debug, Clone, PartialEq)]
pub struct Measurement {
    pub metric: Metric,
    pub labels: Vec<(&'static str, String)>,
    pub value: f64,
}

/// The program's own state, as [`crate::health::Health`] keeps it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Own {
    pub telegrams: u64,
    pub rejected: u64,
    pub parse_errors: u64,
    pub messages: u64,
    pub dropped: u64,
    pub mqtt_connected: bool,
    pub ready: bool,
    /// `None` before the first telegram.
    pub telegram_age: Option<f64>,
    pub uptime: f64,
}

/// Everything to report now. Meter values only once a telegram was read.
pub fn measurements(own: &Own, data: Option<&MeterData>) -> Vec<Measurement> {
    let mut out = Vec::new();
    let mut add = |metric: Metric, labels: &[(&'static str, &str)], value: f64| {
        out.push(Measurement { metric, labels: labels.iter().map(|&(k, v)| (k, v.to_string())).collect(), value });
    };

    add(TELEGRAMS, &[], own.telegrams as f64);
    add(REJECTED, &[], own.rejected as f64);
    add(PARSE_ERRORS, &[], own.parse_errors as f64);
    add(MESSAGES, &[], own.messages as f64);
    add(DROPPED, &[], own.dropped as f64);
    add(MQTT_CONNECTED, &[], f64::from(u8::from(own.mqtt_connected)));
    add(READY, &[], f64::from(u8::from(own.ready)));
    if let Some(age) = own.telegram_age {
        add(TELEGRAM_AGE, &[], age);
    }
    add(UPTIME, &[], own.uptime);

    let Some(d) = data else { return out };
    for (direction, registers) in [("delivered", d.delivered()), ("returned", d.returned())] {
        for (tariff, value) in ["1", "2"].into_iter().zip(registers) {
            add(ENERGY, &[("direction", direction), ("tariff", tariff)], value);
        }
    }
    add(POWER, &[("direction", "delivered")], d.p_in_total);
    add(POWER, &[("direction", "returned")], d.p_out_total);
    for (i, phase) in ["l1", "l2", "l3"].into_iter().enumerate() {
        // A single-phase meter sends nothing for l2 and l3.
        if [d.voltage[i], d.current[i], d.p_in[i], d.p_out[i]].iter().all(|&v| v == 0.0) {
            continue;
        }
        add(PHASE_POWER, &[("direction", "delivered"), ("phase", phase)], d.p_in[i]);
        add(PHASE_POWER, &[("direction", "returned"), ("phase", phase)], d.p_out[i]);
        if d.voltage[i] != 0.0 {
            add(VOLTAGE, &[("phase", phase)], d.voltage[i]);
        }
        add(CURRENT, &[("phase", phase)], d.current[i]);
        add(VOLTAGE_EVENTS, &[("kind", "sag"), ("phase", phase)], d.voltage_sags[i] as f64);
        add(VOLTAGE_EVENTS, &[("kind", "swell"), ("phase", phase)], d.voltage_swells[i] as f64);
    }
    if d.tariff != 0 {
        add(TARIFF, &[], f64::from(d.tariff));
    }
    add(POWER_FAILURES, &[("kind", "short")], d.power_failures as f64);
    add(POWER_FAILURES, &[("kind", "long")], d.power_failures_long as f64);
    if let Some(gas) = gas_device(d) {
        add(GAS, &[], gas.counter);
    }
    out
}

/// The Prometheus text format (0.0.4).
pub fn prometheus(measurements: &[Measurement]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for metric in ALL {
        let values: Vec<_> = measurements.iter().filter(|m| m.metric == *metric).collect();
        if values.is_empty() {
            continue;
        }
        let kind = if metric.kind == Kind::Counter { "counter" } else { "gauge" };
        let _ = writeln!(out, "# HELP {} {}\n# TYPE {} {kind}", metric.prometheus, metric.help, metric.prometheus);
        for m in values {
            let labels: Vec<_> = m.labels.iter().map(|(k, v)| format!("{k}=\"{}\"", escape(v))).collect();
            let labels = if labels.is_empty() { String::new() } else { format!("{{{}}}", labels.join(",")) };
            let _ = writeln!(out, "{}{labels} {}", metric.prometheus, m.value);
        }
    }
    out
}

fn escape(v: &str) -> String {
    v.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::MbusDevice;

    fn find<'a>(m: &'a [Measurement], metric: Metric, labels: &[(&str, &str)]) -> Option<&'a Measurement> {
        m.iter().find(|x| {
            x.metric == metric
                && x.labels.len() == labels.len()
                && labels.iter().all(|l| x.labels.iter().any(|(k, v)| *k == l.0 && v == l.1))
        })
    }

    #[test]
    fn names_are_unique() {
        for (i, a) in ALL.iter().enumerate() {
            for b in &ALL[i + 1..] {
                assert!(a.name != b.name && a.prometheus != b.prometheus, "{a:?} and {b:?}");
            }
        }
        for m in ALL {
            assert_eq!(m.kind == Kind::Counter, m.prometheus.ends_with("_total"), "{}", m.prometheus);
        }
    }

    #[test]
    fn only_own_values_before_a_telegram() {
        let m = measurements(&Own { telegrams: 2, ..Default::default() }, None);
        assert!(m.iter().all(|m| m.metric.name.starts_with("dsmr2mqtt.")));
        assert_eq!(find(&m, TELEGRAMS, &[]).unwrap().value, 2.0);
        assert!(find(&m, TELEGRAM_AGE, &[]).is_none(), "no age without a telegram");
    }

    #[test]
    fn meter_values() {
        let mut d = MeterData {
            e_in: [0.0, 100.0, 200.0],
            e_out: [0.0, 1.0, 2.0],
            p_in_total: 0.5,
            tariff: 2,
            voltage: [230.0, 0.0, 0.0],
            current: [2.0, 0.0, 0.0],
            p_in: [0.5, 0.0, 0.0],
            power_failures: 4,
            ..Default::default()
        };
        d.devices[1] = MbusDevice { device_type: 3, counter: 1234.5, counter_timestamp: 1, ..Default::default() };
        let m = measurements(&Own::default(), Some(&d));
        assert_eq!(find(&m, ENERGY, &[("direction", "delivered"), ("tariff", "2")]).unwrap().value, 200.0);
        assert_eq!(find(&m, ENERGY, &[("direction", "returned"), ("tariff", "1")]).unwrap().value, 1.0);
        assert_eq!(find(&m, POWER, &[("direction", "delivered")]).unwrap().value, 0.5);
        assert_eq!(find(&m, VOLTAGE, &[("phase", "l1")]).unwrap().value, 230.0);
        assert!(find(&m, VOLTAGE, &[("phase", "l2")]).is_none(), "single phase");
        assert_eq!(find(&m, TARIFF, &[]).unwrap().value, 2.0);
        assert_eq!(find(&m, POWER_FAILURES, &[("kind", "short")]).unwrap().value, 4.0);
        assert_eq!(find(&m, GAS, &[]).unwrap().value, 1234.5);
    }

    #[test]
    fn prometheus_text() {
        let d = MeterData { e_in: [0.0, 1.5, 0.0], ..Default::default() };
        let text = prometheus(&measurements(&Own { mqtt_connected: true, ..Default::default() }, Some(&d)));
        assert!(text.contains("# TYPE dsmr_energy_kilowatthours_total counter\n"), "{text}");
        assert!(
            text.contains("\ndsmr_energy_kilowatthours_total{direction=\"delivered\",tariff=\"1\"} 1.5\n"),
            "{text}"
        );
        assert!(text.contains("\ndsmr2mqtt_mqtt_connected 1\n"), "{text}");
        assert!(!text.contains("dsmr_gas"), "no gas meter");
        assert_eq!(escape("a\"b\\"), "a\\\"b\\\\");
    }
}
