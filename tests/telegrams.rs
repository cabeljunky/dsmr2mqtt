use std::collections::HashMap;

use chrono_tz::Tz;
use dsmr2mqtt::crc::telegram_crc;
use dsmr2mqtt::data::MeterData;
use dsmr2mqtt::parser::parse_telegram;
use dsmr2mqtt::publisher::{Format, Publisher};
use dsmr2mqtt::reader::{ReadOutcome, TelegramReader};

const TZ: Tz = chrono_tz::Europe::Amsterdam;

fn load(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(path).unwrap();
    let mut reader = TelegramReader::new(&bytes[..]);
    match reader.read_telegram().unwrap() {
        ReadOutcome::Telegram(t) => t,
        other => panic!("no telegram in {name}: {other:?}"),
    }
}

fn parse(name: &str) -> (MeterData, dsmr2mqtt::parser::ParseReport) {
    let telegram = load(name);
    let mut data = MeterData::default();
    let report = parse_telegram(&telegram, &mut data, TZ);
    (data, report)
}

#[test]
fn dsmr5() {
    let telegram = load("p1-example-5.0.txt");
    let (d, report) = parse("p1-example-5.0.txt");
    assert!(report.complete);
    assert_eq!(report.errors, 0);
    assert_eq!(report.crc, Some(0xE47C));
    assert_eq!(telegram_crc(&telegram), report.crc, "CRC of the example telegram");

    assert_eq!(d.header, "ISk5\\2MT382-1000");
    assert_eq!((d.p1_version_major, d.p1_version_minor), (5, 0));
    assert_eq!(d.timestamp, 1291890620); // 2010-12-09 11:30:20 CET
    assert_eq!(d.equipment_id, "K8EG004046395507");
    assert_eq!(d.e_in, [0.0, 123456.789, 123456.789]);
    assert_eq!(d.e_out, [0.0, 123456.789, 123456.789]);
    assert_eq!(d.tariff, 2);
    assert_eq!(d.p_in_total, 1.193);
    assert_eq!(d.p_out_total, 0.0);
    assert_eq!(d.power_failures, 4);
    assert_eq!(d.power_failures_long, 2);
    assert_eq!(d.power_failure_event_count, 2);
    assert_eq!(d.power_failure_events.len(), 2);
    assert_eq!(d.power_failure_events[0].duration, 240);
    assert_eq!(d.power_failure_events[1].duration, 301);
    assert_eq!(d.voltage_sags, [2, 1, 0]);
    assert_eq!(d.voltage_swells, [0, 3, 0]);
    assert_eq!(d.text_message, "0123456789:;<=>?".repeat(5));
    assert_eq!(d.voltage, [220.1, 220.2, 220.3]);
    assert_eq!(d.current, [1.0, 2.0, 3.0]);
    assert_eq!(d.p_in, [1.111, 2.222, 3.333]);
    assert_eq!(d.p_out, [4.444, 5.555, 6.666]);

    let gas = &d.devices[0];
    assert_eq!(gas.device_type, 3);
    assert_eq!(gas.id, "2222ABCD123456789");
    assert_eq!(gas.counter, 12785.123);
    assert_eq!(gas.counter_unit, "m3");
    assert_eq!(gas.counter_timestamp, 1291890300); // 11:25:00 CET
}

#[test]
fn dsmr4() {
    let (d, report) = parse("p1-example-4.0.txt");
    assert!(report.complete);
    assert_eq!(report.errors, 0);
    assert_eq!((d.p1_version_major, d.p1_version_minor), (4, 0));
    assert_eq!(d.switch_position, 1);
    assert_eq!(d.p_threshold, 16.1);
    assert_eq!(d.text_message_codes, "01 61 81");
    assert_eq!(d.devices[0].valve, 1);
}

