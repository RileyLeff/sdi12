mod support;

use sdi12_core::Address;
use sdi12_sim::{Fault, FaultPlan, SemanticFault, SemanticTraceEvent, SimError, Simulation, Trace};

use support::assertions::{
    assert_endpoint_silent, assert_recorder_command_bytes, bytes_from_endpoint,
    count_endpoint_byte_sequence,
};
use support::sensors::{ExtendedTextSensor, ReservedExtendedSensor};

#[test]
fn spec_4_4_13_1_transparent_extended_text_reads_until_etx() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 160>::new();
    let mut sim = Simulation::builder()
        .sensor(ExtendedTextSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let lines: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let response = recorder
            .transparent_extended_text::<4, 160>(b"0XHELP!", &mut buf)
            .await?;
        Ok::<_, SimError>(
            response
                .lines
                .iter()
                .map(|line| (*line).to_owned())
                .collect(),
        )
    });

    assert_eq!(
        lines.unwrap(),
        vec![
            "first line".to_owned(),
            "second line".to_owned(),
            "third and final line".to_owned()
        ]
    );
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0XHELP!");
    let sensor_bytes = bytes_from_endpoint(&trace, 1);
    assert!(sensor_bytes.contains(&sdi12_core::STX));
    assert!(sensor_bytes.contains(&sdi12_core::ETX));
}

#[test]
fn spec_4_4_13_reserved_letter_commands_are_strict_by_default() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(ExtendedTextSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        recorder.transparent_command(b"0MEASURE!", &mut buf).await?;
        Ok::<_, SimError>(())
    });

    assert!(matches!(result, Err(SimError::RecorderNoResponse)));
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0MEASURE!");
    assert_endpoint_silent(&trace, 1);
}

#[test]
fn spec_4_4_13_reserved_letter_handler_opt_in_routes_manufacturer_command() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(ReservedExtendedSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let response: Result<String, SimError> = sim.run(async |recorder| {
        recorder.transparent_command(b"0MEASURE!", &mut buf).await?;
        Ok::<_, SimError>(String::from_utf8_lossy(&buf).to_string())
    });

    assert_eq!(response.unwrap(), "0OK\r\n");
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0MEASURE!");
    assert_eq!(bytes_from_endpoint(&trace, 1), b"0OK\r\n");
}

#[test]
fn spec_4_4_13_missing_etx_interline_timeout_retries_extended_text() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 160>::new();
    let mut sim = Simulation::builder()
        .sensor(ExtendedTextSensor::new(address))
        .faults(FaultPlan::new().on_byte_value_from(1, sdi12_core::ETX, Fault::DropByte))
        .trace(Trace::in_memory())
        .build();

    let lines: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let response = recorder
            .transparent_extended_text::<4, 160>(b"0XHELP!", &mut buf)
            .await?;
        Ok::<_, SimError>(
            response
                .lines
                .iter()
                .map(|line| (*line).to_owned())
                .collect(),
        )
    });

    assert_eq!(
        lines.unwrap(),
        vec![
            "first line".to_owned(),
            "second line".to_owned(),
            "third and final line".to_owned()
        ]
    );
    let trace = sim.trace();
    assert!(count_endpoint_byte_sequence(&trace, 0, b"0XHELP!") >= 2);
    assert!(trace.semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::DropByte)
    )));
}
