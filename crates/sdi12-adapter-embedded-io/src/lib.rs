//! Byte-stream adapter over [`embedded_io`] traits.
//!
//! This adapter intentionally exposes only byte-oriented capabilities:
//! [`ReadByte`], [`WriteByte`], [`Flush`], and [`SetFrameMode`]. Plain
//! `embedded-io` streams do not provide SDI-12 break generation, break
//! detection, idle timing, line release, or bus-contention reporting, so this
//! adapter does not claim full recorder or responder capability by itself.
//! They also do not expose a portable per-read timeout primitive: the
//! [`ReadByte`] and async read implementations accept the bus-trait timeout for
//! API compatibility, but enforcement must come from the wrapped stream or an
//! outer timeout-capable adapter.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

use sdi12_bus::{
    BusProvenance, Duration, EchoProvenance, ErrorType, Flush, FrameMode, ReadByte, SetFrameMode,
    WriteByte,
};

pub const EMBEDDED_IO_PROVENANCE: BusProvenance =
    BusProvenance::byte_stream(EchoProvenance::Unknown);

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

#[cfg(feature = "async")]
impl<T> sdi12_bus::AsyncSetFrameMode for EmbeddedIoBus<T>
where
    T: embedded_io_async::ErrorType,
{
    async fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
        self.mode = mode;
        Ok(())
    }
}

#[cfg(feature = "async")]
impl<T> sdi12_bus::AsyncReadByte for EmbeddedIoBus<T>
where
    T: embedded_io_async::Read,
{
    async fn read_byte(&mut self, _timeout: Duration) -> Result<Option<u8>, Self::Error> {
        let mut byte = [0u8; 1];
        match self.inner.read(&mut byte).await? {
            0 => Ok(None),
            _ => Ok(Some(byte[0])),
        }
    }
}

#[cfg(feature = "async")]
impl<T> sdi12_bus::AsyncWriteByte for EmbeddedIoBus<T>
where
    T: embedded_io_async::Write,
{
    async fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
        self.inner.write_all(&[byte]).await
    }
}

#[cfg(feature = "async")]
impl<T> sdi12_bus::AsyncFlush for EmbeddedIoBus<T>
where
    T: embedded_io_async::Write,
{
    async fn flush(&mut self) -> Result<(), Self::Error> {
        self.inner.flush().await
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

    #[cfg(feature = "async")]
    impl embedded_io_async::Read for MemoryStream {
        async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
            Read::read(self, buf)
        }
    }

    #[cfg(feature = "async")]
    impl embedded_io_async::Write for MemoryStream {
        async fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
            Write::write(self, buf)
        }

        async fn flush(&mut self) -> Result<(), Self::Error> {
            Write::flush(self)
        }
    }

    #[cfg(all(feature = "async", feature = "std"))]
    struct NoopWaker;

    #[cfg(all(feature = "async", feature = "std"))]
    impl std::task::Wake for NoopWaker {
        fn wake(self: std::sync::Arc<Self>) {}
    }

    #[cfg(all(feature = "async", feature = "std"))]
    fn block_on<F>(future: F) -> F::Output
    where
        F: std::future::Future,
    {
        let waker = std::task::Waker::from(std::sync::Arc::new(NoopWaker));
        let mut context = std::task::Context::from_waker(&waker);
        let mut future = std::boxed::Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                std::task::Poll::Ready(output) => return output,
                std::task::Poll::Pending => std::thread::yield_now(),
            }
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

    #[test]
    fn provenance_reports_byte_stream_only_capabilities() {
        assert_eq!(
            EMBEDDED_IO_PROVENANCE.tx_timing,
            sdi12_bus::TxTimingProvenance::PeripheralByte
        );
        assert_eq!(
            EMBEDDED_IO_PROVENANCE.break_detection,
            sdi12_bus::DetectionProvenance::NotSupported
        );
        assert_eq!(
            EMBEDDED_IO_PROVENANCE.echo_handling,
            sdi12_bus::EchoProvenance::Unknown
        );
    }

    #[cfg(all(feature = "async", feature = "std"))]
    #[test]
    fn async_reads_and_writes_bytes_over_embedded_io() {
        let inner = MemoryStream::with_reads(b"ab");
        let mut bus = EmbeddedIoBus::new(inner);

        block_on(async {
            assert_eq!(
                sdi12_bus::AsyncReadByte::read_byte(&mut bus, Duration::from_millis(1))
                    .await
                    .unwrap(),
                Some(b'a')
            );
            assert_eq!(
                sdi12_bus::AsyncReadByte::read_byte(&mut bus, Duration::from_millis(1))
                    .await
                    .unwrap(),
                Some(b'b')
            );
            assert_eq!(
                sdi12_bus::AsyncReadByte::read_byte(&mut bus, Duration::from_millis(1))
                    .await
                    .unwrap(),
                None
            );

            sdi12_bus::AsyncSetFrameMode::set_frame_mode(
                &mut bus,
                FrameMode::PackedAscii7E1Over8N1,
            )
            .await
            .unwrap();
            sdi12_bus::AsyncWriteByte::write_byte(&mut bus, b'0')
                .await
                .unwrap();
            sdi12_bus::AsyncFlush::flush(&mut bus).await.unwrap();
        });

        assert_eq!(bus.frame_mode(), FrameMode::PackedAscii7E1Over8N1);
        let inner = bus.into_inner();
        assert_eq!(inner.writes.as_slice(), b"0");
        assert!(inner.flushed);
    }
}
