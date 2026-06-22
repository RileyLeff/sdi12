/// How a streaming RMT RX reader should treat the current pulse-code slot while
/// scanning for the final end marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreamReadStop {
    /// The slot carries a complete two-half pulse code.
    Continue,
    /// The slot has no valid first half; stop before consuming it.
    BeforeCurrentSlot,
    /// The slot carries a valid first half and then terminates the capture.
    AfterCurrentSlot,
}

pub(crate) fn count_until_hw_offset(offset: usize, hw_offset: usize, memsize: usize) -> usize {
    (if offset <= hw_offset { 0 } else { memsize }) + hw_offset - offset
}

pub(crate) fn ring_index(offset: usize, count: usize, memsize: usize) -> usize {
    (offset + count) % memsize
}

pub(crate) fn final_count_until_stop(
    offset: usize,
    memsize: usize,
    mut slot_stop: impl FnMut(usize) -> StreamReadStop,
) -> Option<usize> {
    for count in 0..memsize {
        let index = ring_index(offset, count, memsize);
        match slot_stop(index) {
            StreamReadStop::Continue => {}
            StreamReadStop::BeforeCurrentSlot => return Some(count),
            StreamReadStop::AfterCurrentSlot => return Some(count + 1),
        }
    }

    None
}
