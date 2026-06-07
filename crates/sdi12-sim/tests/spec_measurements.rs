mod support;

use sdi12_core::{Address, MeasurementKind};
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{SimError, Simulation, Trace};

use support::assertions::assert_recorder_command_bytes;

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
