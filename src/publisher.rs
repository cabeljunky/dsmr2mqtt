//! Turn meter readings into MQTT messages.
//!
//! Topics follow [dsmr-reader](https://github.com/dsmrreader/dsmr-reader),
//! including those that Home Assistant's DSMR Reader integration reads;
//! how values are written depends on the [`Format`]. Only values that changed
//! since the previous telegram are sent, except after [`Publisher::reset`],
//! when everything is sent again.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, TimeZone};
use chrono_tz::Tz;

use crate::data::{MbusDevice, MeterData};

/// Gas meters have M-bus device type 3.
const DEVICE_TYPE_GAS: u8 = 3;
/// A device that does not say what it is (no 0-n:24.1.0 in the telegram).
const DEVICE_TYPE_UNKNOWN: u8 = 0;
/// Length of the quarter hour of the peak, in seconds; quarters start at :00, :15, :30 and :45.
const QUARTER: i64 = 900;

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

    /// Computed values, by topic, as they were last sent (cleared to send them again).
    sent: HashMap<String, String>,

    // Daily totals: meter readings at the start of the day, per tariff
    day: Option<NaiveDate>,
    e_in_day_start: [f64; 2],
    e_out_day_start: [f64; 2],
    gas_day_start: Option<f64>,

    // Last gas reading, for the flow rate and the gas used since then
    last_gas_count: f64,
    last_gas_timestamp: i64,

    /// The quarter hour so far, and the average power of the last whole quarter.
    quarter: Option<Quarter>,
    peak: Option<Peak>,

    /// Telegrams rejected since the start (bad CRC, cut off).
    rejected: u64,
}

/// The readings of one quarter hour: its start, and the first and last (time, kWh delivered).
#[derive(Debug, Clone, Copy)]
struct Quarter {
    start: i64,
    first: (i64, f64),
    last: (i64, f64),
    /// Whether the first reading is from the beginning of the quarter, not from a start in the middle of it.
    whole: bool,
}

