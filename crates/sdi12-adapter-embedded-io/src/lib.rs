//! Byte-stream adapter over [`embedded_io`] traits.
//!
//! This adapter intentionally exposes only byte-oriented capabilities:
//! [`ReadByte`], [`WriteByte`], [`Flush`], and [`SetFrameMode`]. Plain
//! `embedded-io` streams do not provide SDI-12 break generation, break
//! detection, idle timing, line release, or bus-contention reporting, so this
//! adapter does not claim full recorder or responder capability by itself.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

use sdi12_bus::{Duration, ErrorType, Flush, FrameMode, ReadByte, SetFrameMode, WriteByte};

#[derive(Debug, Clone)]
pub struct EmbeddedIoBus<T> {
    inner: T,
    mode: FrameMode,
}

impl<T> EmbeddedIoBus<T> {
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

impl<T> ErrorType for EmbeddedIoBus<T>
where
    T: embedded_io::ErrorType,
{
    type Error = T::Error;
}

impl<T> SetFrameMode for EmbeddedIoBus<T>
where
    T: embedded_io::ErrorType,
{
    fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
        self.mode = mode;
        Ok(())
    }
}

impl<T> ReadByte for EmbeddedIoBus<T>
where
    T: embedded_io::Read,
{
    fn read_byte(&mut self, _timeout: Duration) -> Result<Option<u8>, Self::Error> {
        let mut byte = [0u8; 1];
        match self.inner.read(&mut byte)? {
            0 => Ok(None),
            _ => Ok(Some(byte[0])),
        }
    }
}

impl<T> WriteByte for EmbeddedIoBus<T>
where
    T: embedded_io::Write,
{
    fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
        self.inner.write_all(&[byte])
    }
}

impl<T> Flush for EmbeddedIoBus<T>
where
    T: embedded_io::Write,
{
    fn flush(&mut self) -> Result<(), Self::Error> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_io::{ErrorKind, Read, Write};
    use heapless::Vec;

    #[derive(Debug, Default)]
    struct MemoryStream {
        reads: &'static [u8],
        read_index: usize,
        writes: Vec<u8, 16>,
        flushed: bool,
    }

    impl MemoryStream {
        fn with_reads(reads: &'static [u8]) -> Self {
            Self {
                reads,
                ..Self::default()
            }
        }
    }

    impl embedded_io::ErrorType for MemoryStream {
        type Error = ErrorKind;
    }

    impl Read for MemoryStream {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
            if self.read_index >= self.reads.len() || buf.is_empty() {
                return Ok(0);
            }
            buf[0] = self.reads[self.read_index];
            self.read_index += 1;
            Ok(1)
        }
    }

    impl Write for MemoryStream {
        fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
            if buf.is_empty() {
                return Ok(0);
            }
            self.writes
                .push(buf[0])
                .map_err(|_| ErrorKind::OutOfMemory)?;
            Ok(1)
        }

        fn flush(&mut self) -> Result<(), Self::Error> {
            self.flushed = true;
            Ok(())
        }
    }

    #[test]
    fn reads_and_writes_bytes_over_embedded_io() {
        let inner = MemoryStream::with_reads(b"ab");
        let mut bus = EmbeddedIoBus::new(inner);

        assert_eq!(bus.read_byte(Duration::from_millis(1)).unwrap(), Some(b'a'));
        assert_eq!(bus.read_byte(Duration::from_millis(1)).unwrap(), Some(b'b'));
        assert_eq!(bus.read_byte(Duration::from_millis(1)).unwrap(), None);

        bus.set_frame_mode(FrameMode::PackedAscii7E1Over8N1)
            .unwrap();
        bus.write_byte(b'0').unwrap();
        bus.flush().unwrap();

        let inner = bus.into_inner();
        assert_eq!(inner.writes.as_slice(), b"0");
        assert!(inner.flushed);
    }

    #[test]
    fn stores_requested_frame_mode_without_claiming_hardware_switching() {
        let mut bus = EmbeddedIoBus::new(MemoryStream::default());
        assert_eq!(bus.frame_mode(), FrameMode::Ascii7E1);
        bus.set_frame_mode(FrameMode::Binary8N1).unwrap();
        assert_eq!(bus.frame_mode(), FrameMode::Binary8N1);
    }
}
