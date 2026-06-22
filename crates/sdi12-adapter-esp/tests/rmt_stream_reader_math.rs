#[path = "../../../third_party/esp-hal-1.1.1/src/rmt/stream_reader_math.rs"]
mod stream_reader_math;

use stream_reader_math::{
    StreamReadStop, count_until_hw_offset, final_count_until_stop, ring_index,
};

#[test]
fn count_until_hw_offset_handles_linear_and_wrapped_windows() {
    assert_eq!(count_until_hw_offset(2, 5, 8), 3);
    assert_eq!(count_until_hw_offset(6, 2, 8), 4);
    assert_eq!(count_until_hw_offset(4, 4, 8), 0);
}

#[test]
fn ring_index_wraps_from_reader_offset() {
    assert_eq!(ring_index(6, 0, 8), 6);
    assert_eq!(ring_index(6, 1, 8), 7);
    assert_eq!(ring_index(6, 2, 8), 0);
    assert_eq!(ring_index(6, 5, 8), 3);
}

#[test]
fn final_count_stops_before_empty_first_half() {
    let count = final_count_until_stop(0, 8, |index| match index {
        0 => StreamReadStop::Continue,
        1 => StreamReadStop::BeforeCurrentSlot,
        _ => panic!("reader scanned beyond terminal empty slot"),
    });

    assert_eq!(count, Some(1));
}

#[test]
fn final_count_includes_terminal_second_half_marker() {
    let count = final_count_until_stop(0, 8, |index| match index {
        0 | 1 => StreamReadStop::Continue,
        2 => StreamReadStop::AfterCurrentSlot,
        _ => panic!("reader scanned beyond terminal end marker"),
    });

    assert_eq!(count, Some(3));
}

#[test]
fn final_count_wraps_while_searching_for_terminal_marker() {
    let count = final_count_until_stop(6, 8, |index| match index {
        6 | 7 | 0 => StreamReadStop::Continue,
        1 => StreamReadStop::AfterCurrentSlot,
        _ => panic!("reader scanned unexpected slot {index}"),
    });

    assert_eq!(count, Some(4));
}

#[test]
fn final_count_falls_back_when_no_terminal_marker_is_visible() {
    let count = final_count_until_stop(6, 8, |_| StreamReadStop::Continue);

    assert_eq!(count, None);
}
