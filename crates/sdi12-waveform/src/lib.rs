//! Hardware-neutral SDI-12 timed waveform encoder and edge decoder.
//!
//! Adapter crates should keep their peripheral-specific pulse-code or DMA
//! shims, but the SDI-12 timing, byte framing, and edge decoding rules live
//! here so ESP RMT, RP PIO, STM32 timer capture, and the simulator can exercise
//! the same host-tested logic.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

#[cfg(test)]
extern crate std;

use heapless::Vec;
use sdi12_bus::{
    BIT_TIME_US, BREAK_RECOGNIZE_ALWAYS, BusEvent, Duration, FrameMode, IDLE_BEFORE_BREAK_REQUIRED,
    LineState, MARK_BEFORE_COMMAND, MARK_BEFORE_RESPONSE, RECORDER_FLOWCHART_BREAK,
    RECORDER_FLOWCHART_MARK_BEFORE_COMMAND,
};

const START_TIME_TOLERANCE_US: u64 = BIT_TIME_US / 4;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct TimedRun {
    pub state: LineState,
    pub duration: Duration,
}

impl TimedRun {
    pub const EMPTY: Self = Self {
        state: LineState::Marking,
        duration: Duration::zero(),
    };

    pub const fn new(state: LineState, duration: Duration) -> Self {
        Self { state, duration }
    }
}

