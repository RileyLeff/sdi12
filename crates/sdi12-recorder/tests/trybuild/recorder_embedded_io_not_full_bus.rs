use embedded_io::{ErrorKind, ErrorType as EmbeddedErrorType, Read, Write};
use sdi12_adapter_embedded_io::EmbeddedIoBus;
use sdi12_recorder::Recorder;
use sdi12_recorder::protocol::Address;

struct ByteStream;

impl EmbeddedErrorType for ByteStream {
    type Error = ErrorKind;
}

impl Read for ByteStream {
    fn read(&mut self, _buf: &mut [u8]) -> Result<usize, Self::Error> {
        Ok(0)
    }
}

impl Write for ByteStream {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn main() {
    let bus = EmbeddedIoBus::new(ByteStream);
    let mut recorder = Recorder::new(bus);
    let _ = recorder.acknowledge(Address::new(b'0').unwrap());
}
