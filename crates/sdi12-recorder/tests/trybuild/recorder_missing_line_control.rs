use core::convert::Infallible;
use sdi12_bus::{Duration, ErrorType, Flush, FrameMode, ReadByte, SetFrameMode, WriteByte};
use sdi12_recorder::Recorder;
use sdi12_recorder::protocol::Address;

struct ByteOnly;

impl ErrorType for ByteOnly {
    type Error = Infallible;
}

impl SetFrameMode for ByteOnly {
    fn set_frame_mode(&mut self, _mode: FrameMode) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl ReadByte for ByteOnly {
    fn read_byte(&mut self, _timeout: Duration) -> Result<Option<u8>, Self::Error> {
        Ok(None)
    }
}

impl WriteByte for ByteOnly {
    fn write_byte(&mut self, _byte: u8) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl Flush for ByteOnly {
    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn main() {
    let mut recorder = Recorder::new(ByteOnly);
    let _ = recorder.acknowledge(Address::new(b'0').unwrap());
}
