use sdi12_core::Address;
use sdi12_sim::scaffold::StaticSensor;
use sdi12_sim::{SimError, Simulation, Trace, TraceProjection};

fn identify_projection() -> TraceProjection {
    let address = Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = Simulation::builder()
        .sensor(StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let _: Result<String, SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut buf).await?;
        Ok::<_, SimError>(identification.vendor.to_owned())
    });

    sim.trace().semantic()
}

fn main() {
    let projection = identify_projection();
    let repeated = identify_projection();

    assert_eq!(projection, repeated);
    assert_eq!(projection.format_version(), 1);
}
