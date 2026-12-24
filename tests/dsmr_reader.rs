//! Telegrams of real meters, taken from the test suite of dsmr-reader
//! (https://github.com/dsmrreader/dsmr-reader), with the values dsmr-reader
//! expects from them.

use std::collections::HashMap;

use chrono::NaiveDateTime;
use chrono_tz::Tz;
use dsmr2mqtt::crc::telegram_crc;
use dsmr2mqtt::data::MeterData;
use dsmr2mqtt::parser::parse_telegram;
use dsmr2mqtt::publisher::{Format, Publisher};
use dsmr2mqtt::reader::{ReadOutcome, TelegramReader};

const TZ: Tz = chrono_tz::Europe::Amsterdam;

struct Expected {
    file: &'static str,
    /// Telegram time in UTC; `None` for meters that send no time.
    timestamp: Option<&'static str>,
    delivered_1: &'static str,
    returned_1: &'static str,
    /// Gas reading picked from the M-bus devices; `None` when there is none.
    gas: Option<&'static str>,
    /// Time of the gasreading in UTC, where dsmr-reader checks it.
    gas_timestamp: Option<&'static str>,
}

const fn case(
    file: &'static str,
    timestamp: Option<&'static str>,
    delivered_1: &'static str,
    returned_1: &'static str,
    gas: Option<&'static str>,
) -> Expected {
    Expected { file, timestamp, delivered_1, returned_1, gas, gas_timestamp: None }
}

const CASES: &[Expected] = &[
    case("example_dsmr50", Some("2010-12-09 10:30:20"), "123456.789", "123456.789", Some("12785.123")),
    case("fluvius", Some("2020-08-07 06:27:11"), "1924.771", "1968.710", Some("1414.287")),
    Expected {
        gas_timestamp: Some("2026-10-26 18:05:01"),
        ..case("fluvius_gas_and_water_meters", None, "", "", Some("11247.060"))
    },
    case("fluvius_gas_channel_fallback", None, "", "", Some("734.607")),
    case("fluvius_multiple_gas_devices", Some("2023-01-19 11:46:38"), "4423.770", "1194.693", Some("734.607")),
    case("fluvius_polyphase", Some("2019-08-21 19:00:25"), "260.129", "0.010", Some("29.553")),
    case("fluvius_with_peak_data", Some("2023-02-01 14:50:56"), "143.608", "2.963", None),
    case("fluvius_without_gas", Some("2020-03-05 21:29:45"), "172.987", "23.457", None),
    case("iskra", None, "1234.784", "0.000", Some("7890.693")),
    case("iskra_dsmr5_bus2", Some("2019-11-08 13:55:19"), "1043.936", "0.000", Some("241.773")),
    case("kaifa_dsmr42", Some("2016-03-03 15:43:47"), "1073.079", "0.000", None),
    Expected {
        gas_timestamp: Some("2026-11-02 19:35:00"),
        ..case("kaifa_dsmr50", Some("2026-11-02 19:39:38"), "1.140", "0.000", Some("0.044"))
    },
    case("landisgyr350_dsmr40", Some("2015-07-01 17:29:59"), "510.747", "0.123", Some("845.206")),
    case("landisgyr350_dsmr42", Some("2016-02-10 19:30:34"), "756.849", "0.000", Some("1197.484")),
    case("landisgyr350_other_dsmr42", Some("2016-03-17 21:10:58"), "1255.252", "0.000", Some("1438.997")),
    case("luxembourg_smarty", None, "5675.956", "0.002", None),
    case("sweden_kamstrup", Some("2021-11-15 09:09:40"), "3.997", "0.000", None),
];

fn load(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/data/dsmr-reader/{name}.txt", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    match TelegramReader::new(&bytes[..]).read_telegram().unwrap() {
        ReadOutcome::Telegram(t) => t,
        other => panic!("no telegram in {name}: {other:?}"),
    }
}

fn utc(s: &str) -> i64 {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap().and_utc().timestamp()
}

#[test]
fn every_telegram_parses_completely() {
    for c in CASES {
        let telegram = load(c.file);
        let mut data = MeterData::default();
        let report = parse_telegram(&telegram, &mut data, TZ);
        assert!(report.complete, "{}: incomplete", c.file);
        assert_eq!(report.errors, 0, "{}: parse errors", c.file);
        assert_eq!(report.unknown, 0, "{}: unknown objects", c.file);
        assert_eq!(report.crc, telegram_crc(&telegram), "{}: CRC", c.file);
    }
}

