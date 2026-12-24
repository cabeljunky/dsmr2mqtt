//! CRC16 as used by DSMR 4 and later (polynomial x^16 + x^15 + x^2 + 1,
//! reflected 0xA001, initial value 0).

pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &byte in data {
        crc ^= u16::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xA001 } else { crc >> 1 };
        }
    }
    crc
}

/// The CRC a telegram should carry: computed from the leading `/` up to and
/// including the `!`. Returns `None` for old-style telegrams (DSMR 2/3)
/// that end in `!\r\n` and carry no CRC.
pub fn telegram_crc(telegram: &[u8]) -> Option<u16> {
    let bang = telegram.iter().rposition(|&b| b == b'!')?;
    let tail = &telegram[bang + 1..];
    let has_crc = tail.len() >= 4 && tail[..4].iter().all(u8::is_ascii_hexdigit);
    has_crc.then(|| crc16(&telegram[..=bang]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vector() {
        // CRC-16/ARC check value
        assert_eq!(crc16(b"123456789"), 0xBB3D);
    }

    #[test]
    fn old_style_has_no_crc() {
        assert_eq!(telegram_crc(b"/X\r\n\r\n!\r\n"), None);
    }

    #[test]
    fn crc_covers_slash_to_bang() {
        let t = b"/X\r\n!ABCD\r\n";
        assert_eq!(telegram_crc(t), Some(crc16(b"/X\r\n!")));
    }

    #[test]
    fn no_end_no_crc() {
        assert_eq!(telegram_crc(b"/X\r\n"), None);
        assert_eq!(telegram_crc(b"/X\r\n!AB\r\n"), None, "too short for a CRC");
    }

    #[test]
    fn empty_input() {
        assert_eq!(crc16(b""), 0);
    }
}
