mod support;

use sdi12_core::{Address, MeasurementKind};
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{Fault, FaultPlan, SemanticFault, SemanticTraceEvent, SimError, Simulation, Trace};

#[test]
fn spec_4_4_12_crc_measurement_returns_same_values_as_non_crc_variant() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+3.14", "+2.718"])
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
                    index: 0,
                    crc: false,
                },
                &mut plain_buf,
            )
            .await?;
        let crc = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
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
    assert_eq!(plain, vec!["+3.14".to_owned(), "+2.718".to_owned()]);
    assert_eq!(crc, plain);
}

#[test]
fn spec_4_4_12_crc_corruption_retries_through_real_recorder_path() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+1.23"])
        .unwrap();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .faults(FaultPlan::new().on_byte_value_from(1, b'+', Fault::ReplaceByte { byte: b'-' }))
        .trace(Trace::in_memory())
        .build();

    let values: Result<Vec<String>, SimError> = sim.run(async |recorder| {
        let data = recorder
            .collect_ascii::<4, 4, 96>(
                address,
                MeasurementKind::Measurement {
                    index: 0,
                    crc: true,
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

    assert_eq!(values.unwrap(), vec!["+1.23".to_owned()]);
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::ReplaceByte(b'-'))
    )));
}
