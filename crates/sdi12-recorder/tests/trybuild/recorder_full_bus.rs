use sdi12_bus::fake::FakeBus;
use sdi12_recorder::Recorder;
use sdi12_recorder::protocol::Address;

fn main() {
    let mut recorder = Recorder::new(FakeBus::new());
    let _ = recorder.acknowledge(Address::new(b'0').unwrap());
}
