//! Find P1 telegrams in a byte stream.
//!
//! A telegram starts with `/` and ends with `!`, followed either by CR LF
//! (DSMR 2/3) or by a 4-digit hex CRC and CR LF (DSMR 4 and later).

use std::io::{self, ErrorKind, Read};

/// Largest telegram we accept. A DSMR long text message alone can be
/// 2048 bytes, hex-encoded to 4096 characters.
pub const MAX_TELEGRAM: usize = 16 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum ReadOutcome {
    /// A complete telegram, from `/` up to and including the final LF.
    Telegram(Vec<u8>),
    /// The source delivered nothing before its read timeout.
    NoData,
    /// The source delivered many bytes that never formed a telegram. On a
    /// serial port this usually means a wrong baud rate.
    Garbage,
    /// End of file: the source will never deliver more.
    Eof,
}

/// Scans a byte source for telegrams.
pub struct TelegramReader<R> {
    source: R,
    buf: [u8; 512],
    pos: usize,
    len: usize,
    /// Give up with [`ReadOutcome::Garbage`] after this many bytes that are not part of a telegram.
    max_junk: usize,
    // Scan state, kept across timeouts so a slow telegram is not lost.
    telegram: Vec<u8>,
    /// Set once we've seen the `!`: the bytes that follow it.
    tail: Option<Vec<u8>>,
    junk: usize,
}

enum Byte {
    Data(u8),
    Timeout,
    Eof,
}

impl<R: Read> TelegramReader<R> {
    pub fn new(source: R) -> Self {
        Self {
            source,
            buf: [0; 512],
            pos: 0,
            len: 0,
            max_junk: MAX_TELEGRAM,
            telegram: Vec::new(),
            tail: None,
            junk: 0,
        }
    }

    pub fn get_mut(&mut self) -> &mut R {
        &mut self.source
    }

    /// Drop bytes already read from the source but not yet scanned, e.g.
    /// after changing the baud rate.
    pub fn discard_buffer(&mut self) {
        self.pos = 0;
        self.len = 0;
        self.telegram.clear();
        self.tail = None;
        self.junk = 0;
    }

