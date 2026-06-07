mod support;

use sdi12_core::Address;
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{SimError, Simulation, Trace};

use support::assertions::{assert_recorder_command_bytes, count_endpoint_response_lines};
use support::sensors::IndexedContinuousSensor;

#[test]
fn spec_4_4_8_1_continuous_reads_are_direct_data_responses_without_status_or_service_request() {
    let address = Address::zero();
    let mut plain_buf = heapless::Vec::<u8, 96>::new();
    let mut crc_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(IndexedContinuousSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(Vec<String>, Vec<String>), SimError> = sim.run(async |recorder| {
        let plain = recorder
            .continuous::<4, 96>(address, 0, false, &mut plain_buf)
            .await?;
        let crc = recorder
            .continuous::<4, 96>(address, 0, true, &mut crc_buf)
            .await?;
        Ok::<_, SimError>((
            plain
                .values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
            crc.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        ))
    });

    let (plain, crc) = report.unwrap();
    assert_eq!(plain, vec!["+0.0".to_owned()]);
    assert_eq!(crc, plain);
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0R0!");
    assert_recorder_command_bytes(&trace, b"0RC0!");
    assert_eq!(count_endpoint_response_lines(&trace, 1, b"0"), 0);
}

#[test]
fn spec_4_4_8_1_continuous_indexes_are_independent() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(IndexedContinuousSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .continuous::<4, 96>(address, 5, false, &mut buf)
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(values.unwrap(), vec!["+5.5".to_owned()]);
    assert_recorder_command_bytes(&sim.trace(), b"0R5!");
}

#[test]
fn spec_4_4_8_1_r9_and_rc9_are_direct_indexed_data_responses() {
    let address = Address::zero();
    let mut plain_buf = heapless::Vec::<u8, 96>::new();
    let mut crc_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(IndexedContinuousSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(Vec<String>, Vec<String>), SimError> = sim.run(async |recorder| {
        let plain = recorder
            .continuous::<4, 96>(address, 9, false, &mut plain_buf)
            .await?;
        let crc = recorder
            .continuous::<4, 96>(address, 9, true, &mut crc_buf)
            .await?;
        Ok::<_, SimError>((
            plain
                .values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
            crc.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        ))
    });

    let (plain, crc) = report.unwrap();
    assert_eq!(plain, vec!["+9.9".to_owned()]);
    assert_eq!(crc, plain);
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0R9!");
    assert_recorder_command_bytes(&trace, b"0RC9!");
    assert_eq!(count_endpoint_response_lines(&trace, 1, b"0"), 0);
}

#[test]
fn spec_4_4_8_1_unsupported_continuous_plain_and_crc_return_zero_values() {
    let address = Address::zero();
    let mut plain_buf = heapless::Vec::<u8, 96>::new();
    let mut crc_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let report: Result<(usize, Option<u16>, usize, Option<u16>), SimError> =
        sim.run(async |recorder| {
            let plain = recorder
                .continuous::<4, 96>(address, 0, false, &mut plain_buf)
                .await?;
            let crc = recorder
                .continuous::<4, 96>(address, 0, true, &mut crc_buf)
                .await?;
            Ok::<_, SimError>((plain.values.len(), plain.crc, crc.values.len(), crc.crc))
        });

    let (plain_len, plain_crc, crc_len, crc_crc) = report.unwrap();
    assert_eq!(plain_len, 0);
    assert_eq!(plain_crc, None);
    assert_eq!(crc_len, 0);
    assert!(crc_crc.is_some());
}
