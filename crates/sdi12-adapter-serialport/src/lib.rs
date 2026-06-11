//! Host serial-port adapter built on the [`serialport`] crate.
//!
//! This adapter is intended for desktop Linux, macOS, Windows, and full-fat SBC
//! recorder applications where SDI-12 is reached through a serial or USB
//! adapter. It can configure 1200-baud 7E1 ASCII and 8N1 binary/packed modes,
//! perform byte I/O with per-read timeouts, and use the host driver's break
//! control for recorder breaks. It cannot prove SDI-12 electrical compliance by
//! itself: line release, bus contention, and responder-grade break/idle
//! detection depend on the external interface hardware and OS driver.

#![deny(unsafe_code)]

use sdi12_bus::{
    BAUD_RATE, BusProvenance, Delay, DriveLine, Duration, EchoProvenance, ErrorType, Flush,
    FrameMode, LineState, MonotonicClock, ReadByte, ReleaseLine, SetFrameMode, WriteByte,
    byte_completion_timeout,
};
use serialport::{ClearBuffer, DataBits, FlowControl, Parity, SerialPort, StopBits};
use std::io::{Read, Write};
use std::time::{Duration as StdDuration, Instant};

pub const SERIALPORT_PROVENANCE: BusProvenance =
    BusProvenance::byte_stream(EchoProvenance::Drained);

#[doc(hidden)]
pub trait HostSerialPort: Read + Write + Send {
    fn set_host_baud_rate(&mut self, baud_rate: u32) -> serialport::Result<()>;
    fn set_host_data_bits(&mut self, data_bits: DataBits) -> serialport::Result<()>;
    fn set_host_flow_control(&mut self, flow_control: FlowControl) -> serialport::Result<()>;
    fn set_host_parity(&mut self, parity: Parity) -> serialport::Result<()>;
    fn set_host_stop_bits(&mut self, stop_bits: StopBits) -> serialport::Result<()>;
    fn set_host_timeout(&mut self, timeout: StdDuration) -> serialport::Result<()>;
    fn set_host_break(&self) -> serialport::Result<()>;
    fn clear_host_break(&self) -> serialport::Result<()>;
    fn clear_host_input_buffer(&self) -> serialport::Result<()>;
}

impl<T> HostSerialPort for T
where
    T: SerialPort,
{
    fn set_host_baud_rate(&mut self, baud_rate: u32) -> serialport::Result<()> {
        self.set_baud_rate(baud_rate)
    }

    fn set_host_data_bits(&mut self, data_bits: DataBits) -> serialport::Result<()> {
        self.set_data_bits(data_bits)
    }

    fn set_host_flow_control(&mut self, flow_control: FlowControl) -> serialport::Result<()> {
        self.set_flow_control(flow_control)
    }

    fn set_host_parity(&mut self, parity: Parity) -> serialport::Result<()> {
        self.set_parity(parity)
    }

    fn set_host_stop_bits(&mut self, stop_bits: StopBits) -> serialport::Result<()> {
        self.set_stop_bits(stop_bits)
    }

    fn set_host_timeout(&mut self, timeout: StdDuration) -> serialport::Result<()> {
        self.set_timeout(timeout)
    }

    fn set_host_break(&self) -> serialport::Result<()> {
        self.set_break()
    }

    fn clear_host_break(&self) -> serialport::Result<()> {
        self.clear_break()
    }

    fn clear_host_input_buffer(&self) -> serialport::Result<()> {
        self.clear(ClearBuffer::Input)
    }
}

#[derive(Debug)]
pub struct BoxedSerialPort {
    inner: Box<dyn SerialPort>,
}

impl BoxedSerialPort {
    pub fn new(inner: Box<dyn SerialPort>) -> Self {
        Self { inner }
    }

    pub fn into_inner(self) -> Box<dyn SerialPort> {
        self.inner
    }
}

