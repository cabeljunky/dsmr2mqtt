//! Where telegrams come from: a serial port, a pipe, or a file with recorded telegrams.

use std::fs::File;
use std::io::{self, Read};
use std::os::unix::fs::FileTypeExt;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use anyhow::{Context, Result};
use log::{info, warn};
use serialport::{ClearBuffer, DataBits, FlowControl, Parity, SerialPort, StopBits};

/// The two ways a P1 port sends: DSMR 4 and 5 (and the Belgian, Luxembourg and Swedish variants) at 115200 baud 8N1;
/// DSMR 2.2 and 3.0 at 9600 baud 7E1: 7 data bits, even parity, 1 stop bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineMode {
    pub baud: u32,
    pub data_bits: DataBits,
    pub parity: Parity,
}

pub const DSMR4: LineMode = LineMode { baud: 115_200, data_bits: DataBits::Eight, parity: Parity::None };
pub const DSMR2: LineMode = LineMode { baud: 9_600, data_bits: DataBits::Seven, parity: Parity::Even };

/// The modes in the order they are tried.
pub const LINE_MODES: [LineMode; 2] = [DSMR4, DSMR2];

impl std::fmt::Display for LineMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let bits = match self.data_bits {
            DataBits::Five => 5,
            DataBits::Six => 6,
            DataBits::Seven => 7,
            DataBits::Eight => 8,
        };
        let parity = match self.parity {
            Parity::None => 'N',
            Parity::Even => 'E',
            Parity::Odd => 'O',
        };
        write!(f, "{} baud {bits}{parity}1", self.baud)
    }
}

/// How long a single read waits. Short, so a shutdown request is noticed quickly.
pub const READ_TIMEOUT: Duration = Duration::from_secs(1);

pub enum Source {
    Serial(Serial),
    /// A pipe (FIFO), read in a thread of its own: a read of a pipe that stays silent waits for ever, and a stop
    /// request would never be noticed. Here it waits at most READ_TIMEOUT, as on a serial port.
    Pipe(Pipe),
    File(File),
}

pub struct Pipe {
    chunks: Receiver<io::Result<Vec<u8>>>,
    /// The rest of a chunk that did not fit in the buffer of the last read.
    rest: Vec<u8>,
}

impl Pipe {
    fn new(mut file: File) -> Self {
        let (tx, chunks) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                let chunk = match file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => Ok(buf[..n].to_vec()),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => Err(e),
                };
                let failed = chunk.is_err();
                // The receiver is gone when the source was dropped, after a config change or at the end
                if tx.send(chunk).is_err() || failed {
                    break;
                }
            }
        });
        Pipe { chunks, rest: Vec::new() }
    }

    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.rest.is_empty() {
            match self.chunks.recv_timeout(READ_TIMEOUT) {
                Ok(chunk) => self.rest = chunk?,
                Err(RecvTimeoutError::Timeout) => return Err(io::ErrorKind::TimedOut.into()),
                // The writer closed the pipe: the end, as of a file
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
            }
        }
        let n = self.rest.len().min(buf.len());
        buf[..n].copy_from_slice(&self.rest[..n]);
        self.rest.drain(..n);
        Ok(n)
    }
}

pub struct Serial {
    port: Box<dyn SerialPort>,
    mode: LineMode,
    /// Clear the 8th bit of what is read: in a 7-bit mode, in case the adapter left it at 8 bits and the parity bit
    /// arrives as the 8th bit. Telegrams are ASCII, so this changes nothing else.
    seven_bit: bool,
}

impl Source {
    /// Open a serial device (115200 baud 8N1), or a regular file or pipe as-is.
    pub fn open(path: &str) -> Result<Self> {
        let meta = std::fs::metadata(path).with_context(|| format!("opening {path}"))?;
        let ft = meta.file_type();
        if ft.is_file() || ft.is_fifo() {
            let file = File::open(path).with_context(|| format!("opening {path}"))?;
            return Ok(if ft.is_fifo() { Source::Pipe(Pipe::new(file)) } else { Source::File(file) });
        }
        let mode = LINE_MODES[0];
        let port = serialport::new(path, mode.baud)
            .data_bits(mode.data_bits)
            .parity(mode.parity)
            .stop_bits(StopBits::One)
            .flow_control(FlowControl::None)
            .timeout(READ_TIMEOUT)
            .open()
            .with_context(|| format!("opening serial device {path}"))?;
        Ok(Self::from_port(port))
    }