/// The average power delivered in a quarter hour, as dsmr-reader's quarter-hour peak.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Peak {
    read_at_start: i64,
    read_at_end: i64,
    /// kW
    average: f64,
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
            sent: HashMap::new(),
            day: None,
            e_in_day_start: [0.0; 2],
            e_out_day_start: [0.0; 2],
            gas_day_start: None,
            last_gas_count: 0.0,
            last_gas_timestamp: 0,
            quarter: None,
            peak: None,
            rejected: 0,
        }
    }

    /// Change topic prefix, time zone and format. Everything is sent again
    /// with the next telegram; daily totals and the gas rate carry on.
    pub fn reconfigure(&mut self, prefix: impl Into<String>, tz: Tz, format: Format) {
        self.prefix = prefix.into().trim_end_matches('/').to_string();
        self.tz = tz;
        self.format = format;
        self.reset();
    }

    /// Send every value again with the next telegram (e.g. after Home
    /// Assistant restarts, or after reconnecting to the broker).
    pub fn reset(&mut self) {
        self.prev = None;
        self.sent.clear();
    }

    /// Count a rejected telegram; the count goes out with the next telegram.
    pub fn count_rejected(&mut self) {
        self.rejected += 1;
    }

    pub fn messages(&mut self, data: &MeterData) -> Vec<Message> {
        let prev = self.prev.take();
        let f = self.format;
        let mut e = Emitter {
            prefix: &self.prefix,
            prev: prev.as_ref(),
            data,
            retain: f.retain_all(),
            sent: &mut self.sent,
            out: Vec::new(),
        };
        let power = move |v| f.power(v);
        let time = move |v| f.time(v);
        let gas = gas_device(data);

        // Energy used and returned today, from the readings at the first telegram of the day
        let (delivered, returned) = (data.delivered(), data.returned());
        let today = self.tz.timestamp_opt(data.timestamp, 0).single().map(|t| t.date_naive());
        if today != self.day {
            self.day = today;
            self.e_in_day_start = delivered;
            self.e_out_day_start = returned;
            // the last gas reading before midnight; without one, the first of the day
            self.gas_day_start = (self.last_gas_timestamp != 0).then_some(self.last_gas_count);
        }
        if self.gas_day_start.is_none() {
            self.gas_day_start = gas.map(|g| g.counter);
        }
        let start = (self.e_in_day_start, self.e_out_day_start);
        if start != ([0.0; 2], [0.0; 2]) {
            let used = [delivered[0] - start.0[0], delivered[1] - start.0[1]];
            let back = [returned[0] - start.1[0], returned[1] - start.1[1]];
            e.send("reading/electricity_delivered_today", fixed3(used[0] + used[1]));
            e.send("reading/electricity_returned_today", fixed3(back[0] + back[1]));
            // as dsmr-reader's day totals, which Home Assistant's DSMR Reader reads
            e.changed("day-consumption/electricity1", fixed3(used[0]));
            e.changed("day-consumption/electricity2", fixed3(used[1]));
            e.changed("day-consumption/electricity1_returned", fixed3(back[0]));
            e.changed("day-consumption/electricity2_returned", fixed3(back[1]));
            e.changed("day-consumption/electricity_merged", fixed3(used[0] + used[1]));
            e.changed("day-consumption/electricity_returned_merged", fixed3(back[0] + back[1]));
        }
        if let (Some(g), Some(start)) = (gas, self.gas_day_start) {
            e.changed("day-consumption/gas", fixed3(g.counter - start));
        }

        // The average power of each whole quarter hour, as dsmr-reader's quarter-hour peak
        if data.timestamp != 0 {
            let (t, kwh) = (data.timestamp, delivered[0] + delivered[1]);
            let start = t - t.rem_euclid(QUARTER);
            match &mut self.quarter {
                Some(q) if q.start == start => q.last = (t, kwh),
                // the clock went back: start again
                Some(q) if q.start > start => self.quarter = Some(Quarter::new(start, t, kwh, false)),
                _ => {
                    if let Some(peak) = self.quarter.and_then(|q| q.peak()) {
                        self.peak = Some(peak);
                    }
                    let whole = self.quarter.is_some();
                    self.quarter = Some(Quarter::new(start, t, kwh, whole));
                }
            }
        }
        if let Some(peak) = self.peak {
            e.changed("consumption/quarter-hour-peak-electricity/read_at_start", f.time(peak.read_at_start));
            e.changed("consumption/quarter-hour-peak-electricity/read_at_end", f.time(peak.read_at_end));
            e.changed("consumption/quarter-hour-peak-electricity/average_delivered", f.power(peak.average));
        }
        e.changed("meter-stats/rejected_telegrams", self.rejected.to_string());

        // Not every meter sends its P1 version (1-3:0.2.8), e.g. Fluvius meters don't.
        e.if_present(
            "meter-stats/dsmr_version",
            |d| Some((d.p1_version_major, d.p1_version_minor)).filter(|&v| v != (0, 0)),
            |(a, b)| f.version(a, b),
        );
        e.on_change("reading/id", |d| d.equipment_id.clone(), |v| v);
        // 0: the meter sends no tariff (Home Assistant would show anything but 1 as "high")
        e.if_present("meter-stats/electricity_tariff", |d| Some(d.tariff).filter(|&t| t != 0), |v| v.to_string());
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
        let prev_gas = prev.as_ref().and_then(gas_device);
        if let Some(gas) = gas.filter(|g| g.counter_timestamp != self.last_gas_timestamp) {
            if prev_gas.is_none_or(|p| p.counter_timestamp != gas.counter_timestamp) {
                e.send("reading/extra_device_timestamp", f.time(gas.counter_timestamp));
                // dsmr-reader: a DSMR 4 meter's hourly reading is of the hour before
                let shift = if data.p1_version_major == 4 { 3600 } else { 0 };
                e.send("consumption/gas/read_at", f.time(gas.counter_timestamp - shift));
            }
            if prev_gas.is_none_or(|p| p.counter != gas.counter) {
                e.send("reading/extra_device_delivered", fixed3(gas.counter));
                e.send("consumption/gas/delivered", fixed3(gas.counter));
            }
            // Since the previous reading: the gas used (m³), and the flow (m³ per hour), also 0 when
            // nothing was used. Not after a time going back, or a lower count: another meter.
            let seconds = gas.counter_timestamp - self.last_gas_timestamp;
            let used = gas.counter - self.last_gas_count;
            if self.last_gas_timestamp != 0 && seconds > 0 && used >= 0.0 {
                e.send("consumption/gas/currently_delivered", fixed3(used));
                e.send("reading/extra_device_delivered_rate", fixed3(used * 3600.0 / seconds as f64));
            }
            self.last_gas_count = gas.counter;
            self.last_gas_timestamp = gas.counter_timestamp;
        }

        let out = e.out;
        self.prev = Some(data.clone());
        out
    }
}

