use heapless::Vec;
use sdi12_bringup::{NoopObserver, RecorderSmokeOptions, run_recorder_smoke};
use sdi12_bus::fake::FakeBus;
use sdi12_core::{Address, AsciiValue, MeasurementKind, ValuesFieldLimit};
use sdi12_recorder::Recorder;

fn main() {
    let address = Address::zero();
    let mut bus = FakeBus::new();

    let mut line: heapless::String<64> = heapless::String::new();
    sdi12_core::write_ack_response(address, &mut line).unwrap();
    bus.push_bytes(line.as_bytes());

    line.clear();
    sdi12_core::write_identification_response(
        address,
        sdi12_core::Version::new(1, 4),
        "RUSTSDI ",
        "BRING1",
        "001",
        "HIL",
        &mut line,
    )
    .unwrap();
    bus.push_bytes(line.as_bytes());

    line.clear();
    sdi12_core::write_measurement_status_response(
        address,
        0,
        1,
        MeasurementKind::Measurement {
            index: 0,
            crc: false,
        }
        .count_width(),
        &mut line,
    )
    .unwrap();
    bus.push_bytes(line.as_bytes());

    line.clear();
    let value = [AsciiValue::new("+12.3").unwrap()];
    sdi12_core::write_data_response_limited(
        address,
        &value,
        false,
        ValuesFieldLimit::Standard,
        &mut line,
    )
    .unwrap();
    bus.push_bytes(line.as_bytes());

    let mut recorder = Recorder::new(bus);
    let mut buf: Vec<u8, 96> = Vec::new();
    let mut observer = NoopObserver;
    let summary = run_recorder_smoke(
        &mut recorder,
        RecorderSmokeOptions::minimal(address),
        &mut buf,
        &mut observer,
    )
    .unwrap();

    assert_eq!(summary.succeeded, 3);
}