impl Read for BoxedSerialPort {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Write for BoxedSerialPort {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

impl HostSerialPort for BoxedSerialPort {
    fn set_host_baud_rate(&mut self, baud_rate: u32) -> serialport::Result<()> {
        self.inner.set_baud_rate(baud_rate)
    }

    fn set_host_data_bits(&mut self, data_bits: DataBits) -> serialport::Result<()> {
        self.inner.set_data_bits(data_bits)
    }

    fn set_host_flow_control(&mut self, flow_control: FlowControl) -> serialport::Result<()> {
        self.inner.set_flow_control(flow_control)
    }

    fn set_host_parity(&mut self, parity: Parity) -> serialport::Result<()> {
        self.inner.set_parity(parity)
    }

    fn set_host_stop_bits(&mut self, stop_bits: StopBits) -> serialport::Result<()> {
        self.inner.set_stop_bits(stop_bits)
    }

    fn set_host_timeout(&mut self, timeout: StdDuration) -> serialport::Result<()> {
        self.inner.set_timeout(timeout)
    }

    fn set_host_break(&self) -> serialport::Result<()> {
        self.inner.set_break()
    }

    fn clear_host_break(&self) -> serialport::Result<()> {
        self.inner.clear_break()
    }

    fn clear_host_input_buffer(&self) -> serialport::Result<()> {
        self.inner.clear(ClearBuffer::Input)
    }
}

#[derive(Debug)]
pub enum Error {
    Serial(serialport::Error),
    Io(std::io::Error),
}

impl From<serialport::Error> for Error {
    fn from(value: serialport::Error) -> Self {
        Self::Serial(value)
    }
}

impl From<std::io::Error> for Error {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Serial(error) => write!(f, "serial port error: {error}"),
            Self::Io(error) => write!(f, "serial I/O error: {error}"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug)]
pub struct SerialPortBus<T> {
    inner: T,
    mode: FrameMode,
    epoch: Instant,
    drain_input_after_local_activity: bool,
}

impl<T> SerialPortBus<T> {
    pub fn new(inner: T) -> Self {
        Self {
            inner,
            mode: FrameMode::Ascii7E1,
            epoch: Instant::now(),
            drain_input_after_local_activity: true,
        }
    }

    /// Enable or disable input-buffer clearing after locally transmitted frames.
    ///
    /// Many USB/serial SDI-12 interfaces echo locally generated break or command
    /// bytes back to the host. Clearing the host input buffer after `flush`, and
    /// before the recorder releases the bus for a sensor response, prevents those
    /// stale bytes from being parsed as sensor data. Disable this only for
    /// interface hardware that is known not to echo and whose driver makes input
    /// clearing unsafe.
    pub fn set_drain_input_after_local_activity(&mut self, enabled: bool) {
        self.drain_input_after_local_activity = enabled;
    }

    pub const fn drain_input_after_local_activity(&self) -> bool {
        self.drain_input_after_local_activity
    }

    pub fn with_drain_input_after_local_activity(mut self, enabled: bool) -> Self {
        self.set_drain_input_after_local_activity(enabled);
        self
    }

    pub fn into_inner(self) -> T {
        self.inner
    }

    pub fn inner_ref(&self) -> &T {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut T {
        &mut self.inner
    }

    pub const fn frame_mode(&self) -> FrameMode {
        self.mode
    }

    fn maybe_drain_input_after_local_activity(&mut self) -> Result<(), Error>
    where
        T: HostSerialPort,
    {
        if self.drain_input_after_local_activity {
            self.inner.clear_host_input_buffer()?;
        }
        Ok(())
    }
}

impl SerialPortBus<BoxedSerialPort> {
    pub fn open(path: &str, timeout: Duration) -> Result<Self, Error> {
        let port = serialport::new(path, BAUD_RATE)
            .data_bits(DataBits::Seven)
            .parity(Parity::Even)
            .stop_bits(StopBits::One)
            .flow_control(FlowControl::None)
            .timeout(to_std_duration(timeout))
            .open()?;
        let mut bus = Self::new(BoxedSerialPort::new(port));
        bus.set_frame_mode(FrameMode::Ascii7E1)?;
        Ok(bus)
    }

