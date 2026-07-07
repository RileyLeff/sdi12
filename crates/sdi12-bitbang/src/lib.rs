//! Generic software-timed SDI-12 bit-bang bus engine.
//!
//! This crate provides a reusable bit-level SDI-12 bus over two small line
//! contracts from `sdi12-bus`:
//!
//! - [`SemanticLine`] drives, releases, and samples SDI-12 [`LineState`] values.
//! - [`Timer`] provides delays and a monotonic timestamp.
//!
//! The adapter handles 1200-baud frame timing, 7E1 packing/unpacking, 8N1 binary
//! mode, recorder break generation, break detection, idle detection, and
//! parity/framing event mapping. It is generic over the physical line backend so
//! Linux GPIO, MCU GPIO/timer code, RP PIO shims, ESP RMT shims, or test fakes
//! can share the same protocol-facing bus behavior.
//!
//! Plain `embedded-hal` digital traits do not include a portable high-Z
//! direction-switching API. The optional [`hal`] helpers therefore only expose a
//! drive-marking release wrapper, suitable for circuits where driving the
//! marking state is the intended released/idle behavior. Use a target-specific
//! [`SemanticLine`] implementation when true input/high-Z release is required.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

#[cfg(test)]
extern crate std;

#[cfg(feature = "std")]
use std::time::{Duration as StdDuration, Instant};

pub use sdi12_bus::line::{GpioLevel, LevelMapping, SemanticLine, Timer};
use sdi12_bus::{
    BIT_TIME_US, BusEvent, BusProvenance, Delay, DetectBreak, DetectIdle, DriveLine, Duration,
    EchoProvenance, ErrorType, Flush, FrameMode, LineState, MonotonicClock, ReadByte, ReleaseLine,
    ReleaseProvenance, SetFrameMode, WaitForEvent, WriteByte,
};

const HALF_BIT_US: u64 = BIT_TIME_US / 2;
const DEFAULT_POLL_US: u64 = BIT_TIME_US / 8;

pub const fn gpio_bus_provenance(release_behavior: ReleaseProvenance) -> BusProvenance {
    BusProvenance::software_gpio(release_behavior)
}

pub const GPIO_INPUT_RELEASE_PROVENANCE: BusProvenance =
    gpio_bus_provenance(ReleaseProvenance::HighImpedance);

pub const GPIO_DRIVE_MARKING_RELEASE_PROVENANCE: BusProvenance =
    gpio_bus_provenance(ReleaseProvenance::DriveMarking);

pub const GPIO_SPLIT_TAP_PROVENANCE: BusProvenance = BusProvenance::new(
    sdi12_bus::TxTimingProvenance::SoftwareTimed,
    sdi12_bus::RxTimingProvenance::SoftwareSampled,
    sdi12_bus::DetectionProvenance::SoftwareMeasured,
    sdi12_bus::DetectionProvenance::SoftwareMeasured,
    ReleaseProvenance::HighImpedance,
    EchoProvenance::Suppressed,
);

pub const BITBANG_TX_PROVENANCE: BusProvenance = BusProvenance::new(
    sdi12_bus::TxTimingProvenance::SoftwareTimed,
    sdi12_bus::RxTimingProvenance::NotSupported,
    sdi12_bus::DetectionProvenance::NotSupported,
    sdi12_bus::DetectionProvenance::NotSupported,
    ReleaseProvenance::DriveMarking,
    EchoProvenance::NotApplicable,
);

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Error<E> {
    Line(E),
    Protocol(sdi12_core::Error),
}

impl<E> From<sdi12_core::Error> for Error<E> {
    fn from(value: sdi12_core::Error) -> Self {
        Self::Protocol(value)
    }
}

#[cfg(feature = "std")]
#[derive(Debug, Clone)]
pub struct StdTimer {
    epoch: Instant,
}

#[cfg(feature = "std")]
impl StdTimer {
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
        }
    }
}

#[cfg(feature = "std")]
impl Default for StdTimer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "std")]
impl Timer for StdTimer {
    fn delay(&mut self, duration: Duration) {
        std::thread::sleep(to_std_duration(duration));
    }

    fn now(&mut self) -> Duration {
        let micros = self.epoch.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
        Duration::from_micros(micros)
    }
}

#[derive(Debug, Clone)]
pub struct GpioBus<L, T> {
    line: L,
    timer: T,
    mode: FrameMode,
    poll_interval: Duration,
    last_stop_sample_at: Option<Duration>,
}

#[cfg(feature = "std")]
pub type StdGpioBus<L> = GpioBus<L, StdTimer>;

