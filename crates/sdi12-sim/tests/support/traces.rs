use sdi12_sim::{Trace, TraceEvent};

pub fn semantic_json_identify_projection() -> sdi12_sim::TraceProjection {
    let address = sdi12_core::Address::zero();
    let mut buf = heapless::Vec::<u8, 64>::new();
    let mut sim = sdi12_sim::Simulation::builder()
        .sensor(sdi12_sim::scaffold::StaticSensor::minimal(address))
        .trace(Trace::in_memory())
        .build();

    let _: Result<String, sdi12_sim::SimError> = sim.run(async |recorder| {
        let identification = recorder.identify(address, &mut buf).await?;
        Ok::<_, sdi12_sim::SimError>(identification.vendor.to_owned())
    });

    sim.trace().semantic()
}

pub fn count_breaks_from(trace: &Trace, endpoint: usize) -> usize {
    trace
        .events()
        .iter()
        .filter(
            |event| matches!(event, TraceEvent::BreakDelivered { from, .. } if *from == endpoint),
        )
        .count()
}
