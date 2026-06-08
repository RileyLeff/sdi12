use heapless::Vec;
use sdi12_bringup::{
    RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY, RECORDER_SMOKE_STEP_ORDER, RecorderSmokeEvent,
    RecorderSmokeLog, RecorderSmokeOptions, RecorderSmokeStep, run_recorder_smoke,
};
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
    let mut log = RecorderSmokeLog::<16>::new();
    let options = RecorderSmokeOptions::minimal(address);
    let mut command_sequence = heapless::String::<RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY>::new();

    assert_eq!(options.attempted_steps(), 3);
    assert_eq!(
        RECORDER_SMOKE_STEP_ORDER
            .iter()
            .filter(|step| options.step_enabled(**step))
            .count(),
        usize::from(options.attempted_steps())
    );
    options
        .write_command_sequence(&mut command_sequence)
        .unwrap();
    assert_eq!(command_sequence.as_str(), "0!, 0I!, 0M!, 0D0!");
    let summary = run_recorder_smoke(&mut recorder, options, &mut buf, &mut log).unwrap();

    assert_eq!(summary.succeeded, 3);
    assert_eq!(log.dropped(), 0);
    assert!(log.events().contains(&RecorderSmokeEvent::StepSkipped {
        step: RecorderSmokeStep::AddressQuery,
        reason: sdi12_bringup::SmokeSkipReason::Disabled,
    }));
    assert!(
        log.events()
            .contains(&RecorderSmokeEvent::Acknowledged { address })
    );
}