    pub fn from_boxed(inner: Box<dyn SerialPort>) -> Self {
        Self::new(BoxedSerialPort::new(inner))
    }
}

impl<T> ErrorType for SerialPortBus<T> {
    type Error = Error;
}

impl<T> SetFrameMode for SerialPortBus<T>
where
    T: HostSerialPort,
{
    fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
        self.inner.set_host_baud_rate(BAUD_RATE)?;
        self.inner.set_host_flow_control(FlowControl::None)?;
        self.inner.set_host_stop_bits(StopBits::One)?;
        match mode {
            FrameMode::Ascii7E1 => {
                self.inner.set_host_data_bits(DataBits::Seven)?;
                self.inner.set_host_parity(Parity::Even)?;
            }
            FrameMode::PackedAscii7E1Over8N1 | FrameMode::Binary8N1 => {
                self.inner.set_host_data_bits(DataBits::Eight)?;
                self.inner.set_host_parity(Parity::None)?;
            }
        }
        self.mode = mode;
        Ok(())
    }
}

impl<T> ReadByte for SerialPortBus<T>
where
    T: HostSerialPort,
{
    fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
        self.inner.set_host_timeout(host_read_timeout(timeout))?;
        let mut byte = [0u8; 1];
        match self.inner.read(&mut byte) {
            Ok(0) => Ok(None),
            Ok(_) => Ok(Some(byte[0])),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(Error::Io(error)),
        }
    }
}

impl<T> WriteByte for SerialPortBus<T>
where
    T: HostSerialPort,
{
    fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
        self.inner.write_all(&[byte]).map_err(Error::Io)
    }
}

impl<T> Flush for SerialPortBus<T>
where
    T: HostSerialPort,
{
    fn flush(&mut self) -> Result<(), Self::Error> {
        self.inner.flush().map_err(Error::Io)?;
        self.maybe_drain_input_after_local_activity()
    }
}

impl<T> DriveLine for SerialPortBus<T>
where
    T: HostSerialPort,
{
    fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
        match state {
            LineState::Marking => self.inner.clear_host_break()?,
            LineState::Spacing => self.inner.set_host_break()?,
        }
        Ok(())
    }
}

impl<T> ReleaseLine for SerialPortBus<T>
where
    T: HostSerialPort,
{
    fn release_line(&mut self) -> Result<(), Self::Error> {
        self.inner.clear_host_break()?;
        Ok(())
    }
}

impl<T> Delay for SerialPortBus<T> {
    fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
        std::thread::sleep(to_std_duration(duration));
        Ok(())
    }
}

impl<T> MonotonicClock for SerialPortBus<T> {
    fn now(&mut self) -> Result<Duration, Self::Error> {
        let micros = self.epoch.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
        Ok(Duration::from_micros(micros))
    }
}

fn to_std_duration(duration: Duration) -> StdDuration {
    StdDuration::from_micros(duration.as_micros())
}