    fn next_byte(&mut self) -> io::Result<Byte> {
        if self.pos == self.len {
            match self.source.read(&mut self.buf) {
                Ok(0) => return Ok(Byte::Eof),
                Ok(n) => {
                    self.pos = 0;
                    self.len = n;
                }
                Err(e) if e.kind() == ErrorKind::TimedOut || e.kind() == ErrorKind::WouldBlock => {
                    return Ok(Byte::Timeout);
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => return Ok(Byte::Timeout),
                Err(e) => return Err(e),
            }
        }
        self.pos += 1;
        Ok(Byte::Data(self.buf[self.pos - 1]))
    }

    /// Read until a complete telegram, a timeout, end of file, or too many
    /// bytes that are not part of a telegram. A telegram cut short by a
    /// timeout is continued by the next call.
    pub fn read_telegram(&mut self) -> io::Result<ReadOutcome> {
        loop {
            let byte = match self.next_byte()? {
                Byte::Data(b) => b,
                Byte::Timeout => return Ok(ReadOutcome::NoData),
                Byte::Eof => return Ok(ReadOutcome::Eof),
            };

            if self.telegram.is_empty() {
                if byte == b'/' {
                    self.telegram.push(byte);
                } else {
                    self.junk += 1;
                }
            } else if let Some(t) = self.tail.as_mut() {
                t.push(byte);
                match valid_tail(t) {
                    TailState::Complete => {
                        let mut telegram = std::mem::take(&mut self.telegram);
                        telegram.extend_from_slice(t);
                        self.tail = None;
                        self.junk = 0;
                        return Ok(ReadOutcome::Telegram(telegram));
                    }
                    TailState::Partial => {}
                    TailState::Invalid => {
                        log::debug!("Invalid telegram end, restart scanning");
                        self.junk += self.telegram.len() + t.len();
                        self.telegram.clear();
                        self.tail = None;
                    }
                }
            } else if byte == b'/' {
                // A new start before the old telegram ended: start over from here.
                self.junk += self.telegram.len();
                self.telegram.clear();
                self.telegram.push(byte);
            } else {
                self.telegram.push(byte);
                if byte == b'!' {
                    self.tail = Some(Vec::with_capacity(6));
                } else if self.telegram.len() >= MAX_TELEGRAM {
                    log::debug!("Telegram too long, restart scanning");
                    self.junk += self.telegram.len();
                    self.telegram.clear();
                }
            }

            if self.junk >= self.max_junk {
                self.junk = 0;
                return Ok(ReadOutcome::Garbage);
            }
        }
    }
}

enum TailState {
    Complete,
    Partial,
    Invalid,
}

/// The bytes after `!`: an optional 4-digit hex CRC, then CR LF. A bare LF
/// is accepted too, as some serial bridges drop the CR.
fn valid_tail(t: &[u8]) -> TailState {
    let crc_len = if t.first().is_some_and(u8::is_ascii_hexdigit) { 4 } else { 0 };
    for (i, &b) in t.iter().enumerate() {
        let ok = match i.checked_sub(crc_len) {
            None => b.is_ascii_hexdigit(),
            Some(0) => b == b'\r' || b == b'\n',
            Some(1) => b == b'\n' && t[crc_len] == b'\r',
            Some(_) => false,
        };
        if !ok {
            return TailState::Invalid;
        }
        if b == b'\n' {
            return TailState::Complete;
        }
    }
    TailState::Partial
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(input: &[u8]) -> Vec<ReadOutcome> {
        let mut r = TelegramReader::new(input);
        let mut out = Vec::new();
        loop {
            let o = r.read_telegram().unwrap();
            let eof = o == ReadOutcome::Eof;
            out.push(o);
            if eof {
                return out;
            }
        }
    }

    #[test]
    fn finds_telegrams_between_junk() {
        let input = b"garbage!\r\n/A\r\n\r\n1-0:1.8.1(1*kWh)\r\n!ABCD\r\nxx/B\r\n!\r\n";
        let out = read_all(input);
        assert_eq!(
            out,
            vec![
                ReadOutcome::Telegram(b"/A\r\n\r\n1-0:1.8.1(1*kWh)\r\n!ABCD\r\n".to_vec()),
                ReadOutcome::Telegram(b"/B\r\n!\r\n".to_vec()),
                ReadOutcome::Eof,
            ]
        );
    }

    #[test]
    fn accepts_lf_only_end() {
        let out = read_all(b"/A\r\n!ABCD\n/B\r\n!\n");
        assert_eq!(out[0], ReadOutcome::Telegram(b"/A\r\n!ABCD\n".to_vec()));
        assert_eq!(out[1], ReadOutcome::Telegram(b"/B\r\n!\n".to_vec()));
    }

    #[test]
    fn rejects_bad_end_and_restarts() {
        let out = read_all(b"/A\r\n!ZZ\r\n/B\r\n!\r\n");
        assert_eq!(out[0], ReadOutcome::Telegram(b"/B\r\n!\r\n".to_vec()));
    }

    #[test]
    fn too_much_junk_is_garbage() {
        let junk = vec![b'x'; MAX_TELEGRAM + 10];
        let mut r = TelegramReader::new(&junk[..]);
        assert_eq!(r.read_telegram().unwrap(), ReadOutcome::Garbage);
    }

    /// A source that hands out its chunks one per read; `None` is a timeout.
    struct Chunks(std::collections::VecDeque<Option<&'static [u8]>>);

    impl Read for Chunks {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.pop_front() {
                None => Ok(0),
                Some(None) => Err(ErrorKind::TimedOut.into()),
                Some(Some(chunk)) => {
                    buf[..chunk.len()].copy_from_slice(chunk);
                    Ok(chunk.len())
                }
            }
        }
    }

    fn chunks(parts: &[Option<&'static [u8]>]) -> TelegramReader<Chunks> {
        TelegramReader::new(Chunks(parts.iter().copied().collect()))
    }

    #[test]
    fn telegram_survives_timeouts() {
        let mut r = chunks(&[Some(b"/A\r\n1-0:1"), None, Some(b".7.0(1*kW)\r\n!AB"), None, Some(b"CD\r\n")]);
        assert_eq!(r.read_telegram().unwrap(), ReadOutcome::NoData);
        assert_eq!(r.read_telegram().unwrap(), ReadOutcome::NoData);
        assert_eq!(r.read_telegram().unwrap(), ReadOutcome::Telegram(b"/A\r\n1-0:1.7.0(1*kW)\r\n!ABCD\r\n".to_vec()));
        assert_eq!(r.read_telegram().unwrap(), ReadOutcome::Eof);
    }

    #[test]
    fn discard_buffer_drops_partial_telegram() {
        let mut r = chunks(&[Some(b"/A\r\n1-0:1"), None, Some(b"tail!\r\n/B\r\n!\r\n")]);
        assert_eq!(r.read_telegram().unwrap(), ReadOutcome::NoData);
        r.discard_buffer();
        assert_eq!(r.read_telegram().unwrap(), ReadOutcome::Telegram(b"/B\r\n!\r\n".to_vec()));
    }

    #[test]
    fn new_start_restarts_telegram() {
        let out = read_all(b"/A\r\n1-0:1.7.0(1/B\r\n!\r\n");
        assert_eq!(out[0], ReadOutcome::Telegram(b"/B\r\n!\r\n".to_vec()));
    }

    #[test]
    fn overlong_telegram_is_dropped() {
        let mut input = b"/".to_vec();
        input.extend(std::iter::repeat_n(b'x', MAX_TELEGRAM + 5));
        input.extend_from_slice(b"!\r\n/B\r\n!\r\n");
        let out = read_all(&input);
        // The dropped bytes count as garbage, then the next telegram is found
        assert_eq!(out[0], ReadOutcome::Garbage);
        assert_eq!(out[1], ReadOutcome::Telegram(b"/B\r\n!\r\n".to_vec()));
    }

    #[test]
    fn read_errors_are_passed_on() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("unplugged"))
            }
        }
        assert!(TelegramReader::new(Broken).read_telegram().is_err());
    }

    #[test]
    fn tail_states() {
        assert!(matches!(valid_tail(b"AB"), TailState::Partial));
        assert!(matches!(valid_tail(b"ABCD\r"), TailState::Partial));
        assert!(matches!(valid_tail(b"ABCD\r\n"), TailState::Complete));
        assert!(matches!(valid_tail(b"\n"), TailState::Complete));
        assert!(matches!(valid_tail(b"ABCDE"), TailState::Invalid));
        assert!(matches!(valid_tail(b"\r\r"), TailState::Invalid));
        assert!(matches!(valid_tail(b"AB\r"), TailState::Invalid));
    }
}
