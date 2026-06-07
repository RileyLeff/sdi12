use sdi12_core::{Address, MeasurementKind};
use sdi12_sim::scaffold::{MemoryLogger, StaticSensor};
use sdi12_sim::{SimError, Simulation, Trace};

fn main() -> Result<(), SimError> {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+1.23", "+4.56"])
        .unwrap();
    let mut logger = MemoryLogger::new();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    sim.run(async |recorder| {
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
        logger.record_ascii(
            address,
            data.values.iter().map(|value| value.as_str().to_owned()),
        );
        Ok::<_, SimError>(())
    })?;

    assert_eq!(logger.observations().len(), 1);
    assert_eq!(
        logger.observations()[0].values,
        vec!["+1.23".to_owned(), "+4.56".to_owned()]
    );
    Ok(())
}
