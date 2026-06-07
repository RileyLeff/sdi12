use sdi12_core::{Address, MeasurementKind};
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{Fault, FaultPlan, SemanticFault, SemanticTraceEvent, SimError, Simulation, Trace};

#[test]
fn public_api_identifies_multiple_sensors() {
    let zero = Address::zero();
    let one = Address::new(b'1').unwrap();
    let mut first_buf = heapless::Vec::<u8, 64>::new();
    let mut second_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(zero))
        .sensor(StaticSensor::minimal(one))
        .trace(Trace::in_memory())
        .build();

    let vendors: Result<(String, String), SimError> = sim.run(async |recorder| {
        let first = recorder.identify(zero, &mut first_buf).await?;
        let first_vendor = first.vendor.to_owned();
        let second = recorder.identify(one, &mut second_buf).await?;
        Ok::<_, SimError>((first_vendor, second.vendor.to_owned()))
    });

    assert_eq!(
        vendors.unwrap(),
        ("SDI12SIM".to_owned(), "SDI12SIM".to_owned())
    );
}

#[test]
fn public_api_collects_immediate_measurement() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+1.23", "-4"])
        .unwrap();
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let collected: Result<(u16, Vec<String>), SimError> = sim.run(async |recorder| {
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
        let values = data
            .values
            .iter()
            .map(|value| value.as_str().to_owned())
            .collect();
        Ok::<_, SimError>((data.fragments, values))
    });

    assert_eq!(
        collected.unwrap(),
        (1, vec!["+1.23".to_owned(), "-4".to_owned()])
    );
}

#[test]
fn public_api_collects_delayed_measurement_after_service_request() {
    let address = Address::zero();
    let sensor = StaticSensor::minimal(address)
        .with_ascii_values(["+9.99"])
        .unwrap()
        .with_measurement_delay(1);
    let mut buf = heapless::Vec::<u8, 96>::new();
    let mut sim = Simulation::builder()
        .sensor(sensor)
        .trace(Trace::in_memory())
        .build();

    let collected: Result<(u16, Vec<String>), SimError> = sim.run(async |recorder| {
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
        let values = data
            .values
            .iter()
            .map(|value| value.as_str().to_owned())
            .collect();
        Ok::<_, SimError>((data.fragments, values))
    });

    assert_eq!(collected.unwrap(), (1, vec!["+9.99".to_owned()]));
}

#[test]
fn public_api_records_deterministic_faults() {
    let address = Address::zero();
    let mut ident_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::new().on_byte_from(1, 3, Fault::ParityError))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut ident_buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(vendor.unwrap(), "SDI12SIM");
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, 3, SemanticFault::ParityError)
    )));
}