    /// A port that is open already, set to the first line mode.
    pub fn from_port(mut port: Box<dyn SerialPort>) -> Self {
        let mode = LINE_MODES[0];
        let seven_bit = apply_mode(port.as_mut(), mode);
        port.clear(ClearBuffer::Input).ok();
        Source::Serial(Serial { port, mode, seven_bit })
    }

    pub fn is_serial(&self) -> bool {
        matches!(self, Source::Serial(_))
    }

    /// Switch a serial port to the other DSMR line mode: 115200 baud 8N1 or 9600 baud 7E1. Returns the new mode.
    pub fn toggle_line_mode(&mut self) -> Result<Option<LineMode>> {
        let Source::Serial(serial) = self else { return Ok(None) };
        let next = if serial.mode == LINE_MODES[0] { LINE_MODES[1] } else { LINE_MODES[0] };
        serial.port.set_baud_rate(next.baud).with_context(|| format!("setting {next}"))?;
        serial.seven_bit = apply_mode(serial.port.as_mut(), next);
        serial.mode = next;
        serial.port.clear(ClearBuffer::Input).ok();
        Ok(Some(next))
    }

    /// The line mode of a serial port.
    pub fn line_mode(&self) -> Option<LineMode> {
        match self {
            Source::Serial(serial) => Some(serial.mode),
            Source::Pipe(_) | Source::File(_) => None,
        }
    }
}

/// Set the data bits and parity of a mode. Returns whether to clear the 8th bit of what is read: for a 7-bit mode,
/// always, because some adapters cannot do 7 bits and stay at 8 (then the parity bit arrives as the 8th bit).
fn apply_mode(port: &mut dyn SerialPort, mode: LineMode) -> bool {
    let seven_bit = mode.data_bits == DataBits::Seven;
    let set = port.set_data_bits(mode.data_bits).and_then(|()| port.set_parity(mode.parity));
    match set {
        Err(e) if seven_bit => {
            warn!("The serial port cannot do {mode} ({e}); reading 8 bits and dropping the parity bit");
            port.set_data_bits(DataBits::Eight).ok();
            port.set_parity(Parity::None).ok();
        }
        Err(e) => warn!("The serial port cannot do {mode}: {e}"),
        // Some drivers accept 7 bits without an error and stay at 8 (a pseudo-terminal does): the same, quietly
        Ok(()) if seven_bit && port.data_bits().is_ok_and(|bits| bits != DataBits::Seven) => {
            info!("The serial port stays at 8 data bits for {mode}; dropping the parity bit");
        }
        Ok(()) => {}
    }
    seven_bit
}

impl Read for Source {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Source::Serial(serial) => match serial.port.read(buf) {
                // A serial port never reaches end of file: 0 bytes is a timeout.
                Ok(0) => Err(io::ErrorKind::TimedOut.into()),
                Ok(n) => {
                    if serial.seven_bit {
                        buf[..n].iter_mut().for_each(|b| *b &= 0x7F);
                    }
                    Ok(n)
                }
                Err(e) => Err(e),
            },
            Source::Pipe(pipe) => pipe.read(buf),
            Source::File(file) => file.read(buf),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regular_file_is_read_as_is() {
        let path = std::env::temp_dir().join(format!("dsmr2mqtt-source-{}.txt", std::process::id()));
        std::fs::write(&path, b"/X\r\n!\r\n").unwrap();
        let mut source = Source::open(path.to_str().unwrap()).unwrap();
        assert!(!source.is_serial());
        assert_eq!(source.toggle_line_mode().unwrap(), None, "files have no line mode");
        assert_eq!(source.line_mode(), None);
        let mut text = String::new();
        source.read_to_string(&mut text).unwrap();
        assert_eq!(text, "/X\r\n!\r\n");
    }

