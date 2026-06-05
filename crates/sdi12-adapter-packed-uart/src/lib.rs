//! Packed-UART adapter for carrying SDI-12 7E1 ASCII over raw 8N1 byte
//! transports.
//!
//! Some UART peripherals are easier to operate as 8N1 than true 7E1. This
//! wrapper stores the SDI-12 even parity bit in bit 7 for normal ASCII traffic
//! and switches to raw 8N1 pass-through for high-volume binary traffic. The
//! wrapped transport is placed in [`FrameMode::PackedAscii7E1Over8N1`] for ASCII
//! traffic and [`FrameMode::Binary8N1`] for high-volume binary traffic.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

use sdi12_bus::{
    Delay, DetectBreak, DetectIdle, DriveLine, Duration, ErrorType, Flush, FrameMode, LineState,
    MonotonicClock, ReadByte, ReleaseLine, SetFrameMode, WaitForEvent, WriteByte,
};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Error<E> {
    Bus(E),
    Protocol(sdi12_core::Error),
}

impl<E> From<sdi12_core::Error> for Error<E> {
    fn from(value: sdi12_core::Error) -> Self {
        Self::Protocol(value)
    }
}

#[derive(Debug, Clone)]
pub struct PackedUartBus<T> {
    inner: T,
    mode: FrameMode,
}

impl<T> PackedUartBus<T> {
    pub const fn new(inner: T) -> Self {
        Self {
            inner,
            mode: FrameMode::Ascii7E1,
        }
    }

    pub fn into_inner(self) -> T {
        self.inner
    }

    pub fn inner_mut(&mut self) -> &mut T {
        &mut self.inner
    }

    pub const fn frame_mode(&self) -> FrameMode {
        self.mode
    }
}

impl<T> ErrorType for PackedUartBus<T>
where
    T: ErrorType,
{
    type Error = Error<T::Error>;
}

impl<T> SetFrameMode for PackedUartBus<T>
where
    T: ErrorType + SetFrameMode,
{
    fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
        self.mode = mode;
        let inner_mode = match mode {
            FrameMode::Ascii7E1 | FrameMode::PackedAscii7E1Over8N1 => {
                FrameMode::PackedAscii7E1Over8N1
            }
            FrameMode::Binary8N1 => FrameMode::Binary8N1,
        };
        self.inner.set_frame_mode(inner_mode).map_err(Error::Bus)
    }
}

impl<T> WriteByte for PackedUartBus<T>
where
    T: ErrorType + WriteByte,
{
    fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
        let raw = match self.mode {
            FrameMode::Ascii7E1 | FrameMode::PackedAscii7E1Over8N1 => {
                sdi12_core::pack_7e1_as_8n1(byte)?
            }
            FrameMode::Binary8N1 => byte,
        };
        self.inner.write_byte(raw).map_err(Error::Bus)
    }
}

impl<T> ReadByte for PackedUartBus<T>
where
    T: ErrorType + ReadByte,
{
    fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
        let Some(raw) = self.inner.read_byte(timeout).map_err(Error::Bus)? else {
            return Ok(None);
        };
        let byte = match self.mode {
            FrameMode::Ascii7E1 | FrameMode::PackedAscii7E1Over8N1 => {
                sdi12_core::unpack_7e1_from_8n1(raw)?
            }
            FrameMode::Binary8N1 => raw,
        };
        Ok(Some(byte))
    }
}

impl<T> DriveLine for PackedUartBus<T>
where
    T: ErrorType + DriveLine,
{
    fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
        self.inner.drive_line(state).map_err(Error::Bus)
    }
}

impl<T> ReleaseLine for PackedUartBus<T>
where
    T: ErrorType + ReleaseLine,
{
    fn release_line(&mut self) -> Result<(), Self::Error> {
        self.inner.release_line().map_err(Error::Bus)
    }
}

impl<T> Delay for PackedUartBus<T>
where
    T: ErrorType + Delay,
{
    fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
        self.inner.delay(duration).map_err(Error::Bus)
    }
}

impl<T> Flush for PackedUartBus<T>
where
    T: ErrorType + Flush,
{
    fn flush(&mut self) -> Result<(), Self::Error> {
        self.inner.flush().map_err(Error::Bus)
    }
}

impl<T> WaitForEvent for PackedUartBus<T>
where
    T: ErrorType + WaitForEvent,
{
    fn wait_for_event(&mut self, timeout: Duration) -> Result<sdi12_bus::BusEvent, Self::Error> {
        self.inner.wait_for_event(timeout).map_err(Error::Bus)
    }
}

impl<T> DetectBreak for PackedUartBus<T>
where
    T: ErrorType + DetectBreak,
{
    fn wait_for_break(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
        self.inner.wait_for_break(timeout).map_err(Error::Bus)
    }
}

impl<T> DetectIdle for PackedUartBus<T>
where
    T: ErrorType + DetectIdle,
{
    fn wait_for_idle(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
        self.inner.wait_for_idle(timeout).map_err(Error::Bus)
    }
}

impl<T> MonotonicClock for PackedUartBus<T>
where
    T: ErrorType + MonotonicClock,
{
    fn now(&mut self) -> Result<Duration, Self::Error> {
        self.inner.now().map_err(Error::Bus)
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use sdi12_bus::BlockingBus;
    use sdi12_bus::fake::FakeBus;

    #[test]
    fn packs_ascii_writes_into_raw_8n1_bytes() {
        let inner = FakeBus::new();
        let mut bus = PackedUartBus::new(inner);
        bus.write_all(FrameMode::Ascii7E1, b"10").unwrap();
        let inner = bus.into_inner();
        assert_eq!(
            inner.current_frame_mode(),
            Some(FrameMode::PackedAscii7E1Over8N1)
        );
        assert_eq!(
            inner.written_bytes().as_slice(),
            &[
                sdi12_core::pack_7e1_as_8n1(b'1').unwrap(),
                sdi12_core::pack_7e1_as_8n1(b'0').unwrap(),
            ]
        );
    }

    #[test]
    fn unpacks_ascii_reads_and_passes_binary_through() {
        let mut inner = FakeBus::new();
        inner.push_bytes(&[sdi12_core::pack_7e1_as_8n1(b'1').unwrap()]);
        let mut bus = PackedUartBus::new(inner);
        bus.set_frame_mode(FrameMode::Ascii7E1).unwrap();
        assert_eq!(bus.read_byte(Duration::from_millis(1)).unwrap(), Some(b'1'));

        bus.inner_mut().push_bytes(&[0xff]);
        bus.set_frame_mode(FrameMode::Binary8N1).unwrap();
        assert_eq!(bus.read_byte(Duration::from_millis(1)).unwrap(), Some(0xff));
    }

    #[test]
    fn accepts_packed_ascii_frame_mode_directly() {
        let inner = FakeBus::new();
        let mut bus = PackedUartBus::new(inner);
        bus.write_all(FrameMode::PackedAscii7E1Over8N1, b"A")
            .unwrap();
        let inner = bus.into_inner();
        assert_eq!(
            inner.current_frame_mode(),
            Some(FrameMode::PackedAscii7E1Over8N1)
        );
        assert_eq!(
            inner.written_bytes().as_slice(),
            &[sdi12_core::pack_7e1_as_8n1(b'A').unwrap()]
        );
    }
}
