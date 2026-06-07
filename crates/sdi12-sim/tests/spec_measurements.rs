mod support;

use sdi12_core::{Address, MeasurementKind};
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{SimError, Simulation, Trace};

use support::assertions::{assert_no_break_between_recorder_bytes, assert_recorder_command_bytes};
use support::sensors::FragmentingMeasurementSensor;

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