fn host_read_timeout(timeout: Duration) -> StdDuration {
    to_std_duration(byte_completion_timeout(timeout))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serialport::ErrorKind;
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    #[derive(Debug)]
    struct MockPort {
        baud_rate: u32,
        data_bits: DataBits,
        flow_control: FlowControl,
        parity: Parity,
        stop_bits: StopBits,
        timeout: StdDuration,
        reads: RefCell<VecDeque<u8>>,
        writes: Vec<u8>,
        flushed: bool,
        break_set: Cell<bool>,
        clear_calls: Cell<u32>,
    }

    impl Default for MockPort {
        fn default() -> Self {
            Self {
                baud_rate: 9_600,
                data_bits: DataBits::Eight,
                flow_control: FlowControl::None,
                parity: Parity::None,
                stop_bits: StopBits::One,
                timeout: StdDuration::ZERO,
                reads: RefCell::new(VecDeque::new()),
                writes: Vec::new(),
                flushed: false,
                break_set: Cell::new(false),
                clear_calls: Cell::new(0),
            }
        }
    }

    impl Read for MockPort {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            let Some(byte) = self.reads.borrow_mut().pop_front() else {
                return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout"));
            };
            buf[0] = byte;
            Ok(1)
        }
    }

    impl Write for MockPort {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.writes.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.flushed = true;
            Ok(())
        }
    }

    impl SerialPort for MockPort {
        fn name(&self) -> Option<String> {
            Some("mock".to_owned())
        }

        fn baud_rate(&self) -> serialport::Result<u32> {
            Ok(self.baud_rate)
        }

        fn data_bits(&self) -> serialport::Result<DataBits> {
            Ok(self.data_bits)
        }

        fn flow_control(&self) -> serialport::Result<FlowControl> {
            Ok(self.flow_control)
        }

        fn parity(&self) -> serialport::Result<Parity> {
            Ok(self.parity)
        }

        fn stop_bits(&self) -> serialport::Result<StopBits> {
            Ok(self.stop_bits)
        }

        fn timeout(&self) -> StdDuration {
            self.timeout
        }

        fn set_baud_rate(&mut self, baud_rate: u32) -> serialport::Result<()> {
            self.baud_rate = baud_rate;
            Ok(())
        }

        fn set_data_bits(&mut self, data_bits: DataBits) -> serialport::Result<()> {
            self.data_bits = data_bits;
            Ok(())
        }

        fn set_flow_control(&mut self, flow_control: FlowControl) -> serialport::Result<()> {
            self.flow_control = flow_control;
            Ok(())
        }

        fn set_parity(&mut self, parity: Parity) -> serialport::Result<()> {
            self.parity = parity;
            Ok(())
        }

        fn set_stop_bits(&mut self, stop_bits: StopBits) -> serialport::Result<()> {
            self.stop_bits = stop_bits;
            Ok(())
        }

        fn set_timeout(&mut self, timeout: StdDuration) -> serialport::Result<()> {
            self.timeout = timeout;
            Ok(())
        }

        fn write_request_to_send(&mut self, _level: bool) -> serialport::Result<()> {
            Ok(())
        }

        fn write_data_terminal_ready(&mut self, _level: bool) -> serialport::Result<()> {
            Ok(())
        }

        fn read_clear_to_send(&mut self) -> serialport::Result<bool> {
            Ok(false)
        }

        fn read_data_set_ready(&mut self) -> serialport::Result<bool> {
            Ok(false)
        }

        fn read_ring_indicator(&mut self) -> serialport::Result<bool> {
            Ok(false)
        }

        fn read_carrier_detect(&mut self) -> serialport::Result<bool> {
            Ok(false)
        }

        fn bytes_to_read(&self) -> serialport::Result<u32> {
            Ok(self.reads.borrow().len() as u32)
        }

        fn bytes_to_write(&self) -> serialport::Result<u32> {
            Ok(self.writes.len() as u32)
        }

        fn clear(&self, buffer_to_clear: ClearBuffer) -> serialport::Result<()> {
            self.clear_calls.set(self.clear_calls.get() + 1);
            if matches!(buffer_to_clear, ClearBuffer::Input | ClearBuffer::All) {
                self.reads.borrow_mut().clear();
            }
            Ok(())
        }

        fn try_clone(&self) -> serialport::Result<Box<dyn SerialPort>> {
            Err(serialport::Error::new(
                ErrorKind::Unknown,
                "mock clone unsupported",
            ))
        }

        fn set_break(&self) -> serialport::Result<()> {
            self.break_set.set(true);
            Ok(())
        }

        fn clear_break(&self) -> serialport::Result<()> {
            self.break_set.set(false);
            Ok(())
        }
    }

    #[test]
    fn configures_ascii_and_binary_frame_modes() {
        let mut bus = SerialPortBus::new(MockPort::default());
        bus.set_frame_mode(FrameMode::Ascii7E1).unwrap();
        assert_eq!(bus.frame_mode(), FrameMode::Ascii7E1);
        assert_eq!(bus.inner_ref().baud_rate, BAUD_RATE);
        assert_eq!(bus.inner_ref().data_bits, DataBits::Seven);
        assert_eq!(bus.inner_ref().parity, Parity::Even);
        assert_eq!(bus.inner_ref().stop_bits, StopBits::One);

        bus.set_frame_mode(FrameMode::Binary8N1).unwrap();
        assert_eq!(bus.frame_mode(), FrameMode::Binary8N1);
        assert_eq!(bus.inner_ref().data_bits, DataBits::Eight);
        assert_eq!(bus.inner_ref().parity, Parity::None);
    }

    #[test]
    fn reads_with_timeout_and_writes_bytes() {
        let mut port = MockPort::default();
        port.reads.get_mut().push_back(b'0');
        let mut bus = SerialPortBus::new(port);

        assert_eq!(
            bus.read_byte(Duration::from_millis(15)).unwrap(),
            Some(b'0')
        );
        assert_eq!(
            bus.inner_ref().timeout,
            StdDuration::from_micros(15_000 + sdi12_bus::BYTE_TIME_7E1_US)
        );
        assert_eq!(bus.read_byte(Duration::from_millis(1)).unwrap(), None);

        bus.write_byte(b'!').unwrap();
        bus.flush().unwrap();
        let port = bus.into_inner();
        assert_eq!(port.writes, b"!");
        assert!(port.flushed);
    }

    #[test]
    fn flush_drains_stale_echo_by_default() {
        let mut port = MockPort::default();
        port.reads.get_mut().extend(b"0!");
        let mut bus = SerialPortBus::new(port);

        bus.flush().unwrap();

        assert_eq!(bus.inner_ref().clear_calls.get(), 1);
        assert_eq!(bus.read_byte(Duration::from_millis(1)).unwrap(), None);
    }

    #[test]
    fn input_drain_can_be_disabled() {
        let mut port = MockPort::default();
        port.reads.get_mut().push_back(b'E');
        let mut bus = SerialPortBus::new(port).with_drain_input_after_local_activity(false);

        bus.flush().unwrap();

        assert_eq!(bus.inner_ref().clear_calls.get(), 0);
        assert_eq!(bus.read_byte(Duration::from_millis(1)).unwrap(), Some(b'E'));
    }

    #[test]
    fn host_read_timeout_includes_byte_transmission_allowance() {
        let mut bus = SerialPortBus::new(MockPort::default());
        assert_eq!(bus.read_byte(sdi12_bus::INTER_CHARACTER_MAX).unwrap(), None);
        assert_eq!(
            bus.inner_ref().timeout,
            StdDuration::from_micros(
                sdi12_bus::INTER_CHARACTER_MAX.as_micros() + sdi12_bus::BYTE_TIME_7E1_US
            )
        );
    }

    #[test]
    fn provenance_reports_host_serial_byte_path() {
        assert_eq!(
            SERIALPORT_PROVENANCE.tx_timing,
            sdi12_bus::TxTimingProvenance::PeripheralByte
        );
        assert_eq!(
            SERIALPORT_PROVENANCE.break_detection,
            sdi12_bus::DetectionProvenance::NotSupported
        );
        assert_eq!(
            SERIALPORT_PROVENANCE.echo_handling,
            sdi12_bus::EchoProvenance::Drained
        );
    }

    #[test]
    fn break_control_maps_to_serial_break() {
        let mut bus = SerialPortBus::new(MockPort::default());
        bus.drive_line(LineState::Spacing).unwrap();
        assert!(bus.inner_ref().break_set.get());

        bus.drive_line(LineState::Marking).unwrap();
        assert!(!bus.inner_ref().break_set.get());

        bus.drive_line(LineState::Spacing).unwrap();
        bus.release_line().unwrap();
        assert!(!bus.inner_ref().break_set.get());
    }
}