#[test]
fn values_match_dsmr_reader() {
    for c in CASES {
        let mut data = MeterData::default();
        let report = parse_telegram(&load(c.file), &mut data, TZ);
        let messages = Publisher::new("dsmr", TZ, Format::DsmrReader).messages(&data);
        let m: HashMap<&str, &str> = messages.iter().map(|m| (m.topic.as_str(), m.payload.as_str())).collect();
        let f = c.file;

        if let Some(ts) = c.timestamp {
            assert!(report.has_timestamp, "{f}");
            assert_eq!(data.timestamp, utc(ts), "{f}: timestamp");
        }
        if !c.delivered_1.is_empty() {
            assert_eq!(m["dsmr/reading/electricity_delivered_1"], c.delivered_1, "{f}: delivered 1");
            assert_eq!(m["dsmr/reading/electricity_returned_1"], c.returned_1, "{f}: returned 1");
        }
        assert_eq!(m.get("dsmr/reading/extra_device_delivered").copied(), c.gas, "{f}: gas");
        // where Home Assistant's DSMR Reader reads it
        assert_eq!(m.get("dsmr/consumption/gas/delivered").copied(), c.gas, "{f}: gas for Home Assistant");
        if let Some(ts) = c.gas_timestamp {
            let iso = format!("{}Z", ts.replace(' ', "T"));
            assert_eq!(m["dsmr/reading/extra_device_timestamp"], iso, "{f}: gas time");
        }
    }
}

#[test]
fn belgian_extras() {
    let mut data = MeterData::default();
    parse_telegram(&load("fluvius_with_peak_data"), &mut data, TZ);
    assert_eq!(data.version_info.as_deref(), Some("50217"));
    // Digits only: valid hex, but it decodes to binary, so it is kept as is
    assert_eq!(data.equipment_id, "12345678901234567890123456789012");
    assert_eq!(data.average_demand, Some(0.078));
    assert_eq!(data.max_demand_month, Some((utc("2023-02-01 01:00:00"), 1.566)));
    assert_eq!(data.fuse_threshold, [Some(999.0), None, None]);

    let messages = Publisher::new("dsmr", TZ, Format::DsmrReader).messages(&data);
    let m: HashMap<&str, &str> = messages.iter().map(|m| (m.topic.as_str(), m.payload.as_str())).collect();
    assert_eq!(m["dsmr/reading/electricity_average_demand"], "0.078");
    assert_eq!(m["dsmr/reading/electricity_maximum_demand_month"], "1.566");
    assert_eq!(m["dsmr/reading/electricity_maximum_demand_month_timestamp"], "2023-02-01T01:00:00Z");

    let messages = Publisher::new("dsmr", TZ, Format::Legacy).messages(&data);
    let m: HashMap<&str, &str> = messages.iter().map(|m| (m.topic.as_str(), m.payload.as_str())).collect();
    assert_eq!(m["dsmr/reading/electricity_average_demand"], "78");
    assert_eq!(m["dsmr/reading/electricity_maximum_demand_month"], "1566");
    assert_eq!(m["dsmr/meter-stats/fuse_threshold_l1"], "999.000");
    assert!(!m.contains_key("dsmr/meter-stats/fuse_threshold_l2"));
    assert!(!m.contains_key("dsmr/reading/reactive_currently_delivered"));
    assert!(!m.contains_key("dsmr/meter-stats/dsmr_version"), "the meter sends no P1 version");
}

#[test]
fn reactive_values() {
    let mut data = MeterData::default();
    parse_telegram(&load("luxembourg_smarty"), &mut data, TZ);
    assert_eq!(data.equipment_id, "12345678901234567890123456789012");
    assert_eq!(data.reactive_energy_in, Some(120.721));
    assert_eq!(data.reactive_energy_out, Some(697.336));
    assert_eq!(data.reactive_in_total, Some(0.0));

    let mut data = MeterData::default();
    parse_telegram(&load("sweden_kamstrup"), &mut data, TZ);
    assert_eq!(data.reactive_in, [Some(0.0); 3]);
    assert_eq!(data.reactive_out, [Some(0.0); 3]);
}

#[test]
fn plain_text_ids() {
    let mut data = MeterData::default();
    parse_telegram(&load("iskra"), &mut data, TZ);
    assert_eq!(data.equipment_id, "x".repeat(30));
    assert_eq!(data.devices[0].id, "x".repeat(30));
}

#[test]
fn water_meter_is_not_gas() {
    let mut data = MeterData::default();
    parse_telegram(&load("fluvius_gas_and_water_meters"), &mut data, TZ);
    let water = data.devices.iter().find(|d| d.device_type == 7).expect("water meter");
    assert_ne!(water.counter_timestamp, 0);
}