#[cfg(feature = "std")]
impl<L> GpioBus<L, StdTimer> {
    pub fn new(line: L) -> Self {
        Self::with_timer(line, StdTimer::new())
    }
}

impl<L, T> GpioBus<L, T> {
    pub fn with_timer(line: L, timer: T) -> Self {
        Self {
            line,
            timer,
            mode: FrameMode::Ascii7E1,
            poll_interval: Duration::from_micros(DEFAULT_POLL_US),
            last_stop_sample_at: None,
        }
    }

    pub fn into_parts(self) -> (L, T) {
        (self.line, self.timer)
    }

    pub fn line_ref(&self) -> &L {
        &self.line
    }

    pub fn line_mut(&mut self) -> &mut L {
        &mut self.line
    }

    pub fn timer_mut(&mut self) -> &mut T {
        &mut self.timer
    }

    pub const fn frame_mode(&self) -> FrameMode {
        self.mode
    }

    pub const fn poll_interval(&self) -> Duration {
        self.poll_interval
    }

    pub fn set_poll_interval(&mut self, interval: Duration) {
        self.poll_interval = if interval.as_micros() == 0 {
            Duration::from_micros(1)
        } else {
            interval
        };
    }
}

impl<L, T> ErrorType for GpioBus<L, T>
where
    L: SemanticLine,
{
    type Error = Error<L::Error>;
}

impl<L, T> SetFrameMode for GpioBus<L, T>
where
    L: SemanticLine,
{
    fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
        self.mode = mode;
        Ok(())
    }
}

impl<L, T> DriveLine for GpioBus<L, T>
where
    L: SemanticLine,
{
    fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
        self.line.drive(state).map_err(Error::Line)
    }
}

impl<L, T> ReleaseLine for GpioBus<L, T>
where
    L: SemanticLine,
{
    fn release_line(&mut self) -> Result<(), Self::Error> {
        self.line.release().map_err(Error::Line)
    }
}

impl<L, T> Delay for GpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
        self.timer.delay(duration);
        Ok(())
    }
}

impl<L, T> MonotonicClock for GpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn now(&mut self) -> Result<Duration, Self::Error> {
        Ok(self.timer.now())
    }
}

impl<L, T> WriteByte for GpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
        let raw = match self.mode {
            FrameMode::Ascii7E1 => sdi12_core::pack_7e1_as_8n1(byte)?,
            FrameMode::PackedAscii7E1Over8N1 | FrameMode::Binary8N1 => byte,
        };
        self.write_8n1(raw)
    }
}

impl<L, T> ReadByte for GpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
        let Some(raw) = self.read_8n1(timeout)? else {
            return Ok(None);
        };
        match self.mode {
            FrameMode::Ascii7E1 => sdi12_core::unpack_7e1_from_8n1(raw)
                .map(Some)
                .map_err(|_| Error::Protocol(sdi12_core::Error::ParityError)),
            FrameMode::PackedAscii7E1Over8N1 | FrameMode::Binary8N1 => Ok(Some(raw)),
        }
    }

    fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
        match self.read_byte(timeout) {
            Ok(Some(byte)) => Ok(BusEvent::Byte(byte)),
            Ok(None) => Ok(BusEvent::Timeout),
            Err(Error::Protocol(sdi12_core::Error::ParityError)) => Ok(BusEvent::ParityError),
            Err(Error::Protocol(sdi12_core::Error::FramingError)) => Ok(BusEvent::FramingError),
            Err(error) => Err(error),
        }
    }
}

impl<L, T> Flush for GpioBus<L, T>
where
    L: SemanticLine,
{
    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<L, T> DetectBreak for GpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn wait_for_break(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
        self.wait_for_run(LineState::Spacing, timeout)
    }
}

impl<L, T> DetectIdle for GpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn wait_for_idle(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
        self.wait_for_run(LineState::Marking, timeout)
    }
}

impl<L, T> WaitForEvent for GpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
        self.read_event(timeout)
    }
}

