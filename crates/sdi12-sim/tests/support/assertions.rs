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

fn contains_subsequence(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty()
        || haystack
            .windows(needle.len())
            .any(|window| window == needle)
}
