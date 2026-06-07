mod support;

use sdi12_core::Address;
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{SimError, Simulation, Trace};

use support::assertions::{assert_endpoint_read_byte, assert_endpoint_silent};
use support::sensors::RefusingAddressSensor;

#[test]
fn spec_4_4_3_non_addressed_sensor_hears_command_but_remains_silent() {
    let zero = Address::zero();
    let one = Address::new(b'1').unwrap();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(zero))
        .sensor(StaticSensor::minimal(one))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(zero, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    assert_eq!(vendor.unwrap(), "SDI12SIM");
    let trace = sim.trace();
    assert_endpoint_read_byte(&trace, 2, b'0');
    assert_endpoint_silent(&trace, 2);
}

#[test]
fn spec_4_4_4_change_address_refusal_keeps_old_address_reachable() {
    let old = Address::zero();
    let requested = Address::new(b'1').unwrap();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(RefusingAddressSensor::new(old))
        .trace(Trace::in_memory())
        .build();

    let changed: Result<Address, SimError> = sim.run(async |recorder| {
        Ok::<_, SimError>(recorder.change_address(old, requested, &mut buf).await?)
    });
    assert_eq!(changed.unwrap(), old);

    buf.clear();
    let old_vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(old, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });
    assert_eq!(old_vendor.unwrap(), "ADDRREFU");

    buf.clear();
    let requested_vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(requested, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });
    assert!(matches!(
        requested_vendor,
        Err(SimError::RecorderNoResponse)
    ));
}

#[test]
fn spec_4_3_extended_addresses_work_in_real_recorder_responder_conversations() {
    let upper = Address::new(b'A').unwrap();
    let lower = Address::new(b'a').unwrap();
    let mut upper_buf = heapless::Vec::<u8, 64>::new();
    let mut lower_buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(upper))
        .sensor(StaticSensor::minimal(lower))
        .trace(Trace::in_memory())
        .build();

    let vendors: Result<(String, String), SimError> = sim.run(async |recorder| {
        let upper = recorder.identify(upper, &mut upper_buf).await?;
        let lower = recorder.identify(lower, &mut lower_buf).await?;
        Ok::<_, SimError>((upper.vendor.to_owned(), lower.vendor.to_owned()))
    });

    assert_eq!(
        vendors.unwrap(),
        ("SDI12SIM".to_owned(), "SDI12SIM".to_owned())
    );
}
