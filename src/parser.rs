//! Parser for DSMR P1 telegrams.
//!
//! A telegram looks like this (lines end in CR LF):
//!
//! ```text
//! /ISk5\2MT382-1000
//!
//! 1-3:0.2.8(50)
//! 0-0:1.0.0(101209113020W)
//! 1-0:1.8.1(123456.789*kWh)
//! ...
//! !EF2F
//! ```
//!
//! Each data line is an OBIS reference followed by one or more values in
//! parentheses. The parser updates a [`MeterData`] in place, so a value the
//! meter leaves out of a telegram (or that fails to parse) keeps its last
//! known value.

use chrono::{NaiveDate, TimeZone};
use chrono_tz::Tz;
use log::{debug, warn};

use crate::data::{MAX_DEVS, MAX_EVENTS, MAX_PHASES, MAX_TARIFFS, MeterData, PowerFailureEvent};

/// What we learned about the telegram itself, apart from its data.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ParseReport {
    /// CRC the telegram carries after its `!`, if any.
    pub crc: Option<u16>,
    /// Whether the end-of-telegram line (`!`) was seen.
    pub complete: bool,
    /// Whether the telegram contained its own timestamp (DSMR 2 meters send none).
    pub has_timestamp: bool,
    /// Number of lines that looked like known objects but could not be parsed.
    pub errors: usize,
    /// Number of objects this parser does not know.
    pub unknown: usize,
}

/// Parse a telegram into `data`. `tz` is the meter's time zone, used to turn
/// the meter's local timestamps into Unix time.
pub fn parse_telegram(telegram: &[u8], data: &mut MeterData, tz: Tz) -> ParseReport {
    let text = String::from_utf8_lossy(telegram);
    let mut report = ParseReport::default();

    for line in logical_lines(&text) {
        if let Some(header) = line.strip_prefix('/') {
            data.header = header.to_string();
            debug!("Header: {header}");
        } else if let Some(crc) = line.strip_prefix('!') {
            report.complete = true;
            report.crc = u16::from_str_radix(crc.trim(), 16).ok();
            break;
        } else if let Some((obis, values)) = split_object(&line) {
            match apply_object(obis, &values, data, tz, &mut report) {
                Ok(true) => {}
                Ok(false) => {
                    report.unknown += 1;
                    debug!("Ignoring unknown object: {line}");
                }
                Err(()) => {
                    report.errors += 1;
                    warn!("Could not parse line: {line}");
                }
            }
        } else {
            report.errors += 1;
            warn!("Could not parse line: {line}");
        }
    }
    report
}

/// Split the telegram into lines, dropping empty ones. DSMR 3 meters put the
/// gas reading of a "profile generic" object on its own line, starting with
/// `(`: such lines are joined to the line before.
fn logical_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        match lines.last_mut() {
            Some(prev) if line.starts_with('(') && !prev.starts_with('/') => prev.push_str(line),
            _ => lines.push(line.to_string()),
        }
    }
    lines
}

/// Split `1-0:1.8.1*01(123.4*kWh)(...)` into the OBIS reference (billing
/// period suffix removed) and the list of values between parentheses.
fn split_object(line: &str) -> Option<(&str, Vec<&str>)> {
    let open = line.find('(')?;
    let mut obis = &line[..open];
    if let Some(star) = obis.find('*') {
        obis = &obis[..star];
    }
    if obis.is_empty() {
        return None;
    }

    let mut values = Vec::new();
    let mut rest = &line[open..];
    while !rest.is_empty() {
        let inner = rest.strip_prefix('(')?;
        let close = inner.find(')')?;
        values.push(&inner[..close]);
        rest = &inner[close + 1..];
    }
    Some((obis, values))
}

type ObjectResult = Result<bool, ()>;

