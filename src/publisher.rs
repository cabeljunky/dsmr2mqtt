//! Turn meter readings into MQTT messages.
//!
//! Topics follow [dsmr-reader](https://github.com/dsmrreader/dsmr-reader);
//! how values are written depends on the [`Format`]. Only values that changed
//! since the previous telegram are sent, except after [`Publisher::reset`],
//! when everything is sent again.

use chrono::{DateTime, NaiveDate, TimeZone};
use chrono_tz::Tz;

use crate::data::{MbusDevice, MeterData};

/// Gas meters have M-bus device type 3.
const DEVICE_TYPE_GAS: u8 = 3;

/// How values are written in the messages.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    /// As dsmr-reader publishes them: power in kW, voltage with 1 decimal,
    /// current in whole A, times in ISO 8601 (UTC), every message retained.
    #[default]
    DsmrReader,
    /// As the original C dsmr2mqtt: power in W, voltage and current with 3
    /// decimals, times in Unix seconds, only gas messages retained.
    Legacy,
}

impl Format {
    /// Power from the meter in kW (or kvar).
    fn power(self, kw: f64) -> String {
        match self {
            Format::DsmrReader => format!("{kw:.3}"),
            Format::Legacy => format!("{:.0}", kw * 1000.0),
        }
    }

    fn voltage(self, volt: f64) -> String {
        match self {
            Format::DsmrReader => format!("{volt:.1}"),
            Format::Legacy => format!("{volt:.3}"),
        }
    }

    fn current(self, ampere: f64) -> String {
        match self {
            // dsmr-reader stores current as an integer, dropping the decimals
            Format::DsmrReader => format!("{}", ampere.trunc() as i64),
            Format::Legacy => format!("{ampere:.3}"),
        }
    }

    /// A Unix time.
    fn time(self, unix: i64) -> String {
        match self {
            Format::DsmrReader => DateTime::from_timestamp(unix, 0)
                .map(|t| t.format("%Y-%m-%dT%H:%M:%SZ").to_string())
                .unwrap_or_default(),
            Format::Legacy => unix.to_string(),
        }
    }

    /// The P1 version, e.g. `50` (dsmr-reader, as the meter sends it) or `5.0`.
    fn version(self, major: u8, minor: u8) -> String {
        match self {
            Format::DsmrReader => format!("{major:X}{minor:X}"),
            Format::Legacy => format!("{major}.{minor}"),
        }
    }

    /// Whether every message is retained (otherwise only gas messages).
    fn retain_all(self) -> bool {
        self == Format::DsmrReader
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub topic: String,
    pub payload: String,
    pub retain: bool,
}

pub struct Publisher {
    prefix: String,
    tz: Tz,
    format: Format,
    /// What we sent last; `None` means send everything.
    prev: Option<MeterData>,

    // Daily totals: meter readings at the start of the day
    day: Option<NaiveDate>,
    e_in_day_start: f64,
    e_out_day_start: f64,

    // Last gas reading, for the flow rate
    last_gas_count: f64,
    last_gas_timestamp: i64,
}

impl Publisher {
    /// `prefix` is the first topic level (`dsmr` by default), `tz` the time
    /// zone that decides when a day starts.
    pub fn new(prefix: impl Into<String>, tz: Tz, format: Format) -> Self {
        Self {
            prefix: prefix.into().trim_end_matches('/').to_string(),
            tz,
            format,
            prev: None,
            day: None,
            e_in_day_start: 0.0,
            e_out_day_start: 0.0,
            last_gas_count: 0.0,
            last_gas_timestamp: 0,
        }
    }

    /// Change topic prefix, time zone and format. Everything is sent again
    /// with the next telegram; daily totals and the gas rate carry on.
    pub fn reconfigure(&mut self, prefix: impl Into<String>, tz: Tz, format: Format) {
        self.prefix = prefix.into().trim_end_matches('/').to_string();
        self.tz = tz;
        self.format = format;
        self.prev = None;
    }

    /// Send every value again with the next telegram (e.g. after Home
    /// Assistant restarts, or after reconnecting to the broker).
    pub fn reset(&mut self) {
        self.prev = None;
    }