impl<L, T> GpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn write_8n1(&mut self, raw: u8) -> Result<(), Error<L::Error>> {
        self.drive_bit(false)?;
        for bit in 0..8 {
            self.drive_bit(raw & (1 << bit) != 0)?;
        }
        self.drive_bit(true)
    }

    fn drive_bit(&mut self, bit: bool) -> Result<(), Error<L::Error>> {
        let state = if bit {
            LineState::Marking
        } else {
            LineState::Spacing
        };
        self.line.drive(state).map_err(Error::Line)?;
        self.timer.delay(Duration::from_micros(BIT_TIME_US));
        Ok(())
    }

    fn read_8n1(&mut self, timeout: Duration) -> Result<Option<u8>, Error<L::Error>> {
        let Some(start_edge) = self.wait_for_start_edge(timeout)? else {
            return Ok(None);
        };
        self.last_stop_sample_at = None;
        self.delay_until(bit_center(start_edge, 0));
        if self.line.sample().map_err(Error::Line)? != LineState::Spacing {
            return Err(Error::Protocol(sdi12_core::Error::FramingError));
        }

        let mut raw = 0u8;
        for bit in 0u8..8 {
            self.delay_until(bit_center(start_edge, u64::from(bit) + 1));
            if self.sample_bit()? {
                raw |= 1 << bit;
            }
        }

        self.delay_until(bit_center(start_edge, 9));
        if !self.sample_bit()? {
            return Err(Error::Protocol(sdi12_core::Error::FramingError));
        }
        self.last_stop_sample_at = Some(self.timer.now());
        Ok(Some(raw))
    }

    fn delay_until(&mut self, target: Duration) {
        let now = self.timer.now();
        if now < target {
            self.timer.delay(target.saturating_sub(now));
        }
    }

    fn wait_for_start_edge(
        &mut self,
        timeout: Duration,
    ) -> Result<Option<Duration>, Error<L::Error>> {
        let start = self.timer.now();
        let deadline = start.saturating_add(timeout);
        let mut previous_sample_at = start;
        if self.line.sample().map_err(Error::Line)? == LineState::Spacing {
            if let Some(expected_edge) = self.expected_back_to_back_start_edge() {
                return Ok(Some(expected_edge));
            }
            return Ok(Some(start));
        }

        loop {
            let now = self.timer.now();
            if now >= deadline {
                return Ok(None);
            }
            self.timer.delay(duration_min(
                self.poll_interval,
                deadline.saturating_sub(now),
            ));
            let sample_at = self.timer.now();
            if self.line.sample().map_err(Error::Line)? == LineState::Spacing {
                let poll_span = sample_at.saturating_sub(previous_sample_at);
                let estimated_edge = previous_sample_at
                    .saturating_add(Duration::from_micros(poll_span.as_micros() / 2));
                return Ok(Some(estimated_edge));
            }
            previous_sample_at = sample_at;
        }
    }

    fn expected_back_to_back_start_edge(&mut self) -> Option<Duration> {
        let stop_sample_at = self.last_stop_sample_at?;
        let expected_edge = stop_sample_at.saturating_add(Duration::from_micros(HALF_BIT_US));
        let now = self.timer.now();
        if now >= expected_edge
            && now.saturating_sub(expected_edge) <= Duration::from_micros(BIT_TIME_US)
        {
            Some(expected_edge)
        } else {
            None
        }
    }

    fn sample_bit(&mut self) -> Result<bool, Error<L::Error>> {
        Ok(match self.line.sample().map_err(Error::Line)? {
            LineState::Marking => true,
            LineState::Spacing => false,
        })
    }

    fn wait_for_run(
        &mut self,
        state: LineState,
        timeout: Duration,
    ) -> Result<Option<Duration>, Error<L::Error>> {
        let wait_started_at = self.timer.now();
        let deadline = wait_started_at.saturating_add(timeout);
        let mut previous_sample_at = wait_started_at;
        let mut sample_at = wait_started_at;

        if self.line.sample().map_err(Error::Line)? != state {
            loop {
                let now = self.timer.now();
                if now >= deadline {
                    return Ok(None);
                }
                self.timer.delay(duration_min(
                    self.poll_interval,
                    deadline.saturating_sub(now),
                ));
                sample_at = self.timer.now();
                if self.line.sample().map_err(Error::Line)? == state {
                    break;
                }
                previous_sample_at = sample_at;
            }
        }

        let run_started_at = estimate_transition_midpoint(previous_sample_at, sample_at);
        let mut last_state_sample_at = sample_at;

        loop {
            let now = self.timer.now();
            if now >= deadline {
                return Ok(Some(deadline.saturating_sub(run_started_at)));
            }
            self.timer.delay(duration_min(
                self.poll_interval,
                deadline.saturating_sub(now),
            ));
            let sample_at = self.timer.now();
            if self.line.sample().map_err(Error::Line)? != state {
                let run_ended_at = estimate_transition_midpoint(last_state_sample_at, sample_at);
                return Ok(Some(run_ended_at.saturating_sub(run_started_at)));
            }
            last_state_sample_at = sample_at;
        }
    }
}

fn duration_min(a: Duration, b: Duration) -> Duration {
    if a <= b { a } else { b }
}

