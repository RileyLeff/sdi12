mod support;

use sdi12_core::Address;
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{Fault, FaultPlan, SemanticFault, SemanticTraceEvent, SimError, Simulation, Trace};

fn run_seeded_delay_fault_projection() -> sdi12_sim::TraceProjection {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .faults(FaultPlan::seeded_from(
            1,
            0x0005_D112,
            4,
            32,
            Fault::DelayByte { micros: 100 },
        ))
        .trace(Trace::in_memory())
        .build();

    let vendor: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });
    assert_eq!(vendor.unwrap(), "SDI12SIM");

    let projection = sim.trace().semantic();
    assert!(
        projection.events.iter().any(|event| matches!(
            event,
            SemanticTraceEvent::Fault(1, _, SemanticFault::DelayByte(100))
        )),
        "seeded delay fault should fire in representative identify simulation\n{}",
        sim.trace().pretty()
    );
    projection
}

#[test]
fn seeded_fault_plan_is_stable_and_fires_in_representative_simulation() {
    let plan = FaultPlan::seeded_from(1, 0x0005_D112, 4, 32, Fault::DelayByte { micros: 100 });
    let ordinals: Vec<u64> = plan
        .scheduled()
        .iter()
        .map(|scheduled| scheduled.ordinal.unwrap())
        .collect();
    assert_eq!(ordinals, vec![2, 6, 10, 28]);

    let first = run_seeded_delay_fault_projection();
    let second = run_seeded_delay_fault_projection();
    assert_eq!(first, second);
}
