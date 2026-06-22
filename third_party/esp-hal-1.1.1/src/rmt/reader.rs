#[cfg(place_rmt_driver_in_ram)]
use procmacros::ram;

use super::{
    DynChannelAccess,
    Error,
    PulseCode,
    Rx,
    stream_reader_math::{
        StreamReadStop, count_until_hw_offset, final_count_until_stop, ring_index,
    },
};

#[derive(Debug, PartialEq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub(super) enum ReaderState {
    Active,

    Error(Error),

    Done,
}

#[derive(Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub(super) struct RmtReader {
    // The position in channel RAM to continue reading from. With the default
    // half-buffer threshold this alternates between the two halves; with an
    // explicitly configured lower RX threshold it advances by the number of
    // pulse codes copied at each threshold interrupt.
    offset: u16,

    pub total: usize,

    pub state: ReaderState,
}

#[derive(Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub(super) struct RmtStreamReader {
    offset: u16,

    pub total: usize,

    pub state: ReaderState,
}

impl RmtReader {
    pub(super) fn new() -> Self {
        Self {
            offset: 0,
            total: 0,
            state: ReaderState::Active,
        }
    }

    // Copy from the hardware buffer to `data`, advancing the `data` slice accordingly.
    //
    // If `final_` is set, read a full buffer length, potentially wrapping around. Otherwise, fetch
    // half the buffer's length.
    #[cfg_attr(place_rmt_driver_in_ram, ram)]
    pub(super) fn read(
        &mut self,
        data: &mut &mut [PulseCode],
        raw: DynChannelAccess<Rx>,
        final_: bool,
    ) {
        if self.state != ReaderState::Active {
            return;
        }

        let ram_start = raw.channel_ram_start();
        let memsize = raw.memsize().codes();
        let offset = self.offset as usize;

        let max_count = if final_ {
            let hw_offset = raw.hw_offset();

            // self.offset -> next code we would read
            // hw_offset -> next code the hardware would write
            // => If both are the same, we're done, max_count = 0
            // On ESP32-S3 the hardware write pointer can stop on the terminal
            // end-marker slot itself. In that case the final code still carries
            // a valid first pulse, so deriving the count only from hw_offset
            // drops the last captured run. Scan to the actual end marker when
            // finalizing, then fall back to pointer arithmetic if no marker is
            // present in RAM.
            let max_count = final_count_until_end_marker(ram_start, offset, memsize)
                .unwrap_or_else(|| count_until_hw_offset(offset, hw_offset, memsize));

            debug_assert!(
                max_count == 0 && self.total == 0
                    // We always enable wrapping if it is available. If it's unavailable, rx might
                    // stop when the buffer is full, without an end marker present!
                    // (Checking for two value of hw_offset here, because it's not documented what
                    // happens with the pointer in that case.)
                    || !property!("rmt.has_rx_wrap") && (hw_offset == 0 || hw_offset == memsize)
                    || max_count > 0 && unsafe {
                        ram_start
                            .add(ring_index(offset, max_count - 1, memsize))
                            .read_volatile()
                    }
                    .is_end_marker()
            );

            max_count
        } else {
            count_until_hw_offset(offset, raw.hw_offset(), memsize)
        };

        let count = data.len().min(max_count);
        let mut count0 = count.min(memsize - offset);
        let mut count1 = count - count0;

        // Read in up to 2 chunks to allow wrapping around the buffer end. This is more efficient
        // than checking in each iteration of the inner loop whether we reached the buffer end.
        let mut ram_ptr = unsafe { ram_start.add(self.offset as usize) };

        let mut data_ptr = data.as_mut_ptr();

        loop {
            let data_end = unsafe { data_ptr.add(count0) };
            while data_ptr < data_end {
                // SAFETY: The iteration count `count0` is smaller than both `max_count` and
                // `data.len()` such that incrementing both pointers cannot advance them beyond
                // their allocation's end.
                unsafe {
                    data_ptr.write(ram_ptr.read_volatile());
                    ram_ptr = ram_ptr.add(1);
                    data_ptr = data_ptr.add(1);
                }
            }

            if count1 == 0 {
                break;
            }

            count0 = count1;
            count1 = 0;
            ram_ptr = ram_start;
        }

        // If `count < max_count` or if `final_` is set, the new offset will not
        // be used again since further calls will immediately return due to
        // `self.state != Active`.
        self.offset = ring_index(offset, count, memsize) as u16;
        self.total += count;

        // The panic can never trigger since count <= data.len()!
        data.split_off_mut(..count).unwrap();

        if count < max_count {
            // `data` exhausted
            self.state = ReaderState::Error(Error::ReceiverError);
        } else if final_ {
            // Caller indicated that we're done
            self.state = ReaderState::Done;
        }
        debug_assert!((self.offset as usize) < memsize);
    }
}

impl RmtStreamReader {
    pub(super) fn new() -> Self {
        Self {
            offset: 0,
            total: 0,
            state: ReaderState::Active,
        }
    }

    #[cfg_attr(place_rmt_driver_in_ram, ram)]
    pub(super) fn drain<E>(
        &mut self,
        raw: DynChannelAccess<Rx>,
        final_: bool,
        mut emit: impl FnMut(PulseCode) -> Result<(), E>,
    ) -> Result<(), E> {
        if self.state != ReaderState::Active {
            return Ok(());
        }

        let ram_start = raw.channel_ram_start();
        let memsize = raw.memsize().codes();
        let offset = self.offset as usize;
        let max_count = if final_ {
            final_count_until_end_marker(ram_start, offset, memsize)
                .unwrap_or_else(|| count_until_hw_offset(offset, raw.hw_offset(), memsize))
        } else {
            count_until_hw_offset(offset, raw.hw_offset(), memsize)
        };

        for count in 0..max_count {
            let index = ring_index(offset, count, memsize);
            let code = unsafe { ram_start.add(index).read_volatile() };
            if let Err(error) = emit(code) {
                self.state = ReaderState::Error(Error::ReceiverError);
                return Err(error);
            }
            self.total += 1;
        }

        self.offset = ring_index(offset, max_count, memsize) as u16;
        if final_ {
            self.state = ReaderState::Done;
        }

        debug_assert!((self.offset as usize) < memsize);
        Ok(())
    }
}

#[cfg_attr(place_rmt_driver_in_ram, ram)]
fn final_count_until_end_marker(
    ram_start: *mut PulseCode,
    offset: usize,
    memsize: usize,
) -> Option<usize> {
    final_count_until_stop(offset, memsize, |index| {
        let code = unsafe { ram_start.add(index).read_volatile() };
        if code.length1() == 0 {
            StreamReadStop::BeforeCurrentSlot
        } else if code.is_end_marker() {
            StreamReadStop::AfterCurrentSlot
        } else {
            StreamReadStop::Continue
        }
    })
}