    pub fn messages(&mut self, data: &MeterData) -> Vec<Message> {
        let prev = self.prev.take();
        let f = self.format;
        let mut e =
            Emitter { prefix: &self.prefix, prev: prev.as_ref(), data, retain: f.retain_all(), out: Vec::new() };
        let power = move |v| f.power(v);
        let time = move |v| f.time(v);

        // Energy used and returned today
        let e_in: f64 = data.delivered().iter().sum();
        let e_out: f64 = data.returned().iter().sum();
        let today = self.tz.timestamp_opt(data.timestamp, 0).single().map(|t| t.date_naive());
        if today != self.day {
            self.day = today;
            self.e_in_day_start = e_in;
            self.e_out_day_start = e_out;
        }
        if self.e_in_day_start != 0.0 || self.e_out_day_start != 0.0 {
            e.send("reading/electricity_delivered_today", fixed3(e_in - self.e_in_day_start));
            e.send("reading/electricity_returned_today", fixed3(e_out - self.e_out_day_start));
        }

        // Not every meter sends its P1 version (1-3:0.2.8), e.g. Fluvius meters don't.
        e.if_present(
            "meter-stats/dsmr_version",
            |d| Some((d.p1_version_major, d.p1_version_minor)).filter(|&v| v != (0, 0)),
            |(a, b)| f.version(a, b),
        );
        e.on_change("reading/id", |d| d.equipment_id.clone(), |v| v);
        e.on_change("meter-stats/electricity_tariff", |d| d.tariff, |v| v.to_string());
        e.on_change("meter-stats/switch_pos", |d| d.switch_position, |v| v.to_string());
        e.on_change("meter-stats/message_short", |d| d.text_message_codes.clone(), |v| v);
        e.on_change("meter-stats/message_long", |d| d.text_message.clone(), |v| v);
        e.on_change("reading/timestamp", |d| d.timestamp, time);

        e.on_change("reading/electricity_currently_delivered", |d| d.p_in_total, power);
        e.on_change("reading/electricity_currently_returned", |d| d.p_out_total, power);
        for (i, l) in ["l1", "l2", "l3"].iter().enumerate() {
            e.on_change(&format!("reading/phase_currently_delivered_{l}"), |d| d.p_in[i], power);
            e.on_change(&format!("reading/phase_currently_returned_{l}"), |d| d.p_out[i], power);
        }

        e.on_change("reading/electricity_delivered_1", |d| d.delivered()[0], fixed3);
        e.on_change("reading/electricity_delivered_2", |d| d.delivered()[1], fixed3);
        e.on_change("reading/electricity_returned_1", |d| d.returned()[0], fixed3);
        e.on_change("reading/electricity_returned_2", |d| d.returned()[1], fixed3);

        for (i, l) in ["l1", "l2", "l3"].iter().enumerate() {
            e.on_change(&format!("reading/phase_voltage_{l}"), |d| d.voltage[i], |v| f.voltage(v));
        }
        for (i, l) in ["l1", "l2", "l3"].iter().enumerate() {
            e.on_change(&format!("reading/phase_power_current_{l}"), |d| d.current[i], |v| f.current(v));
        }

        e.on_change("meter-stats/power_failure_count", |d| d.power_failures, |v| v.to_string());
        e.on_change("meter-stats/long_power_failure_count", |d| d.power_failures_long, |v| v.to_string());
        for (i, l) in ["l1", "l2", "l3"].iter().enumerate() {
            e.on_change(&format!("meter-stats/voltage_sag_count_{l}"), |d| d.voltage_sags[i], |v| v.to_string());
        }
        for (i, l) in ["l1", "l2", "l3"].iter().enumerate() {
            e.on_change(&format!("meter-stats/voltage_swell_count_{l}"), |d| d.voltage_swells[i], |v| v.to_string());
        }

        // Objects only some meters send (not part of dsmr-reader's topics)
        e.if_present("meter-stats/version_info", |d| d.version_info.clone(), |v| v);
        e.if_present("reading/electricity_average_demand", |d| d.average_demand, power);
        e.if_present("reading/electricity_maximum_demand_month", |d| d.max_demand_month.map(|m| m.1), power);
        e.if_present("reading/electricity_maximum_demand_month_timestamp", |d| d.max_demand_month.map(|m| m.0), time);
        e.if_present("reading/reactive_currently_delivered", |d| d.reactive_in_total, power);
        e.if_present("reading/reactive_currently_returned", |d| d.reactive_out_total, power);
        e.if_present("reading/reactive_delivered_total", |d| d.reactive_energy_in, fixed3);
        e.if_present("reading/reactive_returned_total", |d| d.reactive_energy_out, fixed3);
        for (i, l) in ["l1", "l2", "l3"].iter().enumerate() {
            e.if_present(&format!("reading/phase_reactive_currently_delivered_{l}"), |d| d.reactive_in[i], power);
            e.if_present(&format!("reading/phase_reactive_currently_returned_{l}"), |d| d.reactive_out[i], power);
            e.if_present(&format!("meter-stats/fuse_threshold_{l}"), |d| d.fuse_threshold[i], fixed3);
        }

        // Gas, always retained: the meter only reports it every 5 minutes (or hour).
        e.retain = true;
        let gas = gas_device(data);
        let prev_gas = prev.as_ref().and_then(gas_device);
        if let Some(gas) = gas.filter(|g| g.counter_timestamp != self.last_gas_timestamp) {
            if prev_gas.is_none_or(|p| p.counter_timestamp != gas.counter_timestamp) {
                e.send("reading/extra_device_timestamp", f.time(gas.counter_timestamp));
            }
            if prev_gas.is_none_or(|p| p.counter != gas.counter) {
                e.send("reading/extra_device_delivered", fixed3(gas.counter));

                // Flow in m³ per hour since the previous reading
                let seconds = gas.counter_timestamp - self.last_gas_timestamp;
                if self.last_gas_timestamp != 0 && seconds > 0 {
                    let rate = (gas.counter - self.last_gas_count) * 3600.0 / seconds as f64;
                    e.send("reading/extra_device_delivered_rate", fixed3(rate));
                }
            }
            self.last_gas_count = gas.counter;
            self.last_gas_timestamp = gas.counter_timestamp;
        }

        let out = e.out;
        self.prev = Some(data.clone());
        out
    }
}

/// Collects the messages for one telegram.
struct Emitter<'a> {
    prefix: &'a str,
    /// What was sent last; `None` means send everything.
    prev: Option<&'a MeterData>,
    data: &'a MeterData,
    /// Retain flag for the messages.
    retain: bool,
    out: Vec<Message>,
}

