//! Decide whether a telegram read from the meter is accepted.

use std::fmt;

use chrono_tz::Tz;

use crate::crc::telegram_crc;
use crate::data::MeterData;
use crate::parser::{ParseReport, parse_telegram};

/// Why a telegram was skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejected {
    /// No end-of-telegram line (`!`).
    Incomplete,
    /// The CRC after the `!` does not match the telegram's content.
    CrcMismatch {
        /// What the telegram says (`None` if it is not valid hex).
        stated: Option<u16>,
        /// What the content gives.
        computed: u16,
    },
}

impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rejected::Incomplete => write!(f, "incomplete telegram"),
            Rejected::CrcMismatch { stated: Some(s), computed } => {
                write!(f, "CRC mismatch (telegram says {s:04X}, data gives {computed:04X})")
            }
            Rejected::CrcMismatch { stated: None, computed } => {
                write!(f, "CRC mismatch (telegram has no valid CRC, data gives {computed:04X})")
            }
        }
    }
}

/// Parse `telegram` on top of the last known data. A rejected telegram
/// leaves nothing changed. `now` (Unix time) is used as the telegram time
/// for meters that send none (DSMR 2).
pub fn accept(telegram: &[u8], last: &MeterData, tz: Tz, now: i64) -> Result<(MeterData, ParseReport), Rejected> {
    let mut data = last.clone();
    let report = parse_telegram(telegram, &mut data, tz);
    if !report.complete {
        return Err(Rejected::Incomplete);
    }
    if let Some(computed) = telegram_crc(telegram)
        && report.crc != Some(computed)
    {
        return Err(Rejected::CrcMismatch { stated: report.crc, computed });
    }
    if !report.has_timestamp {
        data.timestamp = now;
    }
    Ok((data, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crc::crc16;

    const TZ: Tz = chrono_tz::Europe::Amsterdam;

    /// A telegram with a correct CRC.
    fn signed(body: &str) -> Vec<u8> {
        let mut t = format!("{body}!").into_bytes();
        let crc = crc16(&t);
        t.extend_from_slice(format!("{crc:04X}\r\n").as_bytes());
        t
    }

    #[test]
    fn accepts_valid_telegram() {
        let t = signed("/X\r\n\r\n0-0:1.0.0(230201155056W)\r\n1-0:1.7.0(00.182*kW)\r\n");
        let (data, report) = accept(&t, &MeterData::default(), TZ, 42).unwrap();
        assert_eq!(data.p_in_total, 0.182);
        assert_eq!(data.timestamp, 1675263056, "the meter's time, not `now`");
        assert_eq!(report.errors, 0);
    }

    #[test]
    fn rejects_wrong_crc() {
        let mut t = signed("/X\r\n\r\n1-0:1.7.0(00.182*kW)\r\n");
        let bang = t.iter().position(|&b| b == b'!').unwrap();
        t[bang + 1] = if t[bang + 1] == b'0' { b'1' } else { b'0' };
        let err = accept(&t, &MeterData::default(), TZ, 0).unwrap_err();
        assert!(matches!(err, Rejected::CrcMismatch { stated: Some(_), .. }), "{err:?}");
        assert!(err.to_string().starts_with("CRC mismatch"));
    }

    #[test]
    fn rejects_incomplete_telegram() {
        let t = b"/X\r\n\r\n1-0:1.7.0(00.182*kW)\r\n";
        assert_eq!(accept(t, &MeterData::default(), TZ, 0).unwrap_err(), Rejected::Incomplete);
    }

    #[test]
    fn rejected_telegram_changes_nothing() {
        let last = MeterData { p_in_total: 1.0, ..Default::default() };
        let mut t = signed("/X\r\n\r\n1-0:1.7.0(00.182*kW)\r\n");
        let n = t.len();
        t[n - 3] ^= 1; // corrupt the CRC
        assert!(accept(&t, &last, TZ, 0).is_err());
        assert_eq!(last.p_in_total, 1.0);
    }

    #[test]
    fn old_telegram_without_crc_or_time_gets_now() {
        let t = b"/X\r\n\r\n1-0:1.8.1(00012.345*kWh)\r\n!\r\n";
        let (data, report) = accept(t, &MeterData::default(), TZ, 1_700_000_000).unwrap();
        assert_eq!(report.crc, None);
        assert_eq!(data.timestamp, 1_700_000_000);
        assert_eq!(data.e_in[1], 12.345);
    }

    #[test]
    fn keeps_values_the_telegram_leaves_out() {
        let last = MeterData { voltage: [230.0, 231.0, 232.0], ..Default::default() };
        let t = b"/X\r\n\r\n1-0:1.7.0(00.100*kW)\r\n!\r\n";
        let (data, _) = accept(t, &last, TZ, 0).unwrap();
        assert_eq!(data.voltage, [230.0, 231.0, 232.0]);
        assert_eq!(data.p_in_total, 0.1);
    }
}