fn bit_center(start_edge: Duration, bit_index: u64) -> Duration {
    start_edge.saturating_add(Duration::from_micros(
        bit_index
            .saturating_mul(BIT_TIME_US)
            .saturating_add(HALF_BIT_US),
    ))
}

fn estimate_transition_midpoint(before: Duration, after: Duration) -> Duration {
    before.saturating_add(Duration::from_micros(
        after.saturating_sub(before).as_micros() / 2,
    ))
}

#[cfg(feature = "std")]
fn to_std_duration(duration: Duration) -> StdDuration {
    StdDuration::from_micros(duration.as_micros())
}

#[cfg(feature = "embedded-hal")]
pub mod hal {
    //! Optional helpers for `embedded-hal` digital and delay traits.
    //!
    //! These helpers are intentionally conservative. `embedded-hal` does not
    //! define portable GPIO direction switching or high-Z release, so
    //! [`DriveMarkingLine`] implements release by driving the SDI-12 marking
    //! state. Use it only with an external interface circuit where that is the
    //! intended released/idle condition.

    use super::{GpioLevel, LevelMapping, SemanticLine, Timer};
    use embedded_hal::delay::DelayNs;
    use embedded_hal::digital::{InputPin, OutputPin};
    use sdi12_bus::{Duration, LineState, ReleaseProvenance};

    /// Delay-backed synthetic timer for simple transmit-oriented integrations.
    ///
    /// `now()` returns the sum of requested delays, not an independently
    /// measured hardware timestamp. That is useful for deterministic bit-bang
    /// transmit code, but it under-counts loop overhead and is not appropriate
    /// for measuring externally driven break or idle runs in responder mode. Use
    /// a real monotonic timer backend when receive timing matters.
    #[derive(Debug, Clone)]
    pub struct SyntheticDelayTimer<D> {
        delay: D,
        elapsed: Duration,
    }

    impl<D> SyntheticDelayTimer<D> {
        pub const fn new(delay: D) -> Self {
            Self {
                delay,
                elapsed: Duration::zero(),
            }
        }

        pub fn into_inner(self) -> D {
            self.delay
        }

        pub const fn elapsed(&self) -> Duration {
            self.elapsed
        }
    }

    impl<D> Timer for SyntheticDelayTimer<D>
    where
        D: DelayNs,
    {
        fn delay(&mut self, duration: Duration) {
            delay_micros(&mut self.delay, duration.as_micros());
            self.elapsed = self.elapsed.saturating_add(duration);
        }

        fn now(&mut self) -> Duration {
            self.elapsed
        }
    }

    #[derive(Debug, Clone)]
    pub struct DriveMarkingLine<P> {
        pin: P,
        mapping: LevelMapping,
    }

    impl<P> DriveMarkingLine<P> {
        pub const fn new(pin: P, mapping: LevelMapping) -> Self {
            Self { pin, mapping }
        }

        pub fn into_inner(self) -> P {
            self.pin
        }
    }

    impl<P> SemanticLine for DriveMarkingLine<P>
    where
        P: InputPin + OutputPin,
    {
        type Error = P::Error;

        fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
            set_level(&mut self.pin, self.mapping.level_for_state(state))
        }

        fn release(&mut self) -> Result<(), Self::Error> {
            set_level(
                &mut self.pin,
                self.mapping.level_for_state(LineState::Marking),
            )
        }

        fn sample(&mut self) -> Result<LineState, Self::Error> {
            let level = if self.pin.is_high()? {
                GpioLevel::Active
            } else {
                GpioLevel::Inactive
            };
            Ok(self.mapping.state_for_level(level))
        }

