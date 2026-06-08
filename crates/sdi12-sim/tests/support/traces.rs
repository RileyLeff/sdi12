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

pub fn find_service_request_lf_index_where(
    trace: &Trace,
    endpoint: usize,
    address: sdi12_core::Address,
    accepts_time: impl Fn(sdi12_bus::Duration) -> bool,
) -> Option<usize> {
    let events = trace.events();
    events.iter().enumerate().find_map(|(index, event)| {
        if index < 2 {
            return None;
        }
        let TraceEvent::ByteCompleted {
            at,
            from,
            byte: b'\n',
            ..
        } = event
        else {
            return None;
        };
        if *from != endpoint {
            return None;
        }
        let mut previous_sensor_bytes =
            events[..index]
                .iter()
                .rev()
                .filter_map(|event| match event {
                    TraceEvent::ByteCompleted { from, byte, .. } if *from == endpoint => {
                        Some(*byte)
                    }
                    _ => None,
                });
        let previous_cr = previous_sensor_bytes.next() == Some(b'\r');
        let previous_address = previous_sensor_bytes.next() == Some(address.as_byte());
        (previous_address && previous_cr && accepts_time(*at)).then_some(index)
    })
}

pub fn service_request_lf_index_where(
    trace: &Trace,
    endpoint: usize,
    address: sdi12_core::Address,
    accepts_time: impl Fn(sdi12_bus::Duration) -> bool,
    message: &str,
) -> usize {
    find_service_request_lf_index_where(trace, endpoint, address, accepts_time)
        .unwrap_or_else(|| panic!("{message}\n{}", trace.pretty()))
}

pub fn recorder_command_start_indices(trace: &Trace, command: &[u8]) -> std::vec::Vec<usize> {
    let recorder_bytes: std::vec::Vec<(usize, u8)> = trace
        .events()
        .iter()
        .enumerate()
        .filter_map(|(index, event)| match event {
            TraceEvent::ByteCompleted { from: 0, byte, .. } => Some((index, *byte)),
            _ => None,
        })
        .collect();
    if command.is_empty() {
        return std::vec::Vec::new();
    }
    recorder_bytes
        .windows(command.len())
        .filter_map(|window| {
            window
                .iter()
                .map(|(_, byte)| *byte)
                .eq(command.iter().copied())
                .then_some(window[0].0)
        })
        .collect()
}

pub fn assert_recorder_break_between_command_starts(
    trace: &Trace,
    first_command: &[u8],
    second_command: &[u8],
) {
    let first = recorder_command_start_indices(trace, first_command)
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!(
                "recorder command {:?} should be present\n{}",
                String::from_utf8_lossy(first_command),
                trace.pretty()
            )
        });
    let second = recorder_command_start_indices(trace, second_command)
        .into_iter()
        .find(|index| *index > first)
        .unwrap_or_else(|| {
            panic!(
                "recorder command {:?} should appear after {:?}\n{}",
                String::from_utf8_lossy(second_command),
                String::from_utf8_lossy(first_command),
                trace.pretty()
            )
        });

    assert!(
        trace.events()[first + 1..second]
            .iter()
            .any(|event| matches!(event, TraceEvent::BreakDelivered { from: 0, .. })),
        "recorder should send a break between {:?} and {:?}\n{}",
        String::from_utf8_lossy(first_command),
        String::from_utf8_lossy(second_command),
        trace.pretty()
    );
}

pub fn byte_completed_time(trace: &Trace, index: usize) -> sdi12_bus::Duration {
    match trace.events().get(index) {
        Some(TraceEvent::ByteCompleted { at, .. }) => *at,
        event => panic!("trace event {index} should be ByteCompleted, got {event:?}"),
    }
}