impl Default for TimedRun {
    fn default() -> Self {
        Self::EMPTY
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum TimedRunEncoderError {
    BufferTooSmall,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum WaveformEncodeError<E> {
    Sink(E),
    Protocol(sdi12_core::Error),
}

impl<E> From<sdi12_core::Error> for WaveformEncodeError<E> {
    fn from(value: sdi12_core::Error) -> Self {
        Self::Protocol(value)
    }
}

pub trait TimedRunSink {
    type Error;

    fn push_run(&mut self, state: LineState, duration: Duration) -> Result<(), Self::Error>;
}

pub struct TimedRunEncoder<'a> {
    runs: &'a mut [TimedRun],
    len: usize,
}

impl<'a> TimedRunEncoder<'a> {
    pub fn new(runs: &'a mut [TimedRun]) -> Self {
        for run in runs.iter_mut() {
            *run = TimedRun::EMPTY;
        }
        Self { runs, len: 0 }
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn as_slice(&self) -> &[TimedRun] {
        &self.runs[..self.len]
    }

    pub fn finish(self) -> &'a [TimedRun] {
        &self.runs[..self.len]
    }
}

impl TimedRunSink for TimedRunEncoder<'_> {
    type Error = TimedRunEncoderError;

    fn push_run(&mut self, state: LineState, duration: Duration) -> Result<(), Self::Error> {
        if duration.as_micros() == 0 {
            return Ok(());
        }
        if let Some(last) = self
            .len
            .checked_sub(1)
            .and_then(|index| self.runs.get_mut(index))
        {
            if last.state == state {
                last.duration = last.duration.saturating_add(duration);
                return Ok(());
            }
        }

        let Some(slot) = self.runs.get_mut(self.len) else {
            return Err(TimedRunEncoderError::BufferTooSmall);
        };
        *slot = TimedRun::new(state, duration);
        self.len += 1;
        Ok(())
    }
}

pub fn append_state<S>(
    sink: &mut S,
    state: LineState,
    duration: Duration,
) -> Result<(), WaveformEncodeError<S::Error>>
where
    S: TimedRunSink,
{
    sink.push_run(state, duration)
        .map_err(WaveformEncodeError::Sink)
}

pub fn append_bit<S>(sink: &mut S, bit: bool) -> Result<(), WaveformEncodeError<S::Error>>
where
    S: TimedRunSink,
{
    let state = if bit {
        LineState::Marking
    } else {
        LineState::Spacing
    };
    append_state(sink, state, Duration::from_micros(BIT_TIME_US))
}

pub fn append_8n1_frame<S>(sink: &mut S, raw: u8) -> Result<(), WaveformEncodeError<S::Error>>
where
    S: TimedRunSink,
{
    append_bit(sink, false)?;
    for bit in 0..8 {
        append_bit(sink, raw & (1 << bit) != 0)?;
    }
    append_bit(sink, true)
}

pub fn append_byte<S>(
    sink: &mut S,
    mode: FrameMode,
    byte: u8,
) -> Result<(), WaveformEncodeError<S::Error>>
where
    S: TimedRunSink,
{
    let raw = match mode {
        FrameMode::Ascii7E1 => sdi12_core::pack_7e1_as_8n1(byte)?,
        FrameMode::PackedAscii7E1Over8N1 | FrameMode::Binary8N1 => byte,
    };
    append_8n1_frame(sink, raw)
}

pub fn append_bytes<S>(
    sink: &mut S,
    mode: FrameMode,
    bytes: &[u8],
) -> Result<(), WaveformEncodeError<S::Error>>
where
    S: TimedRunSink,
{
    for &byte in bytes {
        append_byte(sink, mode, byte)?;
    }
    Ok(())
}

pub fn encode_recorder_wake<S>(sink: &mut S) -> Result<(), WaveformEncodeError<S::Error>>
where
    S: TimedRunSink,
{
    append_state(sink, LineState::Spacing, RECORDER_FLOWCHART_BREAK)?;
    append_state(sink, LineState::Marking, MARK_BEFORE_COMMAND)
}

pub fn encode_recorder_command<S>(
    sink: &mut S,
    command: &[u8],
) -> Result<(), WaveformEncodeError<S::Error>>
where
    S: TimedRunSink,
{
    append_state(sink, LineState::Spacing, RECORDER_FLOWCHART_BREAK)?;
    append_state(
        sink,
        LineState::Marking,
        RECORDER_FLOWCHART_MARK_BEFORE_COMMAND,
    )?;
    append_bytes(sink, FrameMode::Ascii7E1, command)
}

pub fn encode_sensor_response<S>(
    sink: &mut S,
    mode: FrameMode,
    response: &[u8],
) -> Result<(), WaveformEncodeError<S::Error>>
where
    S: TimedRunSink,
{
    append_state(sink, LineState::Marking, MARK_BEFORE_RESPONSE)?;
    append_bytes(sink, mode, response)
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum EdgeDecodeError<E> {
    Emit(E),
    BufferTooSmall,
    NonMonotonicTime,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum AbsenceKind {
    Break,
    Idle,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct EdgeDecoder<const RUNS: usize> {
    mode: FrameMode,
    runs: Vec<TimedRun, RUNS>,
    runs_start_us: u64,
    runs_previous_state: LineState,
    cursor_us: u64,
    current_state: LineState,
    current_run_start_us: u64,
    next_frame_start_us: u64,
    current_absence_reported: Option<AbsenceKind>,
    glitch_filter: Duration,
}

impl<const RUNS: usize> EdgeDecoder<RUNS> {
    pub fn new(mode: FrameMode) -> Self {
        Self::with_initial_state(mode, LineState::Marking)
    }

    pub fn with_initial_state(mode: FrameMode, initial_state: LineState) -> Self {
        Self {
            mode,
            runs: Vec::new(),
            runs_start_us: 0,
            runs_previous_state: LineState::Marking,
            cursor_us: 0,
            current_state: initial_state,
            current_run_start_us: 0,
            next_frame_start_us: 0,
            current_absence_reported: None,
            glitch_filter: Duration::zero(),
        }
    }

    pub const fn frame_mode(&self) -> FrameMode {
        self.mode
    }

    pub fn set_frame_mode(&mut self, mode: FrameMode) {
        self.mode = mode;
    }

    pub const fn glitch_filter(&self) -> Duration {
        self.glitch_filter
    }

    pub fn set_glitch_filter(&mut self, duration: Duration) {
        self.glitch_filter = duration;
    }

    pub const fn elapsed(&self) -> Duration {
        Duration::from_micros(self.cursor_us)
    }

    pub fn runs(&self) -> &[TimedRun] {
        self.runs.as_slice()
    }

    pub const fn retained_run_window_start(&self) -> Duration {
        Duration::from_micros(self.runs_start_us)
    }

    pub fn decode_runs<E>(
        mut self,
        runs: &[TimedRun],
        mut emit: impl FnMut(BusEvent) -> Result<(), E>,
    ) -> Result<(), EdgeDecodeError<E>> {
        for run in runs {
            self.feed_run(run.state, run.duration, &mut emit)?;
        }
        Ok(())
    }

    pub fn feed_run<E>(
        &mut self,
        state: LineState,
        duration: Duration,
        mut emit: impl FnMut(BusEvent) -> Result<(), E>,
    ) -> Result<(), EdgeDecodeError<E>> {
        self.push_completed_run(state, duration)?;
        self.emit_absence_for_completed_run(state, duration, &mut emit)?;
        self.decode_ready_frames(self.cursor_us, &mut emit)?;
        self.current_state = state;
        self.current_run_start_us = self.cursor_us;
        self.current_absence_reported = None;
        Ok(())
    }

    pub fn feed_edge<E>(
        &mut self,
        edge_time: Duration,
        new_state: LineState,
        mut emit: impl FnMut(BusEvent) -> Result<(), E>,
    ) -> Result<(), EdgeDecodeError<E>> {
        let edge_us = edge_time.as_micros();
        if edge_us < self.cursor_us {
            return Err(EdgeDecodeError::NonMonotonicTime);
        }
        let duration = Duration::from_micros(edge_us.saturating_sub(self.cursor_us));
        let state = self.current_state;
        self.push_completed_run(state, duration)?;
        self.emit_absence_for_completed_run(state, duration, &mut emit)?;
        self.decode_ready_frames(edge_us, &mut emit)?;
        self.current_state = new_state;
        self.current_run_start_us = edge_us;
        self.current_absence_reported = None;
        Ok(())
    }

    pub fn poll<E>(
        &mut self,
        current_time: Duration,
        mut emit: impl FnMut(BusEvent) -> Result<(), E>,
    ) -> Result<(), EdgeDecodeError<E>> {
        let now_us = current_time.as_micros();
        if now_us < self.cursor_us {
            return Err(EdgeDecodeError::NonMonotonicTime);
        }
        let open_duration = Duration::from_micros(now_us.saturating_sub(self.current_run_start_us));
        self.emit_absence_for_open_run(open_duration, &mut emit)?;
        self.decode_ready_frames(now_us, &mut emit)
    }

    fn push_completed_run<E>(
        &mut self,
        state: LineState,
        duration: Duration,
    ) -> Result<(), EdgeDecodeError<E>> {
        if duration.as_micros() == 0 {
            return Ok(());
        }

        let stored_state = if duration.as_micros() <= self.glitch_filter.as_micros() {
            self.runs
                .last()
                .map(|run| run.state)
                .unwrap_or(self.current_state)
        } else {
            state
        };

        if let Some(last) = self.runs.last_mut() {
            if last.state == stored_state {
                last.duration = last.duration.saturating_add(duration);
                self.cursor_us = self.cursor_us.saturating_add(duration.as_micros());
                return Ok(());
            }
        }

        self.runs
            .push(TimedRun::new(stored_state, duration))
            .map_err(|_| EdgeDecodeError::BufferTooSmall)?;
        self.cursor_us = self.cursor_us.saturating_add(duration.as_micros());
        Ok(())
    }

    fn emit_absence_for_completed_run<E>(
        &mut self,
        state: LineState,
        duration: Duration,
        emit: &mut impl FnMut(BusEvent) -> Result<(), E>,
    ) -> Result<(), EdgeDecodeError<E>> {
        match state {
            LineState::Spacing if duration >= BREAK_RECOGNIZE_ALWAYS => {
                emit(BusEvent::Break(duration)).map_err(EdgeDecodeError::Emit)
            }
            LineState::Marking if duration >= IDLE_BEFORE_BREAK_REQUIRED => {
                emit(BusEvent::Idle(duration)).map_err(EdgeDecodeError::Emit)
            }
            _ => Ok(()),
        }
    }

    fn emit_absence_for_open_run<E>(
        &mut self,
        duration: Duration,
        emit: &mut impl FnMut(BusEvent) -> Result<(), E>,
    ) -> Result<(), EdgeDecodeError<E>> {
        match self.current_state {
            LineState::Spacing
                if duration >= BREAK_RECOGNIZE_ALWAYS
                    && self.current_absence_reported != Some(AbsenceKind::Break) =>
            {
                self.current_absence_reported = Some(AbsenceKind::Break);
                emit(BusEvent::Break(duration)).map_err(EdgeDecodeError::Emit)
            }
            LineState::Marking
                if duration >= IDLE_BEFORE_BREAK_REQUIRED
                    && self.current_absence_reported != Some(AbsenceKind::Idle) =>
            {
                self.current_absence_reported = Some(AbsenceKind::Idle);
                emit(BusEvent::Idle(duration)).map_err(EdgeDecodeError::Emit)
            }
            _ => Ok(()),
        }
    }

    fn decode_ready_frames<E>(
        &mut self,
        available_until_us: u64,
        emit: &mut impl FnMut(BusEvent) -> Result<(), E>,
    ) -> Result<(), EdgeDecodeError<E>> {
        let mut cursor = self.runs_start_us;
        let mut previous = self.runs_previous_state;
        let mut starts = Vec::<u64, RUNS>::new();
        for run in self.runs.iter() {
            let run_start = cursor;
            let run_end = cursor.saturating_add(run.duration.as_micros());
            if previous == LineState::Marking
                && run.state == LineState::Spacing
                && run_start.saturating_add(START_TIME_TOLERANCE_US) >= self.next_frame_start_us
                && run.duration < BREAK_RECOGNIZE_ALWAYS
            {
                starts
                    .push(run_start)
                    .map_err(|_| EdgeDecodeError::BufferTooSmall)?;
            }
            previous = run.state;
            cursor = run_end;
        }

        for start_us in starts {
            let frame_end = start_us.saturating_add(frame_duration_us(self.mode));
            if frame_end > available_until_us {
                continue;
            }
            if start_us.saturating_add(START_TIME_TOLERANCE_US) < self.next_frame_start_us {
                continue;
            }
            if let Some(event) = self.decode_frame_at(start_us, available_until_us) {
                emit(event).map_err(EdgeDecodeError::Emit)?;
                self.next_frame_start_us = frame_end;
            }
        }
        self.compact_decoded_history();
        Ok(())
    }

    fn decode_frame_at(&self, start_us: u64, available_until_us: u64) -> Option<BusEvent> {
        if sample_bit(self, start_us, 0, available_until_us)? != LineState::Spacing {
            return None;
        }

        let data_bits = match self.mode {
            FrameMode::Ascii7E1 => 7,
            FrameMode::PackedAscii7E1Over8N1 | FrameMode::Binary8N1 => 8,
        };
        let mut byte = 0u8;
        for bit in 0..data_bits {
            if sample_bit(self, start_us, bit + 1, available_until_us)? == LineState::Marking {
                byte |= 1 << bit;
            }
        }

        match self.mode {
            FrameMode::Ascii7E1 => {
                let parity =
                    sample_bit(self, start_us, 8, available_until_us)? == LineState::Marking;
                if parity != (byte.count_ones() % 2 != 0) {
                    return Some(BusEvent::ParityError);
                }
                if sample_bit(self, start_us, 9, available_until_us)? != LineState::Marking {
                    return Some(BusEvent::FramingError);
                }
            }
            FrameMode::PackedAscii7E1Over8N1 | FrameMode::Binary8N1 => {
                if sample_bit(self, start_us, 9, available_until_us)? != LineState::Marking {
                    return Some(BusEvent::FramingError);
                }
            }
        }

        Some(BusEvent::Byte(byte))
    }

    fn compact_decoded_history(&mut self) {
        let safe_before_us = self
            .next_frame_start_us
            .saturating_sub(START_TIME_TOLERANCE_US);
        if safe_before_us <= self.runs_start_us {
            return;
        }

        let mut cursor = self.runs_start_us;
        let mut removed = 0usize;
        let mut previous_state = self.runs_previous_state;

        for run in self.runs.iter() {
            let run_end = cursor.saturating_add(run.duration.as_micros());
            if run_end > safe_before_us {
                break;
            }
            previous_state = run.state;
            cursor = run_end;
            removed += 1;
        }

        for _ in 0..removed {
            let _ = self.runs.remove(0);
        }

        if let Some(first) = self.runs.first_mut() {
            let first_end = cursor.saturating_add(first.duration.as_micros());
            if cursor < safe_before_us && safe_before_us < first_end {
                first.duration = Duration::from_micros(first_end.saturating_sub(safe_before_us));
                self.runs_start_us = safe_before_us;
                self.runs_previous_state = first.state;
                return;
            }
        }

        self.runs_start_us = cursor;
        self.runs_previous_state = previous_state;
    }
}

fn sample_bit<const RUNS: usize>(
    decoder: &EdgeDecoder<RUNS>,
    start_us: u64,
    bit_index: u8,
    available_until_us: u64,
) -> Option<LineState> {
    let sample_at = start_us
        .saturating_add(BIT_TIME_US / 2)
        .saturating_add(u64::from(bit_index).saturating_mul(BIT_TIME_US));
    if sample_at > available_until_us {
        return None;
    }
    sample_state_at(decoder, sample_at)
}

fn sample_state_at<const RUNS: usize>(
    decoder: &EdgeDecoder<RUNS>,
    sample_at: u64,
) -> Option<LineState> {
    if sample_at < decoder.runs_start_us {
        return None;
    }

    let mut cursor = decoder.runs_start_us;
    for run in decoder.runs.iter() {
        let next = cursor.saturating_add(run.duration.as_micros());
        if sample_at < next {
            return Some(run.state);
        }
        cursor = next;
    }
    if sample_at >= decoder.current_run_start_us {
        Some(decoder.current_state)
    } else {
        None
    }
}

fn frame_duration_us(_mode: FrameMode) -> u64 {
    BIT_TIME_US.saturating_mul(10)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn decode(runs: &[TimedRun], mode: FrameMode) -> Vec<BusEvent, 64> {
        let mut events = Vec::<BusEvent, 64>::new();
        EdgeDecoder::<128>::new(mode)
            .decode_runs(runs, |event| events.push(event).map_err(|_| ()))
            .unwrap();
        events
    }

    #[test]
    fn encoder_builds_recorder_command_timed_runs() {
        let mut runs = [TimedRun::EMPTY; 32];
        let mut encoder = TimedRunEncoder::new(&mut runs);
        encode_recorder_command(&mut encoder, b"?!").unwrap();
        let runs = encoder.finish();

        assert_eq!(
            runs[0],
            TimedRun::new(LineState::Spacing, RECORDER_FLOWCHART_BREAK)
        );
        assert_eq!(runs[1].state, LineState::Marking);
        assert!(runs[1].duration >= RECORDER_FLOWCHART_MARK_BEFORE_COMMAND);
        assert!(runs.len() > 4);
    }

    #[test]
    fn encode_to_decode_round_trips_ascii_and_binary() {
        let mut runs = [TimedRun::EMPTY; 64];
        let mut encoder = TimedRunEncoder::new(&mut runs);
        append_bytes(&mut encoder, FrameMode::Ascii7E1, b"0!").unwrap();
        let events = decode(encoder.as_slice(), FrameMode::Ascii7E1);
        assert_eq!(
            events.as_slice(),
            &[BusEvent::Byte(b'0'), BusEvent::Byte(b'!')]
        );

        let mut runs = [TimedRun::EMPTY; 64];
        let mut encoder = TimedRunEncoder::new(&mut runs);
        append_bytes(&mut encoder, FrameMode::Binary8N1, &[0x00, 0xff]).unwrap();
        let events = decode(encoder.as_slice(), FrameMode::Binary8N1);
        assert_eq!(
            events.as_slice(),
            &[BusEvent::Byte(0x00), BusEvent::Byte(0xff)]
        );
    }

    #[test]
    fn decoder_compacts_decoded_frame_history_for_long_streams() {
        let bytes = [
            0x55, 0xaa, 0x00, 0xff, 0x33, 0xcc, 0x0f, 0xf0, 0x42, 0x24, 0x7e, 0x81, 0x18, 0xe7,
            0x5a, 0xa5, 0x01, 0x80, 0x11, 0x88, 0x22, 0x44, 0x99, 0x66, 0x3c, 0xc3, 0x69, 0x96,
            0x12, 0x48, 0x84, 0x21,
        ];
        let mut runs = [TimedRun::EMPTY; 512];
        let mut encoder = TimedRunEncoder::new(&mut runs);
        append_bytes(&mut encoder, FrameMode::Binary8N1, &bytes).unwrap();

        let mut decoder = EdgeDecoder::<16>::new(FrameMode::Binary8N1);
        let mut events = Vec::<BusEvent, 64>::new();
        for run in encoder.as_slice() {
            decoder
                .feed_run(run.state, run.duration, |event| {
                    events.push(event).map_err(|_| ())
                })
                .unwrap();
            assert!(
                decoder.runs().len() <= 16,
                "decoder retained {} runs after {:?}",
                decoder.runs().len(),
                run
            );
        }

        let decoded: std::vec::Vec<u8> = events
            .iter()
            .map(|event| match event {
                BusEvent::Byte(byte) => *byte,
                other => panic!("unexpected decoder event: {other:?}"),
            })
            .collect();
        assert_eq!(decoded.as_slice(), bytes);
        assert!(decoder.retained_run_window_start().as_micros() > 0);
    }

    #[test]
    fn decoder_reports_absence_based_break_and_idle_from_completed_runs() {
        let runs = [
            TimedRun::new(LineState::Spacing, BREAK_RECOGNIZE_ALWAYS),
            TimedRun::new(LineState::Marking, IDLE_BEFORE_BREAK_REQUIRED),
        ];
        let events = decode(&runs, FrameMode::Ascii7E1);

        assert_eq!(
            events.as_slice(),
            &[
                BusEvent::Break(BREAK_RECOGNIZE_ALWAYS),
                BusEvent::Idle(IDLE_BEFORE_BREAK_REQUIRED),
            ]
        );
    }

    #[test]
    fn decoder_reports_open_ended_final_runs_when_polled() {
        let mut decoder =
            EdgeDecoder::<16>::with_initial_state(FrameMode::Ascii7E1, LineState::Spacing);
        let mut events = Vec::<BusEvent, 4>::new();

        decoder
            .poll(BREAK_RECOGNIZE_ALWAYS, |event| {
                events.push(event).map_err(|_| ())
            })
            .unwrap();
        decoder
            .poll(
                BREAK_RECOGNIZE_ALWAYS.saturating_add(Duration::from_millis(10)),
                |event| events.push(event).map_err(|_| ()),
            )
            .unwrap();

        assert_eq!(
            events.as_slice(),
            &[BusEvent::Break(BREAK_RECOGNIZE_ALWAYS)]
        );
    }

    #[test]
    fn decoder_reports_short_break_as_malformed_frame_and_tolerates_glitch_runs() {
        let runs = [
            TimedRun::new(
                LineState::Spacing,
                BREAK_RECOGNIZE_ALWAYS.saturating_sub(Duration::from_micros(1)),
            ),
            TimedRun::new(LineState::Marking, Duration::from_micros(20)),
            TimedRun::new(LineState::Spacing, Duration::from_micros(20)),
            TimedRun::new(LineState::Marking, IDLE_BEFORE_BREAK_REQUIRED),
        ];
        let mut decoder = EdgeDecoder::<16>::new(FrameMode::Ascii7E1);
        decoder.set_glitch_filter(Duration::from_micros(25));
        let mut events = Vec::<BusEvent, 8>::new();
        for run in runs {
            decoder
                .feed_run(run.state, run.duration, |event| {
                    events.push(event).map_err(|_| ())
                })
                .unwrap();
        }

        assert_eq!(
            events.as_slice(),
            &[
                BusEvent::FramingError,
                BusEvent::Idle(IDLE_BEFORE_BREAK_REQUIRED),
            ]
        );
    }

    #[test]
    fn decoder_reports_parity_and_framing_errors() {
        let mut runs = [TimedRun::EMPTY; 32];
        let mut encoder = TimedRunEncoder::new(&mut runs);
        append_8n1_frame(&mut encoder, 0b1000_0000).unwrap();
        let events = decode(encoder.as_slice(), FrameMode::Ascii7E1);
        assert_eq!(events.as_slice(), &[BusEvent::ParityError]);

        let mut framing = [TimedRun::EMPTY; 16];
        let mut encoder = TimedRunEncoder::new(&mut framing);
        append_bit(&mut encoder, false).unwrap();
        for _ in 0..8 {
            append_bit(&mut encoder, false).unwrap();
        }
        append_bit(&mut encoder, false).unwrap();
        let events = decode(encoder.as_slice(), FrameMode::Binary8N1);
        assert_eq!(events.as_slice(), &[BusEvent::FramingError]);
    }

    #[test]
    fn decoder_allows_inter_character_marking_gap() {
        let mut runs = [TimedRun::EMPTY; 64];
        let mut encoder = TimedRunEncoder::new(&mut runs);
        append_byte(&mut encoder, FrameMode::Ascii7E1, b'0').unwrap();
        append_state(&mut encoder, LineState::Marking, Duration::from_millis(3)).unwrap();
        append_byte(&mut encoder, FrameMode::Ascii7E1, b'!').unwrap();
        let events = decode(encoder.as_slice(), FrameMode::Ascii7E1);
        assert_eq!(
            events.as_slice(),
            &[BusEvent::Byte(b'0'), BusEvent::Byte(b'!')]
        );
    }

    proptest! {
        #[test]
        fn property_ascii_encode_decode_round_trips(bytes in proptest::collection::vec(0x20u8..0x7fu8, 0..16)) {
            let mut runs = [TimedRun::EMPTY; 512];
            let mut encoder = TimedRunEncoder::new(&mut runs);
            append_bytes(&mut encoder, FrameMode::Ascii7E1, &bytes).unwrap();
            let events = decode(encoder.as_slice(), FrameMode::Ascii7E1);
            let decoded: std::vec::Vec<u8> = events
                .iter()
                .filter_map(|event| match event {
                    BusEvent::Byte(byte) => Some(*byte),
                    _ => None,
                })
                .collect();
            prop_assert_eq!(decoded, bytes);
        }

        #[test]
        fn property_ascii_encode_decode_round_trips_with_run_jitter(
            bytes in proptest::collection::vec(0x20u8..0x7fu8, 0..8),
            jitter_us in -20i64..=20,
        ) {
            let mut runs = [TimedRun::EMPTY; 512];
            let mut encoder = TimedRunEncoder::new(&mut runs);
            append_bytes(&mut encoder, FrameMode::Ascii7E1, &bytes).unwrap();
            append_state(&mut encoder, LineState::Marking, Duration::from_millis(2)).unwrap();

            let mut jittered = Vec::<TimedRun, 512>::new();
            for run in encoder.as_slice() {
                let duration_us = run.duration.as_micros() as i64;
                let adjusted_us = duration_us.saturating_add(jitter_us).max(1) as u64;
                jittered
                    .push(TimedRun::new(
                        run.state,
                        Duration::from_micros(adjusted_us),
                    ))
                    .unwrap();
            }

            let events = decode(jittered.as_slice(), FrameMode::Ascii7E1);
            let decoded: std::vec::Vec<u8> = events
                .iter()
                .filter_map(|event| match event {
                    BusEvent::Byte(byte) => Some(*byte),
                    _ => None,
                })
                .collect();
            prop_assert_eq!(decoded, bytes);
        }

        #[test]
        fn property_binary_encode_decode_round_trips_with_run_jitter(
            bytes in proptest::collection::vec(any::<u8>(), 0..8),
            jitter_us in -20i64..=20,
        ) {
            let mut runs = [TimedRun::EMPTY; 512];
            let mut encoder = TimedRunEncoder::new(&mut runs);
            append_bytes(&mut encoder, FrameMode::Binary8N1, &bytes).unwrap();
            append_state(&mut encoder, LineState::Marking, Duration::from_millis(2)).unwrap();

            let mut jittered = Vec::<TimedRun, 512>::new();
            for run in encoder.as_slice() {
                let duration_us = run.duration.as_micros() as i64;
                let adjusted_us = duration_us.saturating_add(jitter_us).max(1) as u64;
                jittered
                    .push(TimedRun::new(
                        run.state,
                        Duration::from_micros(adjusted_us),
                    ))
                    .unwrap();
            }

            let events = decode(jittered.as_slice(), FrameMode::Binary8N1);
            let decoded: std::vec::Vec<u8> = events
                .iter()
                .filter_map(|event| match event {
                    BusEvent::Byte(byte) => Some(*byte),
                    _ => None,
                })
                .collect();
            prop_assert_eq!(decoded, bytes);
        }
    }
}