        fn release_behavior(&self) -> ReleaseProvenance {
            ReleaseProvenance::DriveMarking
        }
    }

    pub type EmbeddedHalTxOnlyBus<P, D> =
        super::GpioBus<DriveMarkingLine<P>, SyntheticDelayTimer<D>>;

    pub fn tx_only_bus<P, D>(
        pin: P,
        delay: D,
        mapping: LevelMapping,
    ) -> EmbeddedHalTxOnlyBus<P, D> {
        super::GpioBus::with_timer(
            DriveMarkingLine::new(pin, mapping),
            SyntheticDelayTimer::new(delay),
        )
    }

    fn set_level<P>(pin: &mut P, level: GpioLevel) -> Result<(), P::Error>
    where
        P: OutputPin,
    {
        match level {
            GpioLevel::Active => pin.set_high(),
            GpioLevel::Inactive => pin.set_low(),
        }
    }

    fn delay_micros<D>(delay: &mut D, mut micros: u64)
    where
        D: DelayNs,
    {
        while micros > u64::from(u32::MAX) {
            delay.delay_us(u32::MAX);
            micros -= u64::from(u32::MAX);
        }
        delay.delay_us(micros as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdi12_bus::SendBreak;
    use sdi12_bus::line::{DataDirLine, DirectionPin};
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::convert::Infallible;
    use std::rc::Rc;
    use std::vec::Vec;

    #[derive(Debug, Default)]
    struct MockLine {
        driven: Vec<LineState>,
        released: usize,
        samples: VecDeque<LineState>,
    }

    impl MockLine {
        fn with_samples(samples: impl IntoIterator<Item = LineState>) -> Self {
            Self {
                samples: samples.into_iter().collect(),
                ..Self::default()
            }
        }
    }

    impl SemanticLine for MockLine {
        type Error = Infallible;

        fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
            self.driven.push(state);
            Ok(())
        }

        fn release(&mut self) -> Result<(), Self::Error> {
            self.released += 1;
            Ok(())
        }

        fn sample(&mut self) -> Result<LineState, Self::Error> {
            Ok(self.samples.pop_front().unwrap_or(LineState::Marking))
        }

        fn release_behavior(&self) -> ReleaseProvenance {
            ReleaseProvenance::HighImpedance
        }
    }

    #[derive(Debug, Default)]
    struct MockTimer {
        now: Duration,
        delays: Vec<Duration>,
    }

    impl Timer for MockTimer {
        fn delay(&mut self, duration: Duration) {
            self.delays.push(duration);
            self.now = self.now.saturating_add(duration);
        }

        fn now(&mut self) -> Duration {
            self.now
        }
    }

    #[derive(Debug, Clone, Copy, Eq, PartialEq)]
    enum TraceState {
        Line(LineState),
        Indeterminate,
    }

    #[derive(Debug, Clone, Copy, Eq, PartialEq)]
    struct TracePoint {
        at: Duration,
        state: TraceState,
    }

    #[derive(Debug)]
    struct WireModel {
        now: Duration,
        bus: TraceState,
        trace: Vec<TracePoint>,
        data_output: bool,
        data_state: LineState,
        dir_transmit: bool,
    }

    impl Default for WireModel {
        fn default() -> Self {
            Self {
                now: Duration::zero(),
                bus: TraceState::Line(LineState::Marking),
                trace: Vec::new(),
                data_output: false,
                data_state: LineState::Marking,
                dir_transmit: false,
            }
        }
    }

    impl WireModel {
        fn record_bus(&mut self, state: LineState) {
            self.record_trace_state(TraceState::Line(state));
        }

        fn record_trace_state(&mut self, state: TraceState) {
            if self.bus != state || self.trace.is_empty() {
                self.bus = state;
                self.trace.push(TracePoint {
                    at: self.now,
                    state,
                });
            }
        }

        fn update_data_dir_bus(&mut self) {
            let state = if self.dir_transmit {
                if self.data_output {
                    TraceState::Line(self.data_state)
                } else {
                    TraceState::Indeterminate
                }
            } else {
                TraceState::Line(LineState::Marking)
            };
            self.record_trace_state(state);
        }

        fn trace_without_initial_mark(mut self) -> Vec<TracePoint> {
            if self.trace.first().map(|point| {
                point.at == Duration::zero() && point.state == TraceState::Line(LineState::Marking)
            }) == Some(true)
            {
                self.trace.remove(0);
            }
            self.trace
        }
    }

    #[derive(Debug, Clone)]
    struct TraceTimer {
        wire: Rc<RefCell<WireModel>>,
    }

    impl Timer for TraceTimer {
        fn delay(&mut self, duration: Duration) {
            let mut wire = self.wire.borrow_mut();
            wire.now = wire.now.saturating_add(duration);
        }

        fn now(&mut self) -> Duration {
            self.wire.borrow().now
        }
    }

    #[derive(Debug, Clone)]
    struct PlainTraceLine {
        wire: Rc<RefCell<WireModel>>,
    }

    impl SemanticLine for PlainTraceLine {
        type Error = Infallible;

        fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
            self.wire.borrow_mut().record_bus(state);
            Ok(())
        }

        fn release(&mut self) -> Result<(), Self::Error> {
            self.wire.borrow_mut().record_bus(LineState::Marking);
            Ok(())
        }

        fn sample(&mut self) -> Result<LineState, Self::Error> {
            Ok(match self.wire.borrow().bus {
                TraceState::Line(state) => state,
                TraceState::Indeterminate => LineState::Marking,
            })
        }

        fn release_behavior(&self) -> ReleaseProvenance {
            ReleaseProvenance::HighImpedance
        }
    }

    #[derive(Debug, Clone)]
    struct DataTraceLine {
        wire: Rc<RefCell<WireModel>>,
    }

    impl SemanticLine for DataTraceLine {
        type Error = Infallible;

        fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
            let mut wire = self.wire.borrow_mut();
            wire.data_output = true;
            wire.data_state = state;
            wire.update_data_dir_bus();
            Ok(())
        }

        fn release(&mut self) -> Result<(), Self::Error> {
            let mut wire = self.wire.borrow_mut();
            wire.data_output = false;
            wire.update_data_dir_bus();
            Ok(())
        }

        fn sample(&mut self) -> Result<LineState, Self::Error> {
            Ok(match self.wire.borrow().bus {
                TraceState::Line(state) => state,
                TraceState::Indeterminate => LineState::Marking,
            })
        }

        fn release_behavior(&self) -> ReleaseProvenance {
            ReleaseProvenance::HighImpedance
        }
    }

    #[derive(Debug, Clone)]
    struct DirTracePin {
        wire: Rc<RefCell<WireModel>>,
    }

    impl DirectionPin for DirTracePin {
        type Error = Infallible;

        fn set_transmit(&mut self) -> Result<(), Self::Error> {
            let mut wire = self.wire.borrow_mut();
            wire.dir_transmit = true;
            wire.update_data_dir_bus();
            Ok(())
        }

        fn set_receive(&mut self) -> Result<(), Self::Error> {
            let mut wire = self.wire.borrow_mut();
            wire.dir_transmit = false;
            wire.update_data_dir_bus();
            Ok(())
        }
    }

    fn run_recorder_command<B>(mut bus: B) -> Result<(), B::Error>
    where
        B: SendBreak + Delay + WriteByte + Flush + ReleaseLine + SetFrameMode,
    {
        bus.send_break()?;
        bus.delay(sdi12_bus::RECORDER_FLOWCHART_MARK_BEFORE_COMMAND)?;
        bus.set_frame_mode(FrameMode::Ascii7E1)?;
        bus.write_byte(b'?')?;
        bus.write_byte(b'!')?;
        bus.flush()?;
        bus.release_line()
    }

    #[test]
    fn drive_release_and_clock_capabilities_are_exposed() {
        let mut bus = GpioBus::with_timer(MockLine::default(), MockTimer::default());
        bus.drive_line(LineState::Spacing).unwrap();
        bus.drive_line(LineState::Marking).unwrap();
        bus.release_line().unwrap();
        bus.delay(Duration::from_millis(2)).unwrap();
        assert_eq!(bus.now().unwrap(), Duration::from_millis(2));

        let (line, _) = bus.into_parts();
        assert_eq!(line.driven, [LineState::Spacing, LineState::Marking]);
        assert_eq!(line.released, 1);
    }

    #[test]
    fn data_dir_wire_model_matches_plain_one_pin_bus_waveform() {
        let plain_wire = Rc::new(RefCell::new(WireModel::default()));
        let plain_line = PlainTraceLine {
            wire: Rc::clone(&plain_wire),
        };
        let plain_timer = TraceTimer {
            wire: Rc::clone(&plain_wire),
        };
        let plain_bus = GpioBus::with_timer(plain_line, plain_timer);
        run_recorder_command(plain_bus).unwrap();
        let plain_trace = Rc::try_unwrap(plain_wire)
            .unwrap()
            .into_inner()
            .trace_without_initial_mark();

        let phy_wire = Rc::new(RefCell::new(WireModel::default()));
        let data = DataTraceLine {
            wire: Rc::clone(&phy_wire),
        };
        let dir = DirTracePin {
            wire: Rc::clone(&phy_wire),
        };
        let phy_line = DataDirLine::new(data, dir).unwrap();
        let phy_timer = TraceTimer {
            wire: Rc::clone(&phy_wire),
        };
        let phy_bus = GpioBus::with_timer(phy_line, phy_timer);
        run_recorder_command(phy_bus).unwrap();
        let phy_trace = Rc::try_unwrap(phy_wire)
            .unwrap()
            .into_inner()
            .trace_without_initial_mark();

        assert_eq!(phy_trace, plain_trace);
    }

    #[test]
    fn provenance_reports_software_timed_gpio_capabilities() {
        let provenance = gpio_bus_provenance(ReleaseProvenance::HighImpedance);

        assert_eq!(
            provenance.tx_timing,
            sdi12_bus::TxTimingProvenance::SoftwareTimed
        );
        assert_eq!(
            provenance.rx_timing,
            sdi12_bus::RxTimingProvenance::SoftwareSampled
        );
        assert_eq!(
            provenance.break_detection,
            sdi12_bus::DetectionProvenance::SoftwareMeasured
        );
        assert_eq!(
            provenance.release_behavior,
            ReleaseProvenance::HighImpedance
        );
    }

    #[test]
    fn writes_ascii_as_semantic_7e1_waveform() {
        let mut bus = GpioBus::with_timer(MockLine::default(), MockTimer::default());
        bus.set_frame_mode(FrameMode::Ascii7E1).unwrap();
        bus.write_byte(b'A').unwrap();

        let (line, timer) = bus.into_parts();
        assert_eq!(
            line.driven,
            [
                LineState::Spacing,
                LineState::Marking,
                LineState::Spacing,
                LineState::Spacing,
                LineState::Spacing,
                LineState::Spacing,
                LineState::Spacing,
                LineState::Marking,
                LineState::Spacing,
                LineState::Marking,
            ]
        );
        assert_eq!(timer.delays, [Duration::from_micros(BIT_TIME_US); 10]);
    }

    #[test]
    fn reads_ascii_and_reports_parity_as_bus_event() {
        let valid_a = [
            LineState::Marking,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Marking,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Marking,
            LineState::Spacing,
            LineState::Marking,
        ];
        let mut bus = GpioBus::with_timer(MockLine::with_samples(valid_a), MockTimer::default());
        bus.set_frame_mode(FrameMode::Ascii7E1).unwrap();
        assert_eq!(
            bus.read_byte(Duration::from_millis(10)).unwrap(),
            Some(b'A')
        );

        let bad_parity = [
            LineState::Spacing,
            LineState::Spacing,
            LineState::Marking,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Marking,
            LineState::Marking,
            LineState::Marking,
        ];
        let mut bus = GpioBus::with_timer(MockLine::with_samples(bad_parity), MockTimer::default());
        bus.set_frame_mode(FrameMode::Ascii7E1).unwrap();
        assert_eq!(
            bus.read_event(Duration::from_millis(10)).unwrap(),
            BusEvent::ParityError
        );
    }

    #[test]
    fn reports_framing_error_when_stop_bit_is_spacing() {
        let samples = [
            LineState::Spacing,
            LineState::Spacing,
            LineState::Marking,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Marking,
            LineState::Spacing,
            LineState::Spacing,
        ];
        let mut bus = GpioBus::with_timer(MockLine::with_samples(samples), MockTimer::default());
        bus.set_frame_mode(FrameMode::Ascii7E1).unwrap();
        assert_eq!(
            bus.read_event(Duration::from_millis(10)).unwrap(),
            BusEvent::FramingError
        );
    }

    #[test]
    fn measures_break_and_idle_runs_with_fake_time() {
        let break_samples = [
            LineState::Marking,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Spacing,
            LineState::Marking,
        ];
        let mut bus =
            GpioBus::with_timer(MockLine::with_samples(break_samples), MockTimer::default());
        bus.set_poll_interval(Duration::from_millis(1));
        assert_eq!(
            bus.wait_for_break(Duration::from_millis(20)).unwrap(),
            Some(Duration::from_millis(3))
        );

        let idle_samples = [
            LineState::Spacing,
            LineState::Marking,
            LineState::Marking,
            LineState::Marking,
            LineState::Spacing,
        ];
        let mut bus =
            GpioBus::with_timer(MockLine::with_samples(idle_samples), MockTimer::default());
        bus.set_poll_interval(Duration::from_millis(1));
        assert_eq!(
            bus.wait_for_idle(Duration::from_millis(20)).unwrap(),
            Some(Duration::from_millis(3))
        );
    }

    #[test]
    fn level_mapping_round_trips_semantic_states() {
        let mapping = LevelMapping::ACTIVE_HIGH_SPACING;
        assert_eq!(
            mapping.level_for_state(LineState::Marking),
            GpioLevel::Inactive
        );
        assert_eq!(
            mapping.level_for_state(LineState::Spacing),
            GpioLevel::Active
        );
        assert_eq!(
            mapping.state_for_level(GpioLevel::Inactive),
            LineState::Marking
        );
        assert_eq!(
            mapping.state_for_level(GpioLevel::Active),
            LineState::Spacing
        );

        assert!(LevelMapping::new(GpioLevel::Active, GpioLevel::Active).is_none());
    }

    #[cfg(feature = "embedded-hal")]
    mod embedded_hal_tests {
        use super::*;
        use crate::hal::{DriveMarkingLine, SyntheticDelayTimer, tx_only_bus};
        use embedded_hal::delay::DelayNs;
        use embedded_hal::digital::{ErrorType as HalErrorType, InputPin, OutputPin};
        use sdi12_bus::SendBreak;

        #[derive(Debug, Default)]
        struct MockDelay {
            calls: Vec<u32>,
        }

        impl DelayNs for MockDelay {
            fn delay_ns(&mut self, ns: u32) {
                self.calls.push(ns / 1_000);
            }
        }

        #[test]
        fn synthetic_delay_timer_accumulates_requested_time() {
            let mut timer = SyntheticDelayTimer::new(MockDelay::default());
            timer.delay(Duration::from_micros(7));
            timer.delay(Duration::from_micros(11));

            assert_eq!(timer.elapsed(), Duration::from_micros(18));
            assert_eq!(timer.into_inner().calls, [7, 11]);
        }

        #[derive(Debug, Default)]
        struct MockPin {
            high: bool,
            writes: Vec<bool>,
        }

        impl HalErrorType for MockPin {
            type Error = Infallible;
        }

        impl OutputPin for MockPin {
            fn set_low(&mut self) -> Result<(), Self::Error> {
                self.high = false;
                self.writes.push(false);
                Ok(())
            }

            fn set_high(&mut self) -> Result<(), Self::Error> {
                self.high = true;
                self.writes.push(true);
                Ok(())
            }
        }

        impl InputPin for MockPin {
            fn is_high(&mut self) -> Result<bool, Self::Error> {
                Ok(self.high)
            }

            fn is_low(&mut self) -> Result<bool, Self::Error> {
                Ok(!self.high)
            }
        }

        #[test]
        fn drive_marking_line_maps_drive_release_and_sample() {
            let pin = MockPin::default();
            let mut line = DriveMarkingLine::new(pin, LevelMapping::ACTIVE_HIGH_SPACING);
            line.drive(LineState::Spacing).unwrap();
            assert_eq!(line.sample().unwrap(), LineState::Spacing);
            line.release().unwrap();
            assert_eq!(line.sample().unwrap(), LineState::Marking);

            assert_eq!(line.into_inner().writes, [true, false]);
        }

        #[test]
        fn tx_only_break_drives_spacing_then_marks() {
            let mut bus = tx_only_bus(
                MockPin::default(),
                MockDelay::default(),
                LevelMapping::ACTIVE_HIGH_SPACING,
            );
            bus.send_break().unwrap();
            let (line, timer) = bus.into_parts();

            assert_eq!(line.into_inner().writes, [true, false]);
            assert_eq!(
                timer.into_inner().calls,
                [sdi12_bus::RECORDER_FLOWCHART_BREAK.as_micros() as u32]
            );
        }

        #[test]
        fn tx_only_writes_ascii_as_7e1_negative_logic_waveform() {
            let mut bus = tx_only_bus(
                MockPin::default(),
                MockDelay::default(),
                LevelMapping::ACTIVE_HIGH_SPACING,
            );
            bus.set_frame_mode(FrameMode::Ascii7E1).unwrap();
            bus.write_byte(b'A').unwrap();
            let (line, timer) = bus.into_parts();

            assert_eq!(
                line.into_inner().writes,
                [
                    true,  // start bit, logical 0
                    false, // bit 0
                    true,  // bit 1
                    true,  // bit 2
                    true,  // bit 3
                    true,  // bit 4
                    true,  // bit 5
                    false, // bit 6
                    true,  // even parity bit for two data ones
                    false, // stop bit, logical 1
                ]
            );
            assert_eq!(timer.into_inner().calls, [BIT_TIME_US as u32; 10]);
        }

        #[test]
        fn tx_only_binary_mode_writes_raw_8n1_bits() {
            let mut bus = tx_only_bus(
                MockPin::default(),
                MockDelay::default(),
                LevelMapping::ACTIVE_HIGH_SPACING,
            );
            bus.set_frame_mode(FrameMode::Binary8N1).unwrap();
            bus.write_byte(0x80).unwrap();
            let (line, _) = bus.into_parts();

            assert_eq!(
                line.into_inner().writes,
                [true, true, true, true, true, true, true, true, false, false,]
            );
        }

        #[test]
        fn tx_only_provenance_reports_transmit_only_capabilities() {
            assert_eq!(
                BITBANG_TX_PROVENANCE.tx_timing,
                sdi12_bus::TxTimingProvenance::SoftwareTimed
            );
            assert_eq!(
                BITBANG_TX_PROVENANCE.rx_timing,
                sdi12_bus::RxTimingProvenance::NotSupported
            );
            assert_eq!(
                BITBANG_TX_PROVENANCE.release_behavior,
                ReleaseProvenance::DriveMarking
            );
        }
    }
}
