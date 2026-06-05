use heapless::{String, Vec};
use sdi12::{
    Recorder,
    bus::fake::FakeBus,
    protocol::{Address, AsciiValue, MeasurementKind, ValuesFieldLimit},
};

fn main() {
    let address = Address::zero();
    let mut bus = FakeBus::new();
    bus.push_bytes(b"0000002\r\n");

    let first = [AsciiValue::new("+1.23").unwrap()];
    let second = [AsciiValue::new("+4.56").unwrap()];
    let mut line: String<96> = String::new();
    sdi12::protocol::write_data_response_limited(
        address,
        &first,
        true,
        ValuesFieldLimit::Large,
        &mut line,
    )
    .unwrap();
    bus.push_bytes(line.as_bytes());
    line.clear();
    sdi12::protocol::write_data_response_limited(
        address,
        &second,
        true,
        ValuesFieldLimit::Large,
        &mut line,
    )
    .unwrap();
    bus.push_bytes(line.as_bytes());

    let mut recorder = Recorder::new(bus);
    let mut buf: Vec<u8, 96> = Vec::new();
    let data = recorder
        .collect_ascii::<4, 4, 96>(address, MeasurementKind::HighVolumeAscii, &mut buf)
        .unwrap();

    assert_eq!(data.values.len(), 2);
    assert_eq!(data.values[0].as_str(), "+1.23");
    assert_eq!(data.values[1].as_str(), "+4.56");
}
