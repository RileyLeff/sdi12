mod support;

use sdi12_core::{Address, MeasurementKind};
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{SimError, Simulation, Trace};

use support::assertions::{
    assert_no_break_between_recorder_bytes, assert_recorder_command_bytes, bytes_from_endpoint,
};
use support::sensors::{
    EmptyDataAfterStatusSensor, FragmentingMeasurementSensor, UnderDeliveringMeasurementSensor,
};
use support::traces::assert_recorder_break_between_command_starts;

#[test]
fn spec_4_4_5_immediate_measurement_collects_d0_inside_no_break_window() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+1.23", "-4"])
        .unwrap();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(values.unwrap(), vec!["+1.23".to_owned(), "-4".to_owned()]);
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0M!");
    assert_recorder_command_bytes(&trace, b"0D0!");
    assert_no_break_between_recorder_bytes(&trace, b'M', b'D');
}

#[test]
fn spec_4_4_8_fragmented_ordinary_data_preserves_order_across_d_commands() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(FragmentingMeasurementSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let collected: Result<(u16, Vec<String>), SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 1, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>((
            data.fragments,
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        ))
    });

    assert_eq!(
        collected.unwrap(),
        (
            3,
            vec!["+1.11".to_owned(), "+2.22".to_owned(), "+3.33".to_owned()]
        )
    );
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0D0!");
    assert_recorder_command_bytes(&trace, b"0D1!");
    assert_recorder_command_bytes(&trace, b"0D2!");
    assert_recorder_break_between_command_starts(&trace, b"0D0!", b"0D1!");
}

#[test]
fn spec_4_4_11_verification_returns_diagnostic_data_through_real_responder() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+9.9"])
        .unwrap();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(address, MeasurementKind::Verification, &mut buf)
            .await?;
        Ok::<_, SimError>(
            data.values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect(),
        )
    });

    assert_eq!(values.unwrap(), vec!["+9.9".to_owned()]);
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0V!");
    assert_recorder_command_bytes(&trace, b"0D0!");
}

#[test]
fn spec_4_4_5_base_zero_count_is_invalid_but_additional_zero_count_is_valid() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut base_sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let base: Result<(), SimError> = base_sim.run(async |recorder| {
        recorder
            .start_measurement(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(())
    });
    assert!(matches!(base, Err(SimError::SensorProtocol(_))));

    buf.clear();
    let repeat_after_sensor_error: Result<(), SimError> = base_sim.run(async |recorder| {
        recorder.identify(address, &mut buf).await?;
        Ok::<_, SimError>(())
    });
    assert!(matches!(
        repeat_after_sensor_error,
        Err(SimError::SensorProtocol(_))
    ));

    buf.clear();
    let mut additional_sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();
    let additional = additional_sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 1,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>((data.fragments, data.values.len()))
    });
    assert_eq!(additional.unwrap(), (0, 0));
    assert_recorder_command_bytes(&additional_sim.trace(), b"0M1!");
}

#[test]
fn spec_4_4_5_additional_m9_and_mc9_collect_supported_data() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+9.9"])
        .unwrap();
    let mut plain_buf = heapless::Vec::<u8, 96>::new();
    let mut crc_buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let report: Result<(Vec<String>, Vec<String>), SimError> = sim.run(async |recorder| {
        let plain = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 9,
                    crc: false,
                },
                &mut plain_buf,
            )
            .await?;
        let crc = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 9,
                    crc: true,
                },
                &mut crc_buf,
            )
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
    assert_recorder_command_bytes(&trace, b"0M9!");
    assert_recorder_command_bytes(&trace, b"0MC9!");
}

#[test]
fn spec_4_4_12_crc_abort_response_is_measurement_aborted_not_crc_failure() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(EmptyDataAfterStatusSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: true,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(matches!(result, Err(SimError::RecorderMeasurementAborted)));
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0MC!");
    assert_recorder_command_bytes(&trace, b"0D0!");
    assert!(
        bytes_from_endpoint(&trace, 1)
            .split(|byte| *byte == b'\n')
            .any(|line| {
                line.len() == 5
                    && line[0] == address.as_byte()
                    && line[1..4].iter().all(|byte| (0x40..=0x7f).contains(byte))
                    && line[4] == b'\r'
            })
    );
}

#[test]
fn spec_7_2_sensor_under_delivery_empty_fragment_is_terminal_abort_not_simulator_stall() {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(UnderDeliveringMeasurementSensor::new(address))
        .trace(Trace::in_memory())
        .build();

    let result: Result<(), SimError> = sim.run(async |recorder| {
        recorder
            .collect_ascii::<4, 1, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: false,
                },
                &mut buf,
            )
            .await?;
        Ok::<_, SimError>(())
    });

    assert!(
        matches!(result, Err(SimError::RecorderMeasurementAborted)),
        "{result:?}\n{}",
        sim.trace().pretty()
    );
    let trace = sim.trace();
    assert_recorder_command_bytes(&trace, b"0D0!");
    assert_recorder_command_bytes(&trace, b"0D1!");
}