impl Quarter {
    fn new(start: i64, t: i64, kwh: f64, whole: bool) -> Self {
        Self { start, first: (t, kwh), last: (t, kwh), whole }
    }

    /// The average power of the quarter, in kW: only of a whole one, with two readings or more, and a
    /// meter that did not go back.
    fn peak(self) -> Option<Peak> {
        let (seconds, kwh) = (self.last.0 - self.first.0, self.last.1 - self.first.1);
        (self.whole && seconds > 0 && kwh >= 0.0).then(|| Peak {
            read_at_start: self.first.0,
            read_at_end: self.last.0,
            average: kwh * 3600.0 / seconds as f64,
        })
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
    /// Computed values as they were last sent, by topic.
    sent: &'a mut HashMap<String, String>,
    out: Vec<Message>,
}

impl Emitter<'_> {
    fn send(&mut self, topic: &str, payload: String) {
        self.out.push(Message { topic: format!("{}/{topic}", self.prefix), payload, retain: self.retain });
    }

    /// Send a value that is computed, not read from the telegram, when it differs from what was sent.
    fn changed(&mut self, topic: &str, payload: String) {
        if self.sent.get(topic) != Some(&payload) {
            self.sent.insert(topic.to_string(), payload.clone());
            self.send(topic, payload);
        }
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

/// The M-bus meter whose reading is published as gas, like dsmr-reader picks
/// it: of the devices with a reading, gas meters (type 3) come first, and the
/// most recent reading wins (a disconnected device keeps reporting the same
/// old time). Without a gas meter, a device that does not say what it is;
/// never a water, heat or other meter.
pub fn gas_device(data: &MeterData) -> Option<&MbusDevice> {
    let newest = |kind: u8| {
        data.devices
            .iter()
            .filter(|d| d.counter_timestamp != 0 && d.device_type == kind)
            .max_by_key(|d| d.counter_timestamp)
    };
    newest(DEVICE_TYPE_GAS).or_else(|| newest(DEVICE_TYPE_UNKNOWN))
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
        assert!(gas_device(&d).is_none(), "a water meter is not published as gas");

        d.devices[3] = device(0, 4.0, 100);
        assert_eq!(gas_device(&d).unwrap().counter, 4.0, "no gas meter: a device that does not say what it is");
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

    /// One telegram at `t` with `kwh` delivered (tariff 1), and the messages of it.
    fn at(p: &mut Publisher, t: i64, kwh: f64) -> Vec<Message> {
        p.messages(&MeterData { timestamp: t, e_in: [0.0, kwh, 0.0], ..Default::default() })
    }

    #[test]
    fn quarter_hour_peak_of_whole_quarters() {
        let mut p = Publisher::new("dsmr", TZ, Format::DsmrReader);
        let q = 1675288800; // 2023-02-01 22:00 UTC, the start of a quarter
        at(&mut p, q + 300, 10.0); // started in the middle of a quarter
        let m = at(&mut p, q + 900, 10.5);
        assert!(!payloads(&m).contains_key("dsmr/consumption/quarter-hour-peak-electricity/average_delivered"));
        at(&mut p, q + 1790, 11.0);
        let m = at(&mut p, q + 1800, 11.1);
        let m = payloads(&m);
        // 0.5 kWh in 890 seconds
        assert_eq!(m["dsmr/consumption/quarter-hour-peak-electricity/average_delivered"], "2.022");
        assert_eq!(m["dsmr/consumption/quarter-hour-peak-electricity/read_at_start"], "2023-02-01T22:15:00Z");
        assert_eq!(m["dsmr/consumption/quarter-hour-peak-electricity/read_at_end"], "2023-02-01T22:29:50Z");
        let m = at(&mut p, q + 1810, 11.2);
        assert!(m.iter().all(|m| !m.topic.contains("quarter-hour")), "sent once a quarter");
    }

    #[test]
    fn day_consumption_per_tariff() {
        let mut p = Publisher::new("dsmr", TZ, Format::DsmrReader);
        let mut d =
            MeterData { timestamp: 1675288800, e_in: [0.0, 10.0, 20.0], e_out: [0.0, 1.0, 2.0], ..Default::default() };
        d.devices[0] = device(3, 100.0, 1675288500);
        p.messages(&d);
        d.timestamp += 600;
        d.e_in = [0.0, 10.25, 21.0];
        d.e_out = [0.0, 1.0, 2.5];
        d.devices[0] = device(3, 100.75, 1675289100);
        let m = p.messages(&d);
        let m = payloads(&m);
        assert_eq!(m["dsmr/day-consumption/electricity1"], "0.250");
        assert_eq!(m["dsmr/day-consumption/electricity2"], "1.000");
        assert_eq!(m["dsmr/day-consumption/electricity_merged"], "1.250");
        assert!(!m.contains_key("dsmr/day-consumption/electricity1_returned"), "still 0.000: not sent again");
        assert_eq!(m["dsmr/day-consumption/electricity2_returned"], "0.500");
        assert_eq!(m["dsmr/day-consumption/electricity_returned_merged"], "0.500");
        assert_eq!(m["dsmr/day-consumption/gas"], "0.750");
        let m = p.messages(&d);
        assert!(m.iter().all(|m| !m.topic.contains("day-consumption")), "unchanged: not sent again");
        p.reset();
        assert!(payloads(&p.messages(&d)).contains_key("dsmr/day-consumption/electricity1"), "after a reset");
    }

    #[test]
    fn gas_consumption_as_dsmr_reader() {
        let mut p = Publisher::new("dsmr", TZ, Format::DsmrReader);
        let mut d = MeterData { p1_version_major: 5, ..Default::default() };
        d.devices[0] = device(3, 100.0, 1_000_000);
        let m = p.messages(&d);
        let m = payloads(&m);
        assert_eq!(m["dsmr/consumption/gas/delivered"], "100.000");
        assert_eq!(m["dsmr/consumption/gas/read_at"], "1970-01-12T13:46:40Z");
        assert!(!m.contains_key("dsmr/consumption/gas/currently_delivered"), "nothing to compare with");

        d.devices[0] = device(3, 100.5, 1_000_300);
        assert_eq!(payloads(&p.messages(&d))["dsmr/consumption/gas/currently_delivered"], "0.500");

        // a new reading without gas used: 0, not the old value
        d.devices[0] = device(3, 100.5, 1_000_600);
        let m = p.messages(&d);
        let m = payloads(&m);
        assert_eq!(m["dsmr/consumption/gas/currently_delivered"], "0.000");
        assert_eq!(m["dsmr/reading/extra_device_delivered_rate"], "0.000");

        // DSMR 4: the hourly reading is of the hour before
        let mut p = Publisher::new("dsmr", TZ, Format::DsmrReader);
        d.p1_version_major = 4;
        assert_eq!(payloads(&p.messages(&d))["dsmr/consumption/gas/read_at"], "1970-01-12T12:56:40Z");
    }

    #[test]
    fn no_tariff_without_one_from_the_meter() {
        let mut p = Publisher::new("dsmr", TZ, Format::DsmrReader);
        assert!(!payloads(&p.messages(&MeterData::default())).contains_key("dsmr/meter-stats/electricity_tariff"));
    }

    #[test]
    fn rejected_telegrams_are_counted() {
        let mut p = Publisher::new("dsmr", TZ, Format::DsmrReader);
        let d = MeterData::default();
        assert_eq!(payloads(&p.messages(&d))["dsmr/meter-stats/rejected_telegrams"], "0");
        p.count_rejected();
        p.count_rejected();
        assert_eq!(payloads(&p.messages(&d))["dsmr/meter-stats/rejected_telegrams"], "2");
        assert!(!payloads(&p.messages(&d)).contains_key("dsmr/meter-stats/rejected_telegrams"), "unchanged");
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
