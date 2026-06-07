use sdi12_core::Address;
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{Fault, FaultPlan, SemanticFault, SemanticTraceEvent, SimError, Simulation, Trace};

fn main() -> Result<(), SimError> {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::new().on_byte_value_from(1, b'\n', Fault::DelayByte { micros: 100 }))
        .trace(Trace::in_memory())
        .build();

    let vendor: String = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    })?;

    assert_eq!(vendor, "SDI12SIM");
    assert!(sim.trace().semantic().events.iter().any(|event| matches!(
        event,
        SemanticTraceEvent::Fault(1, _, SemanticFault::DelayByte(100))
    )));
    Ok(())
}