    /// A meter on a pipe that sends nothing: a read gives up after READ_TIMEOUT, so a stop request is noticed; what is
    /// written arrives whole, also through a small buffer; when the writer closes the pipe, it is the end.
    #[test]
    fn a_silent_pipe_times_out_so_a_stop_is_noticed() {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!("dsmr2mqtt-pipe-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let fifo = std::process::Command::new("mkfifo").arg(&path).status().expect("mkfifo");
        assert!(fifo.success());
        let writer_path = path.clone();
        // Opening a FIFO waits for the other end: the writer opens it in a thread
        let writer = std::thread::spawn(move || std::fs::OpenOptions::new().write(true).open(writer_path).unwrap());
        let mut source = Source::open(path.to_str().unwrap()).unwrap();
        let mut meter = writer.join().unwrap();
        assert!(!source.is_serial());
        assert_eq!(source.line_mode(), None);

        let mut buf = [0u8; 4];
        let started = std::time::Instant::now();
        let err = source.read(&mut buf).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < READ_TIMEOUT * 3, "waited {:?}", started.elapsed());

        meter.write_all(b"/X\r\n!\r\n").unwrap();
        drop(meter);
        let mut text = Vec::new();
        loop {
            match source.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => text.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::TimedOut => continue,
                Err(e) => panic!("{e}"),
            }
        }
        assert_eq!(text, b"/X\r\n!\r\n");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn line_modes_of_dsmr() {
        assert_eq!(DSMR4.to_string(), "115200 baud 8N1");
        assert_eq!(DSMR2.to_string(), "9600 baud 7E1");
    }

    /// The same bytes with even parity in the 8th bit: what an 8-bit port reads from a 7E1 sender.
    fn with_parity(text: &[u8]) -> Vec<u8> {
        text.iter().map(|&b| if b.count_ones() % 2 == 1 { b | 0x80 } else { b }).collect()
    }

    #[cfg(unix)]
    mod pty {
        use super::*;
        use crate::reader::{ReadOutcome, TelegramReader};
        use serialport::TTYPort;
        use std::io::Write;

        /// A pseudo-terminal pair: the program reads the one end, the test is the meter on the other.
        fn pair() -> (TTYPort, Source) {
            let (meter, port) = TTYPort::pair().expect("a pseudo-terminal");
            let mut port: Box<dyn SerialPort> = Box::new(port);
            port.set_timeout(Duration::from_millis(200)).unwrap();
            (meter, Source::from_port(port))
        }

        #[test]
        fn switches_between_8n1_and_7e1() {
            let (_meter, mut source) = pair();
            assert_eq!(source.line_mode(), Some(DSMR4));
            assert_eq!(source.toggle_line_mode().unwrap(), Some(DSMR2));
            let Source::Serial(serial) = &source else { unreachable!() };
            assert_eq!(serial.port.baud_rate().unwrap(), 9_600);
            // A real UART takes 7E1; a pseudo-terminal stays at 8N1. Either way the parity bit is dropped.
            let bits = serial.port.data_bits().unwrap();
            assert!(bits == DataBits::Seven || bits == DataBits::Eight, "{bits:?}");
            assert!(serial.seven_bit, "7-bit mode drops the 8th bit");
            assert_eq!(source.toggle_line_mode().unwrap(), Some(DSMR4));
            let Source::Serial(serial) = &source else { unreachable!() };
            assert_eq!(serial.port.baud_rate().unwrap(), 115_200);
            assert_eq!(serial.port.data_bits().unwrap(), DataBits::Eight);
            assert_eq!(serial.port.parity().unwrap(), Parity::None);
            assert!(!serial.seven_bit, "8N1 passes every bit");
        }

        #[test]
        fn dsmr3_telegram_with_parity_bits_is_read() {
            let telegram = std::fs::read("tests/data/p1-example-3.0.txt").unwrap();
            let (mut meter, mut source) = pair();
            source.toggle_line_mode().unwrap();
            meter.write_all(&with_parity(&telegram)).unwrap();
            let mut reader = TelegramReader::new(source);
            let ReadOutcome::Telegram(t) = reader.read_telegram().unwrap() else { panic!("no telegram") };
            let text = String::from_utf8(t).expect("ASCII again");
            let first = String::from_utf8_lossy(&telegram).lines().next().unwrap().to_string();
            assert!(text.starts_with(&first), "{text}");
            assert!(text.contains("0-1:24.3.0"), "the DSMR 3 gas reading came through: {text}");
        }

        #[test]
        fn at_115200_the_8th_bit_stays() {
            let (mut meter, mut source) = pair();
            meter.write_all(&[0xAF, b'X']).unwrap();
            let mut buf = [0u8; 2];
            source.read_exact(&mut buf).unwrap();
            assert_eq!(buf, [0xAF, b'X'], "8N1 passes every bit");
        }
    }

    #[test]
    fn missing_device_is_an_error() {
        let err = Source::open("/dev/does-not-exist").err().expect("must fail");
        assert!(format!("{err:#}").contains("/dev/does-not-exist"));
    }
}
