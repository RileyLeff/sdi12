use sdi12_bus::FrameMode;
use sdi12_sim::{Trace, TraceEvent};

pub fn assert_endpoint_silent(trace: &Trace, endpoint: usize) {
    assert!(
        trace.events().iter().all(|event| !matches!(
            event,
            TraceEvent::ByteStarted { from, .. } | TraceEvent::ByteCompleted { from, .. }
                if *from == endpoint
        )),
        "endpoint {endpoint} should not transmit bytes\n{}",
        trace.pretty()
    );
}

pub fn assert_endpoint_read_byte(trace: &Trace, endpoint: usize, byte: u8) {
    assert!(
        trace.events().iter().any(|event| matches!(
            event,
            TraceEvent::ReadCompleted {
                endpoint: actual,
                event: sdi12_bus::BusEvent::Byte(actual_byte),
                ..
            } if *actual == endpoint && *actual_byte == byte
        )),
        "endpoint {endpoint} should read byte {:?}\n{}",
        char::from(byte),
        trace.pretty()
    );
}

pub fn assert_recorder_command_bytes(trace: &Trace, expected: &[u8]) {
    let actual: Vec<u8> = trace
        .events()
        .iter()
        .filter_map(|event| match event {
            TraceEvent::ByteCompleted { from: 0, byte, .. } => Some(*byte),
            _ => None,
        })
        .collect();
    assert!(
        contains_subsequence(&actual, expected),
        "recorder bytes should contain {:?}, got {:?}\n{}",
        String::from_utf8_lossy(expected),
        String::from_utf8_lossy(&actual),
        trace.pretty()
    );
}

pub fn assert_recorder_command_bytes_with_mode(trace: &Trace, expected: &[u8], mode: FrameMode) {
    assert_endpoint_byte_sequence_with_mode(trace, 0, expected, mode);
}

pub fn assert_endpoint_byte_sequence_with_mode(
    trace: &Trace,
    endpoint: usize,
    expected: &[u8],
    mode: FrameMode,
) {
    let actual: Vec<(u8, FrameMode)> = trace
        .events()
        .iter()
        .filter_map(|event| match event {
            TraceEvent::ByteCompleted {
                from,
                byte,
                mode: actual_mode,
                ..
            } if *from == endpoint => Some((*byte, *actual_mode)),
            _ => None,
        })
        .collect();
    assert!(
        expected.is_empty()
            || actual.windows(expected.len()).any(|window| {
                window
                    .iter()
                    .map(|(byte, actual_mode)| (*byte, *actual_mode))
                    .eq(expected.iter().copied().map(|byte| (byte, mode)))
            }),
        "endpoint {endpoint} bytes should contain {:?} in {mode:?}, got {:?}\n{}",
        String::from_utf8_lossy(expected),
        actual,
        trace.pretty()
    );
}

pub fn assert_endpoint_completed_byte_with_mode(trace: &Trace, endpoint: usize, mode: FrameMode) {
    assert!(
        trace.events().iter().any(|event| matches!(
            event,
            TraceEvent::ByteCompleted {
                from,
                mode: actual_mode,
                ..
            } if *from == endpoint && *actual_mode == mode
        )),
        "endpoint {endpoint} should complete at least one byte in {mode:?}\n{}",
        trace.pretty()
    );
}

pub fn assert_endpoint_bytes_absent(trace: &Trace, endpoint: usize, needle: &[u8]) {
    assert_eq!(
        count_endpoint_byte_sequence(trace, endpoint, needle),
        0,
        "endpoint {endpoint} bytes should not contain {:?}\n{}",
        String::from_utf8_lossy(needle),
        trace.pretty()
    );
}

pub fn assert_sensor_command_response_crc(trace: &Trace, endpoint: usize, starts_with: &[u8]) {
    let response = bytes_from_endpoint(trace, endpoint);
    let Some(position) = response
        .windows(starts_with.len())
        .position(|window| window == starts_with)
    else {
        panic!(
            "sensor endpoint {endpoint} response should contain {:?}, got {:?}\n{}",
            String::from_utf8_lossy(starts_with),
            String::from_utf8_lossy(&response),
            trace.pretty()
        );
    };
    let tail = &response[position + starts_with.len()..];
    assert!(
        tail.len() >= 5,
        "response tail should include 3 CRC bytes plus CR/LF, got {:?}\n{}",
        String::from_utf8_lossy(tail),
        trace.pretty()
    );
    assert_eq!(&tail[tail.len() - 2..], b"\r\n");
    let crc = &tail[tail.len() - 5..tail.len() - 2];
    assert!(
        crc.iter().all(|byte| (0x40..=0x7f).contains(byte)),
        "CRC bytes should be SDI-12 encoded ASCII CRC chars, got {crc:?}\n{}",
        trace.pretty()
    );
}

pub fn bytes_from_endpoint(trace: &Trace, endpoint: usize) -> Vec<u8> {
    trace
        .events()
        .iter()
        .filter_map(|event| match event {
            TraceEvent::ByteCompleted { from, byte, .. } if *from == endpoint => Some(*byte),
            _ => None,
        })
        .collect()
}

pub fn count_endpoint_byte_sequence(trace: &Trace, endpoint: usize, needle: &[u8]) -> usize {
    let bytes = bytes_from_endpoint(trace, endpoint);
    if needle.is_empty() {
        return 0;
    }
    bytes
        .windows(needle.len())
        .filter(|window| *window == needle)
        .count()
}

pub fn count_endpoint_response_lines(trace: &Trace, endpoint: usize, line: &[u8]) -> usize {
    bytes_from_endpoint(trace, endpoint)
        .split(|byte| *byte == b'\n')
        .filter(|chunk| chunk.strip_suffix(b"\r").unwrap_or(chunk) == line)
        .count()
}

pub fn assert_no_break_between_recorder_bytes(trace: &Trace, first: u8, second: u8) {
    let events = trace.events();
    let first_index = events
        .iter()
        .position(|event| matches!(event, TraceEvent::ByteCompleted { from: 0, byte, .. } if *byte == first))
        .unwrap_or_else(|| panic!("recorder byte {first:?} not found\n{}", trace.pretty()));
    let second_index = events
        .iter()
        .enumerate()
        .skip(first_index + 1)
        .find_map(|(index, event)| {
            matches!(event, TraceEvent::ByteCompleted { from: 0, byte, .. } if *byte == second)
                .then_some(index)
        })
        .unwrap_or_else(|| {
            panic!(
                "later recorder byte {second:?} not found\n{}",
                trace.pretty()
            )
        });

    assert!(
        !events[first_index + 1..second_index]
            .iter()
            .any(|event| matches!(event, TraceEvent::BreakDelivered { from: 0, .. })),
        "recorder should not send a break between bytes {first:?} and {second:?}\n{}",
        trace.pretty()
    );
}

fn contains_subsequence(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty()
        || haystack
            .windows(needle.len())
            .any(|window| window == needle)
}