impl Emitter<'_> {
    fn send(&mut self, topic: &str, payload: String) {
        self.out.push(Message { topic: format!("{}/{topic}", self.prefix), payload, retain: self.retain });
    }

    /// Send the value `get` picks from the data, formatted by `fmt`, when it
    /// differs from the previous telegram.
    fn on_change<T: PartialEq>(&mut self, topic: &str, get: impl Fn(&MeterData) -> T, fmt: impl Fn(T) -> String) {
        let value = get(self.data);
        if self.prev.is_none_or(|p| get(p) != value) {
            self.send(topic, fmt(value));
        }
    }

    /// Like [`Self::on_change`], for values not every meter sends: nothing is
    /// sent for meters that never sent the value.
    fn if_present<T: PartialEq>(
        &mut self,
        topic: &str,
        get: impl Fn(&MeterData) -> Option<T>,
        fmt: impl Fn(T) -> String,
    ) {
        if let Some(value) = get(self.data)
            && self.prev.is_none_or(|p| get(p).as_ref() != Some(&value))
        {
            self.send(topic, fmt(value));
        }
    }
}

fn fixed3(value: f64) -> String {
    format!("{value:.3}")
}

/// The gas meter, like dsmr-reader picks it: of the M-bus devices with a
/// reading, gas meters (type 3) come first, then the most recent reading wins
/// (a disconnected device keeps reporting the same old time).
/// The M-bus meter whose reading is published as gas: a gas meter first,
/// then the newest reading.
pub fn gas_device(data: &MeterData) -> Option<&MbusDevice> {
    let with_reading = || data.devices.iter().filter(|d| d.counter_timestamp != 0);
    with_reading()
        .filter(|d| d.device_type == DEVICE_TYPE_GAS)
        .max_by_key(|d| d.counter_timestamp)
        .or_else(|| with_reading().max_by_key(|d| d.counter_timestamp))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TZ: Tz = chrono_tz::Europe::Amsterdam;

    fn payloads(messages: &[Message]) -> std::collections::HashMap<&str, &str> {
        messages.iter().map(|m| (m.topic.as_str(), m.payload.as_str())).collect()
    }

    #[test]
    fn format_values() {
        let (r, l) = (Format::DsmrReader, Format::Legacy);
        assert_eq!((r.power(1.2346), l.power(1.2346)), ("1.235".into(), "1235".into()));
        assert_eq!((r.voltage(230.05), l.voltage(230.05)), ("230.1".into(), "230.050".into()));
        assert_eq!((r.current(4.9), l.current(4.9)), ("4".into(), "4.900".into()));
        assert_eq!((r.time(0), l.time(0)), ("1970-01-01T00:00:00Z".into(), "0".into()));
        assert_eq!((r.version(4, 2), l.version(4, 2)), ("42".into(), "4.2".into()));
        assert!(r.retain_all() && !l.retain_all());
    }

    fn device(device_type: u8, counter: f64, counter_timestamp: i64) -> MbusDevice {
        MbusDevice { device_type, counter, counter_timestamp, ..Default::default() }
    }

    #[test]
    fn gas_meter_choice() {
        let mut d = MeterData::default();
        assert!(gas_device(&d).is_none(), "no readings");

        d.devices[0] = device(7, 1.0, 300); // water, newest
        d.devices[1] = device(3, 2.0, 100); // gas
        d.devices[2] = device(3, 3.0, 200); // gas, newer
        assert_eq!(gas_device(&d).unwrap().counter, 3.0, "newest gas meter");

        d.devices[1] = MbusDevice::default();
        d.devices[2] = MbusDevice::default();
        assert_eq!(gas_device(&d).unwrap().counter, 1.0, "no gas meter: newest device");
    }

    #[test]
    fn daily_totals_start_again_at_midnight() {
        let mut p = Publisher::new("dsmr", TZ, Format::DsmrReader);
        // 2023-02-01 23:00 CET
        let mut d = MeterData { timestamp: 1675288800, e_in: [0.0, 10.0, 0.0], ..Default::default() };
        p.messages(&d);
        d.e_in[1] = 11.5;
        d.timestamp += 1800;
        assert_eq!(payloads(&p.messages(&d))["dsmr/reading/electricity_delivered_today"], "1.500");
        // 00:30 CET, the next day
        d.timestamp += 3600;
        d.e_in[1] = 12.0;
        assert_eq!(payloads(&p.messages(&d))["dsmr/reading/electricity_delivered_today"], "0.000");
    }

    #[test]
    fn no_daily_totals_without_readings() {
        let mut p = Publisher::new("dsmr", TZ, Format::DsmrReader);
        let m = p.messages(&MeterData::default());
        assert!(!payloads(&m).contains_key("dsmr/reading/electricity_delivered_today"));
    }

    #[test]
    fn gas_rate() {
        let mut p = Publisher::new("dsmr", TZ, Format::DsmrReader);
        let mut d = MeterData::default();
        d.devices[0] = device(3, 100.0, 1_000_000);
        assert!(!payloads(&p.messages(&d)).contains_key("dsmr/reading/extra_device_delivered_rate"));

        d.devices[0] = device(3, 100.5, 1_001_800); // 0.5 m³ in 30 minutes
        assert_eq!(payloads(&p.messages(&d))["dsmr/reading/extra_device_delivered_rate"], "1.000");

        // Same reading again: nothing about gas
        let m = p.messages(&d);
        assert!(m.iter().all(|m| !m.topic.contains("extra_device")));

        // Time going back (a device swapped): no rate
        d.devices[0] = device(3, 50.0, 900_000);
        let m = p.messages(&d);
        assert_eq!(payloads(&m)["dsmr/reading/extra_device_delivered"], "50.000");
        assert!(!payloads(&m).contains_key("dsmr/reading/extra_device_delivered_rate"));
    }

    #[test]
    fn values_only_some_meters_send() {
        let mut p = Publisher::new("dsmr", TZ, Format::DsmrReader);
        let mut d = MeterData::default();
        assert!(!payloads(&p.messages(&d)).contains_key("dsmr/meter-stats/fuse_threshold_l1"));
        d.fuse_threshold[0] = Some(25.0);
        assert_eq!(payloads(&p.messages(&d))["dsmr/meter-stats/fuse_threshold_l1"], "25.000");
        assert!(!payloads(&p.messages(&d)).contains_key("dsmr/meter-stats/fuse_threshold_l1"), "unchanged");
    }

    #[test]
    fn reconfigure_resends_with_new_settings() {
        let mut p = Publisher::new("dsmr", TZ, Format::DsmrReader);
        let d = MeterData { timestamp: 1675288800, e_in: [0.0, 10.0, 0.0], p_in_total: 0.5, ..Default::default() };
        p.messages(&d);
        p.reconfigure("home/meter/", TZ, Format::Legacy);
        let m = p.messages(&d);
        let m = payloads(&m);
        assert_eq!(m["home/meter/reading/electricity_currently_delivered"], "500");
        // The day's start reading is kept
        assert_eq!(m["home/meter/reading/electricity_delivered_today"], "0.000");
    }
}