/// Store one object in `data`. Returns `Ok(false)` for objects we don't
/// know, `Err(())` for known objects whose values don't parse.
fn apply_object(obis: &str, v: &[&str], data: &mut MeterData, tz: Tz, report: &mut ParseReport) -> ObjectResult {
    let first = || v.first().copied().ok_or(());

    // Objects of M-bus devices: 0-n:...
    if let Some((dev, what)) = mbus_object(obis) {
        return apply_mbus_object(dev, what, v, data, tz);
    }

    // Energy per tariff: 1-0:1.8.T (delivered to client), 1-0:2.8.T (returned)
    for (prefix, returned) in [("1-0:1.8.", false), ("1-0:2.8.", true)] {
        if let Some(t) = obis.strip_prefix(prefix) {
            let tariff: usize = t.parse().map_err(|_| ())?;
            let (value, _) = fixed(first()?)?;
            if tariff > MAX_TARIFFS {
                warn!("Tariff {tariff} out of range (max {MAX_TARIFFS})");
                return Ok(true);
            }
            let target = if returned { &mut data.e_out } else { &mut data.e_in };
            target[tariff] = value;
            return Ok(true);
        }
    }

    // Per-phase objects: 1-0:<c>.<d>.0 with c = 20 * phase + base
    if let Some(r) = per_phase_object(obis) {
        let (kind, phase) = r;
        let value = first()?;
        match kind {
            Phase::Current => data.current[phase] = fixed(value)?.0,
            Phase::Voltage => data.voltage[phase] = fixed(value)?.0,
            Phase::PowerIn => data.p_in[phase] = fixed(value)?.0,
            Phase::PowerOut => data.p_out[phase] = fixed(value)?.0,
            Phase::Sags => data.voltage_sags[phase] = uint(value)?,
            Phase::Swells => data.voltage_swells[phase] = uint(value)?,
            Phase::ReactiveIn => data.reactive_in[phase] = Some(fixed(value)?.0),
            Phase::ReactiveOut => data.reactive_out[phase] = Some(fixed(value)?.0),
            Phase::FuseThreshold => data.fuse_threshold[phase] = Some(fixed(value)?.0),
        }
        return Ok(true);
    }

    match obis {
        "1-3:0.2.8" => {
            let version = hex_uint(first()?)?;
            data.p1_version_major = ((version >> 4) & 0xF) as u8;
            data.p1_version_minor = (version & 0xF) as u8;
        }
        "0-0:1.0.0" => {
            data.timestamp = timestamp(first()?, tz)?;
            report.has_timestamp = true;
        }
        "0-0:96.1.1" => data.equipment_id = hex_or_plain(first()?),
        // Luxembourg: logical device name instead of an equipment ID
        "0-0:42.0.0" => data.equipment_id = first()?.to_string(),
        // Belgium: version of the Fluvius P1 specification
        "0-0:96.1.4" => data.version_info = Some(first()?.to_string()),
        "7-0:0.0.0" => {
            // DSMR 2 gas meter ID
            data.devices[0].device_type = 3;
            data.devices[0].id = hex_string(first()?)?;
        }
        "7-0:23.1.0" => {
            // DSMR 2 gas meter reading: (timestamp)(value*unit)
            let ts = v.first().and_then(|t| timestamp(t, tz).ok());
            let (value, unit) = fixed(v.get(1).ok_or(())?)?;
            let dev = &mut data.devices[0];
            dev.counter = value;
            dev.counter_unit = unit.to_string();
            dev.counter_timestamp = ts.unwrap_or(data.timestamp);
        }
        o if is_iec_equipment_id(o) => data.equipment_id = first()?.to_string(),
        "0-0:96.14.0" => data.tariff = u8::try_from(uint(first()?)?).map_err(|_| ())?,
        "0-0:96.3.10" | "0-0:24.4.0" => data.switch_position = i8::try_from(uint(first()?)?).map_err(|_| ())?,
        "1-0:1.7.0" => data.p_in_total = fixed(first()?)?.0,
        "1-0:2.7.0" => data.p_out_total = fixed(first()?)?.0,
        "0-0:17.0.0" => data.p_threshold = fixed(first()?)?.0,
        "0-0:96.7.21" => data.power_failures = uint(first()?)?,
        "0-0:96.7.9" => data.power_failures_long = uint(first()?)?,
        "1-0:99.97.0" => apply_power_failure_log(v, data, tz)?,
        "0-0:96.13.1" => data.text_message_codes = hex_or_plain(first()?),
        "0-0:96.13.0" => data.text_message = hex_or_plain(first()?),
        // Reactive power (kvar) and energy (kvarh), sent by Swedish and Luxembourg meters
        "1-0:3.7.0" => data.reactive_in_total = Some(fixed(first()?)?.0),
        "1-0:4.7.0" => data.reactive_out_total = Some(fixed(first()?)?.0),
        "1-0:3.8.0" => data.reactive_energy_in = Some(fixed(first()?)?.0),
        "1-0:4.8.0" => data.reactive_energy_out = Some(fixed(first()?)?.0),
        // Belgium (capacity tariff): average demand in the current quarter hour…
        "1-0:1.4.0" => data.average_demand = Some(fixed(first()?)?.0),
        // …and the highest quarter-hour average this month: (time)(value*kW)
        "1-0:1.6.0" => {
            let time = timestamp(first()?, tz)?;
            let (value, _) = fixed(v.get(1).ok_or(())?)?;
            data.max_demand_month = Some((time, value));
        }
        // Belgium: monthly peaks of the last 13 months; Luxembourg: extra text
        // messages. Known, but not used.
        "0-0:98.1.0" | "0-0:96.13.2" | "0-0:96.13.3" | "0-0:96.13.4" | "0-0:96.13.5" => {}
        _ => return Ok(false),
    }
    Ok(true)
}