#[test]
fn dsmr3() {
    let telegram = load("p1-example-3.0.txt");
    let (d, report) = parse("p1-example-3.0.txt");
    assert!(report.complete);
    assert_eq!(report.errors, 0);
    assert_eq!(report.crc, None);
    assert_eq!(telegram_crc(&telegram), None);
    assert!(!report.has_timestamp);
    assert_eq!(d.e_in[1], 12345.678);
    assert_eq!(d.p_in_total, 1.19);
    assert_eq!(d.text_message_codes, "012345678");
    // Profile generic dataset: 2009-02-12 16:00:00 CET, one value
    assert_eq!(d.devices[0].counter_timestamp, 1234450800);
    assert_eq!(d.devices[0].counter, 0.0);
    assert_eq!(d.devices[0].counter_unit, "m3");
}

/// DSMR 2.2 (a Kamstrup meter of 2012): no CRC, no timestamp, the gas reading on the line after its header, and
/// a power threshold in ampere. Written for this repository after the layout of DSMR 2.2 (docs/testing.md).
#[test]
fn dsmr2_2() {
    let telegram = load("p1-example-2.2.txt");
    let (d, report) = parse("p1-example-2.2.txt");
    assert!(report.complete);
    assert_eq!(report.errors, 0);
    assert_eq!(report.crc, None);
    assert_eq!(telegram_crc(&telegram), None);
    assert!(!report.has_timestamp);
    assert_eq!(d.p1_version_major, 0, "DSMR 2.2 sends no version");
    assert_eq!(d.e_in[1], 4286.102);
    assert_eq!(d.e_in[2], 3951.754);
    assert_eq!(d.tariff, 2);
    assert_eq!(d.p_in_total, 0.42);
    assert_eq!(d.switch_position, 1);
    // 2012-10-30 20:00:00 CET
    assert_eq!(d.devices[0].counter_timestamp, 1351623600);
    assert_eq!(d.devices[0].counter, 2311.684);
    assert_eq!(d.devices[0].counter_unit, "m3");
}

#[test]
fn dsmr3_value_on_next_line() {
    let telegram = b"/X\r\n\r\n0-1:24.3.0(090212160000)(00)(60)(1)(0-1:24.2.1)(m3)\r\n(00123.456)\r\n!\r\n";
    let mut d = MeterData::default();
    let report = parse_telegram(telegram, &mut d, TZ);
    assert_eq!(report.errors, 0);
    assert_eq!(d.devices[0].counter, 123.456);
}

#[test]
fn bad_line_keeps_previous_value() {
    let mut d = MeterData::default();
    parse_telegram(b"/X\r\n\r\n1-0:1.7.0(01.000*kW)\r\n!\r\n", &mut d, TZ);
    let report = parse_telegram(b"/X\r\n\r\n1-0:1.7.0(garbage)\r\n!\r\n", &mut d, TZ);
    assert_eq!(report.errors, 1);
    assert_eq!(d.p_in_total, 1.0);
}

fn as_map(messages: &[dsmr2mqtt::publisher::Message]) -> HashMap<&str, &str> {
    messages.iter().map(|m| (m.topic.as_str(), m.payload.as_str())).collect()
}

#[test]
fn dsmr_reader_format() {
    let (d, _) = parse("p1-example-5.0.txt");
    let messages = Publisher::new("dsmr", TZ, Format::DsmrReader).messages(&d);
    let m = as_map(&messages);

    assert_eq!(m["dsmr/reading/electricity_currently_delivered"], "1.193");
    assert_eq!(m["dsmr/reading/electricity_currently_returned"], "0.000");
    assert_eq!(m["dsmr/reading/phase_currently_delivered_l2"], "2.222");
    assert_eq!(m["dsmr/reading/electricity_delivered_1"], "123456.789");
    assert_eq!(m["dsmr/reading/phase_voltage_l1"], "220.1");
    assert_eq!(m["dsmr/reading/phase_power_current_l3"], "3");
    assert_eq!(m["dsmr/reading/timestamp"], "2010-12-09T10:30:20Z");
    assert_eq!(m["dsmr/reading/extra_device_timestamp"], "2010-12-09T10:25:00Z");
    assert_eq!(m["dsmr/reading/extra_device_delivered"], "12785.123");
    assert_eq!(m["dsmr/meter-stats/dsmr_version"], "50");
    assert!(messages.iter().all(|m| m.retain), "dsmr-reader retains every message");
}