/// `N-0:0.0.0` with N a digit: equipment ID of a plain IEC 62056-21 meter.
fn is_iec_equipment_id(obis: &str) -> bool {
    obis.len() == 9 && obis.as_bytes()[0].is_ascii_digit() && &obis[1..] == "-0:0.0.0"
}

/// `1-0:99.97.0(count)(0-0:96.7.19)(end time)(duration*s)(end time)(duration*s)...`
fn apply_power_failure_log(v: &[&str], data: &mut MeterData, tz: Tz) -> Result<(), ()> {
    data.power_failure_event_count = uint(v.first().ok_or(())?)?;
    let mut rest = &v[1..];
    if rest.first() == Some(&"0-0:96.7.19") {
        rest = &rest[1..];
    }
    if !rest.len().is_multiple_of(2) {
        return Err(());
    }
    let mut events = Vec::new();
    for pair in rest.chunks(2) {
        let end_time = timestamp(pair[0], tz)?;
        let (duration, _) = fixed(pair[1])?;
        if events.len() < MAX_EVENTS {
            events.push(PowerFailureEvent { end_time, duration: duration as u32 });
        } else {
            warn!("More than {MAX_EVENTS} power failure events, ignoring the rest");
        }
    }
    data.power_failure_events = events;
    Ok(())
}

/// 2000-01-01 00:00 UTC: M-bus readings from before this are placeholders.
const YEAR_2000: i64 = 946_684_800;

/// `0-n:<what>` with n = 1..=4 → (device index, what)
fn mbus_object(obis: &str) -> Option<(usize, &str)> {
    let rest = obis.strip_prefix("0-")?;
    let (n, what) = rest.split_once(':')?;
    let n: usize = n.parse().ok()?;
    (1..=MAX_DEVS).contains(&n).then(|| (n - 1, what))
}

fn apply_mbus_object(dev: usize, what: &str, v: &[&str], data: &mut MeterData, tz: Tz) -> ObjectResult {
    let first = v.first().copied().ok_or(());
    let device = &mut data.devices[dev];
    match what {
        "24.1.0" => device.device_type = u8::try_from(uint(first?)?).map_err(|_| ())?,
        // Belgian meters use 96.1.1 for M-bus device IDs
        "96.1.0" | "96.1.1" => device.id = hex_or_plain(first?),
        "24.4.0" => device.valve = i8::try_from(uint(first?)?).map_err(|_| ())?,
        // (timestamp)(value*unit). Belgian gas meters report the volume
        // without temperature correction, on 24.2.3.
        "24.2.1" | "24.2.3" => {
            let Some(ts) = timestamp(first?, tz).ok().filter(|&t| t >= YEAR_2000) else {
                // Empty M-bus channels send placeholder times, such as
                // (632525252525W) on Fluvius or (700101010000W) on Iskra: no reading.
                debug!("M-bus device {} has no valid reading time, ignored", dev + 1);
                return Ok(true);
            };
            let (value, unit) = fixed(v.get(1).ok_or(())?)?;
            device.counter = value;
            device.counter_unit = unit.to_string();
            device.counter_timestamp = ts;
        }
        "24.3.0" => {
            // DSMR 3 "profile generic" dataset:
            // (start time)(status)(period minutes)(count)(0-n:24.2.1)(unit)(value)(value)...
            // We keep only the most recent value.
            if v.len() < 7 {
                return Err(());
            }
            let start = timestamp(v[0], tz)?;
            let period = i64::from(uint(v[2])?);
            let values = &v[6..];
            let last = values.last().ok_or(())?;
            device.counter = fixed(last)?.0;
            device.counter_unit = v[5].to_string();
            device.counter_timestamp = start + (values.len() as i64 - 1) * period * 60;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[derive(Debug, PartialEq, Eq)]
enum Phase {
    Current,
    Voltage,
    PowerIn,
    PowerOut,
    Sags,
    Swells,
    ReactiveIn,
    ReactiveOut,
    FuseThreshold,
}

/// Recognise the per-phase OBIS codes: phase L1/L2/L3 is encoded in the
/// C field as 20/40/60 plus an offset (e.g. 31.7.0, 51.7.0, 71.7.0 for current).
fn per_phase_object(obis: &str) -> Option<(Phase, usize)> {
    let rest = obis.strip_prefix("1-0:")?;
    let (c, de) = rest.split_once('.')?;
    let c: usize = c.parse().ok()?;
    if !(21..80).contains(&c) {
        return None;
    }
    let phase = c / 20 - 1;
    if phase >= MAX_PHASES {
        return None;
    }
    let kind = match (c % 20, de) {
        (1, "7.0") => Phase::PowerIn,
        (2, "7.0") => Phase::PowerOut,
        (3, "7.0") => Phase::ReactiveIn,
        (4, "7.0") => Phase::ReactiveOut,
        (11, "4.0") => Phase::FuseThreshold,
        (11, "7.0") => Phase::Current,
        (12, "7.0") => Phase::Voltage,
        (12, "32.0") => Phase::Sags,
        (12, "36.0") => Phase::Swells,
        _ => return None,
    };
    Some((kind, phase))
}

/// `123.456*kWh` → (123.456, "kWh"). Most meters separate the unit with `*`,
/// some with a space. The unit is optional.
fn fixed(value: &str) -> Result<(f64, &str), ()> {
    let (number, unit) = match value.find(['*', ' ']) {
        Some(i) => (&value[..i], &value[i + 1..]),
        None => (value, ""),
    };
    let number = number.trim();
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit() || b"+-.".contains(&b)) {
        return Err(());
    }
    number.parse().map(|n| (n, unit.trim())).map_err(|_| ())
}

fn uint(value: &str) -> Result<u32, ()> {
    let number = value.split(['*', ' ']).next().unwrap_or_default();
    number.parse().map_err(|_| ())
}

fn hex_uint(value: &str) -> Result<u32, ()> {
    let value = value.strip_prefix("0x").unwrap_or(value);
    u32::from_str_radix(value, 16).map_err(|_| ())
}

/// Hex-encoded text, e.g. equipment IDs and text messages. Empty is allowed.
fn hex_string(value: &str) -> Result<String, ()> {
    if !value.len().is_multiple_of(2) {
        return Err(());
    }
    let bytes = (0..value.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&value[i..i + 2], 16))
        .collect::<Result<Vec<u8>, _>>()
        .map_err(|_| ())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Text that should be hex-encoded, but some meters send plain text (e.g.
/// Iskra's `xxxx…`, or Fluvius IDs of digits only, which happen to be valid
/// hex). Use the decoded text only if it is printable.
fn hex_or_plain(value: &str) -> String {
    hex_string(value)
        .ok()
        .filter(|s| s.bytes().all(|b| b == b' ' || b.is_ascii_graphic()))
        .unwrap_or_else(|| value.to_string())
}

/// A meter timestamp `YYMMDDhhmmssX`, X being `S` (summer time), `W` (winter
/// time) or absent, in the meter's local time zone → Unix time.
fn timestamp(value: &str, tz: Tz) -> Result<i64, ()> {
    let b = value.as_bytes();
    if b.len() < 12 || !b[..12].iter().all(u8::is_ascii_digit) {
        return Err(());
    }
    let n = |i: usize| u32::from(b[i] - b'0') * 10 + u32::from(b[i + 1] - b'0');
    let summer = match b.get(12) {
        Some(b'S' | b's') => Some(true),
        Some(b'W' | b'w') => Some(false),
        None => None,
        Some(_) => return Err(()),
    };
    // Two-digit years: 70-99 are 1970-1999 (placeholder times like 700101010000W).
    let year = if n(0) >= 70 { 1900 + n(0) } else { 2000 + n(0) } as i32;
    let local = NaiveDate::from_ymd_opt(year, n(2), n(4)).and_then(|d| d.and_hms_opt(n(6), n(8), n(10))).ok_or(())?;

    let dt = match tz.from_local_datetime(&local) {
        chrono::LocalResult::Single(dt) => dt,
        // Clock going back: the same local time happens twice. The first one
        // is still summer time.
        chrono::LocalResult::Ambiguous(early, late) => {
            if summer == Some(false) {
                late
            } else {
                early
            }
        }
        // Clock going forward: this local time does not exist. Read it as
        // the moment one hour later.
        chrono::LocalResult::None => {
            tz.from_local_datetime(&(local + chrono::Duration::hours(1))).earliest().ok_or(())?
        }
    };
    Ok(dt.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TZ: Tz = chrono_tz::Europe::Amsterdam;

    #[test]
    fn fixed_point_values() {
        assert_eq!(fixed("01.193*kW"), Ok((1.193, "kW")));
        assert_eq!(fixed("016 A"), Ok((16.0, "A")));
        assert_eq!(fixed("00000.000"), Ok((0.0, "")));
        assert!(fixed("abc*kW").is_err());
    }

    #[test]
    fn timestamps_respect_dst_flag() {
        // 2010-12-09 11:30:20 CET = 10:30:20 UTC
        assert_eq!(timestamp("101209113020W", TZ), Ok(1291890620));
        // 2021-10-31 02:30 happens twice in Amsterdam
        let summer = timestamp("211031023000S", TZ).unwrap();
        let winter = timestamp("211031023000W", TZ).unwrap();
        assert_eq!(winter - summer, 3600);
        assert!(timestamp("1012091130", TZ).is_err());
    }

    #[test]
    fn hex_strings() {
        assert_eq!(hex_string("4B384547").as_deref(), Ok("K8EG"));
        assert_eq!(hex_string("").as_deref(), Ok(""));
        assert!(hex_string("4B3").is_err());
    }

    #[test]
    fn objects_split() {
        let (obis, values) = split_object("1-0:1.8.1*01(123.4*kWh)").unwrap();
        assert_eq!(obis, "1-0:1.8.1");
        assert_eq!(values, vec!["123.4*kWh"]);
        assert!(split_object("1-0:1.8.1(123").is_none());
        assert!(split_object("(123)").is_none(), "no OBIS reference");
        assert!(split_object("no values").is_none());
        let (_, values) = split_object("1-0:99.97.0(1)(0-0:96.7.19)").unwrap();
        assert_eq!(values, vec!["1", "0-0:96.7.19"]);
    }

    fn parse(text: &str) -> (MeterData, ParseReport) {
        let mut data = MeterData::default();
        let report = parse_telegram(text.as_bytes(), &mut data, TZ);
        (data, report)
    }

    #[test]
    fn integers() {
        assert_eq!(uint("00004"), Ok(4));
        assert_eq!(uint("0000000240*s"), Ok(240));
        assert!(uint("-1").is_err());
        assert!(uint("").is_err());
        assert_eq!(hex_uint("50"), Ok(0x50));
        assert_eq!(hex_uint("0x42"), Ok(0x42));
        assert!(hex_uint("zz").is_err());
    }

    #[test]
    fn fixed_point_edge_cases() {
        assert_eq!(fixed("-01.5*kW"), Ok((-1.5, "kW")));
        assert_eq!(fixed("+2*A"), Ok((2.0, "A")));
        assert!(fixed("*kW").is_err(), "no number");
        assert!(fixed("1.2.3*kW").is_err());
    }

    #[test]
    fn hex_or_plain_text() {
        assert_eq!(hex_or_plain("4B384547"), "K8EG");
        assert_eq!(hex_or_plain("xxxx"), "xxxx", "not hex");
        assert_eq!(hex_or_plain("123"), "123", "odd length");
        assert_eq!(hex_or_plain("1234"), "1234", "decodes to control characters");
        assert_eq!(hex_or_plain(""), "");
    }

    #[test]
    fn timestamp_edge_cases() {
        // Lower-case DST flag, as some Landis+Gyr meters send
        assert_eq!(timestamp("150701190000s", TZ), timestamp("150701190000S", TZ));
        // Without a flag
        assert_eq!(timestamp("101209113020", TZ), Ok(1291890620));
        // 70-99 are 1970-1999: 1970-01-01 01:00 CET is Unix time 0
        assert_eq!(timestamp("700101010000W", TZ), Ok(0));
        // 2021-03-28 02:30 does not exist in Amsterdam: read as 03:30 CEST
        assert_eq!(timestamp("210328023000W", TZ), timestamp("210328033000S", TZ));
        assert!(timestamp("101209113020X", TZ).is_err(), "unknown flag");
        assert!(timestamp("101309113020W", TZ).is_err(), "month 13");
        assert!(timestamp("632525252525W", TZ).is_err(), "Fluvius placeholder");
    }

    #[test]
    fn per_phase_codes() {
        assert_eq!(per_phase_object("1-0:21.7.0"), Some((Phase::PowerIn, 0)));
        assert_eq!(per_phase_object("1-0:42.7.0"), Some((Phase::PowerOut, 1)));
        assert_eq!(per_phase_object("1-0:63.7.0"), Some((Phase::ReactiveIn, 2)));
        assert_eq!(per_phase_object("1-0:24.7.0"), Some((Phase::ReactiveOut, 0)));
        assert_eq!(per_phase_object("1-0:51.7.0"), Some((Phase::Current, 1)));
        assert_eq!(per_phase_object("1-0:72.7.0"), Some((Phase::Voltage, 2)));
        assert_eq!(per_phase_object("1-0:32.32.0"), Some((Phase::Sags, 0)));
        assert_eq!(per_phase_object("1-0:52.36.0"), Some((Phase::Swells, 1)));
        assert_eq!(per_phase_object("1-0:71.4.0"), Some((Phase::FuseThreshold, 2)));
        assert_eq!(per_phase_object("1-0:1.7.0"), None);
        assert_eq!(per_phase_object("1-0:99.97.0"), None);
        assert_eq!(per_phase_object("1-0:81.7.0"), None, "no fourth phase");
        assert_eq!(per_phase_object("0-0:21.7.0"), None);
    }

    #[test]
    fn mbus_codes() {
        assert_eq!(mbus_object("0-1:24.2.1"), Some((0, "24.2.1")));
        assert_eq!(mbus_object("0-4:96.1.0"), Some((3, "96.1.0")));
        assert_eq!(mbus_object("0-0:96.1.1"), None, "channel 0 is the meter itself");
        assert_eq!(mbus_object("0-5:24.2.1"), None);
        assert_eq!(mbus_object("1-1:24.2.1"), None);
    }

    #[test]
    fn iec_equipment_id() {
        assert!(is_iec_equipment_id("1-0:0.0.0"));
        assert!(!is_iec_equipment_id("1-0:0.0.00"));
        assert!(!is_iec_equipment_id("x-0:0.0.0"));
        let (d, _) = parse("/X\r\n1-0:0.0.0(METER 42)\r\n!\r\n");
        assert_eq!(d.equipment_id, "METER 42");
    }

    #[test]
    fn report_counts_unknown_and_broken_lines() {
        let (_, r) = parse("/X\r\n\r\n1-0:1.7.0(00.1*kW)\r\n9-9:9.9.9(1)\r\n1-0:2.7.0(x*kW)\r\ngarbage\r\n!1A2B\r\n");
        assert!(r.complete);
        assert_eq!(r.unknown, 1);
        assert_eq!(r.errors, 2);
        assert_eq!(r.crc, Some(0x1A2B));
        assert!(!r.has_timestamp);
    }

    #[test]
    fn lines_after_end_are_ignored() {
        let (d, r) = parse("/X\r\n!\r\n1-0:1.7.0(01.0*kW)\r\n");
        assert!(r.complete);
        assert_eq!(d.p_in_total, 0.0);
    }

    #[test]
    fn tariffs_and_totals() {
        let (d, r) = parse("/X\r\n1-0:1.8.0(10.0*kWh)\r\n1-0:2.8.2(2.5*kWh)\r\n1-0:1.8.3(9.0*kWh)\r\n!\r\n");
        assert_eq!(r.errors, 0, "an unsupported tariff is ignored, not an error");
        assert_eq!(d.e_in, [10.0, 0.0, 0.0]);
        assert_eq!(d.e_out, [0.0, 0.0, 2.5]);
        let (d, _) = parse("/X\r\n1-0:1.8.1*01(1.5*kWh)\r\n!\r\n");
        assert_eq!(d.e_in[1], 1.5, "billing period suffix");
    }

    #[test]
    fn power_failure_log() {
        let (d, r) = parse("/X\r\n1-0:99.97.0(1)(101208152415W)(0000000240*s)\r\n!\r\n");
        assert_eq!(r.errors, 0, "without the 0-0:96.7.19 marker");
        assert_eq!(d.power_failure_events, vec![PowerFailureEvent { end_time: 1291818255, duration: 240 }]);

        let (d, _) = parse("/X\r\n1-0:99.97.0(0)(0-0:96.7.19)\r\n!\r\n");
        assert_eq!(d.power_failure_event_count, 0);
        assert!(d.power_failure_events.is_empty());

        let (_, r) = parse("/X\r\n1-0:99.97.0(1)(101208152415W)\r\n!\r\n");
        assert_eq!(r.errors, 1, "event without duration");

        let events = "(101208152415W)(1*s)".repeat(MAX_EVENTS + 2);
        let (d, _) = parse(&format!("/X\r\n1-0:99.97.0({})(0-0:96.7.19){events}\r\n!\r\n", MAX_EVENTS + 2));
        assert_eq!(d.power_failure_events.len(), MAX_EVENTS);
    }

    #[test]
    fn mbus_devices() {
        let (d, r) = parse(concat!(
            "/X\r\n",
            "0-2:24.1.0(007)\r\n",
            "0-2:96.1.1(4B38)\r\n",
            "0-2:24.2.3(230119124616W)(00734.607*m3)\r\n",
            "0-2:24.4.0(1)\r\n",
            "0-2:99.9.9(1)\r\n",
            "!\r\n"
        ));
        assert_eq!(r.unknown, 1);
        let dev = &d.devices[1];
        assert_eq!((dev.device_type, dev.id.as_str(), dev.valve), (7, "K8", 1));
        assert_eq!((dev.counter, dev.counter_unit.as_str()), (734.607, "m3"));
        assert_eq!(dev.counter_timestamp, 1674128776);
    }

    #[test]
    fn placeholder_reading_keeps_last_value() {
        let mut d = MeterData::default();
        parse_telegram(b"/X\r\n0-1:24.2.1(230119124616W)(1.5*m3)\r\n!\r\n", &mut d, TZ);
        let r = parse_telegram(b"/X\r\n0-1:24.2.1(632525252525W)(0*m3)\r\n!\r\n", &mut d, TZ);
        assert_eq!(r.errors, 0);
        assert_eq!(d.devices[0].counter, 1.5);
        parse_telegram(b"/X\r\n0-1:24.2.1(700101010000W)(0*m3)\r\n!\r\n", &mut d, TZ);
        assert_eq!(d.devices[0].counter, 1.5, "1970 placeholder");
    }

    #[test]
    fn profile_generic_takes_last_value() {
        let (d, r) = parse("/X\r\n0-1:24.3.0(090212160000)(00)(60)(3)(0-1:24.2.1)(m3)(1.0)(2.0)(3.5)\r\n!\r\n");
        assert_eq!(r.errors, 0);
        assert_eq!(d.devices[0].counter, 3.5);
        // Start 2009-02-12 16:00 CET, three hourly values: the last is at 18:00
        assert_eq!(d.devices[0].counter_timestamp, 1234450800 + 2 * 3600);
        let (_, r) = parse("/X\r\n0-1:24.3.0(090212160000)(00)(60)(1)(0-1:24.2.1)(m3)\r\n!\r\n");
        assert_eq!(r.errors, 1, "no value");
    }

    #[test]
    fn dsmr2_gas() {
        let (d, r) = parse("/X\r\n7-0:0.0.0(4B38)\r\n7-0:23.1.0(101209110000)(12785.123*m3)\r\n!\r\n");
        assert_eq!(r.errors, 0);
        assert_eq!((d.devices[0].device_type, d.devices[0].id.as_str()), (3, "K8"));
        assert_eq!(d.devices[0].counter, 12785.123);
        assert_eq!(d.devices[0].counter_timestamp, 1291888800);
    }

    #[test]
    fn meter_settings_and_messages() {
        let (d, r) = parse(concat!(
            "/X\r\n",
            "1-3:0.2.8(42)\r\n",
            "0-0:96.14.0(0002)\r\n",
            "0-0:24.4.0(1)\r\n",
            "0-0:17.0.0(016.1*kW)\r\n",
            "0-0:96.13.1()\r\n",
            "0-0:96.13.0(48656C6C6F)\r\n",
            "1-0:1.6.0(230201020000W)(01.566*kW)\r\n",
            "0-0:98.1.0(1)(1-0:1.6.0)(1-0:1.6.0)(230201000000W)(230114124500W)(03.332*kW)\r\n",
            "!\r\n"
        ));
        assert_eq!((r.errors, r.unknown), (0, 0));
        assert_eq!((d.p1_version_major, d.p1_version_minor), (4, 2));
        assert_eq!((d.tariff, d.switch_position, d.p_threshold), (2, 1, 16.1));
        assert_eq!((d.text_message_codes.as_str(), d.text_message.as_str()), ("", "Hello"));
        assert_eq!(d.max_demand_month, Some((1675213200, 1.566)));
    }

    #[test]
    fn values_on_continuation_lines_are_joined() {
        let lines = logical_lines("/X\r\n\r\na(1)\r\n(2)\r\n(3)\nb(4)\r\n");
        assert_eq!(lines, vec!["/X", "a(1)(2)(3)", "b(4)"]);
        // A continuation right after the header is not joined to it
        assert_eq!(logical_lines("/X\r\n(1)\r\n"), vec!["/X", "(1)"]);
    }
}