#[test]
fn dsmr_reader_format_truncates_current() {
    let d = MeterData { current: [1.6, 0.4, 12.99], ..Default::default() };
    let messages = Publisher::new("dsmr", TZ, Format::DsmrReader).messages(&d);
    let m = as_map(&messages);
    assert_eq!(m["dsmr/reading/phase_power_current_l1"], "1");
    assert_eq!(m["dsmr/reading/phase_power_current_l2"], "0");
    assert_eq!(m["dsmr/reading/phase_power_current_l3"], "12");
}

#[test]
fn legacy_format() {
    let (d, _) = parse("p1-example-5.0.txt");
    let mut p = Publisher::new("dsmr", TZ, Format::Legacy);
    let first = p.messages(&d);
    let m = as_map(&first);

    assert_eq!(m["dsmr/reading/electricity_currently_delivered"], "1193");
    assert_eq!(m["dsmr/reading/electricity_delivered_1"], "123456.789");
    assert_eq!(m["dsmr/reading/phase_currently_delivered_l2"], "2222");
    assert_eq!(m["dsmr/reading/phase_currently_returned_l3"], "6666");
    assert_eq!(m["dsmr/reading/phase_voltage_l1"], "220.100");
    assert_eq!(m["dsmr/reading/timestamp"], "1291890620");
    assert_eq!(m["dsmr/reading/id"], "K8EG004046395507");
    assert_eq!(m["dsmr/meter-stats/dsmr_version"], "5.0");
    assert_eq!(m["dsmr/meter-stats/electricity_tariff"], "2");
    assert_eq!(m["dsmr/meter-stats/voltage_swell_count_l2"], "3");
    assert_eq!(m["dsmr/reading/electricity_delivered_today"], "0.000");
    assert_eq!(m["dsmr/reading/extra_device_delivered"], "12785.123");
    assert_eq!(m["dsmr/reading/extra_device_timestamp"], "1291890300");
    // No rate without an earlier gas reading
    assert!(!m.contains_key("dsmr/reading/extra_device_delivered_rate"));
    let gas = |t: &str| t.contains("extra_device") || t.contains("/gas/");
    assert!(first.iter().all(|m| m.retain == gas(&m.topic)), "only gas is retained");

    // Same telegram again: only the daily totals
    let again = p.messages(&d);
    let topics: Vec<&str> = again.iter().map(|m| m.topic.as_str()).collect();
    assert_eq!(topics, ["dsmr/reading/electricity_delivered_today", "dsmr/reading/electricity_returned_today"]);

    // Some time later: power changed, a new gas reading
    let mut later = d.clone();
    later.timestamp += 300;
    later.e_in[1] += 0.5;
    later.p_in_total = 2.0;
    later.devices[0].counter += 0.25;
    later.devices[0].counter_timestamp += 300;
    let next = p.messages(&later);
    let m = as_map(&next);
    assert_eq!(m["dsmr/reading/electricity_delivered_today"], "0.500");
    assert_eq!(m["dsmr/reading/electricity_currently_delivered"], "2000");
    assert_eq!(m["dsmr/reading/electricity_delivered_1"], "123457.289");
    assert!(!m.contains_key("dsmr/reading/electricity_delivered_2"));
    assert_eq!(m["dsmr/reading/extra_device_delivered_rate"], "3.000"); // 0.25 m³ in 5 min
    assert!(!m.contains_key("dsmr/reading/phase_voltage_l1"));

    // After a reset everything is sent again
    p.reset();
    let all = p.messages(&later);
    assert!(as_map(&all).contains_key("dsmr/reading/phase_voltage_l1"));
}

#[test]
fn custom_topic_prefix() {
    let (d, _) = parse("p1-example-5.0.txt");
    let mut p = Publisher::new("home/meter/", TZ, Format::default());
    assert!(p.messages(&d).iter().all(|m| m.topic.starts_with("home/meter/")));
}
