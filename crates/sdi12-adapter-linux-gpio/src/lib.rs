//! Best-effort Linux GPIO SDI-12 adapter.
//!
//! This crate provides a GPIO bit-banged SDI-12 bus over a semantic line
//! backend: backends drive and sample [`LineState`] values, while this crate
//! handles SDI-12 frame timing, 7E1 packing, break generation, and fake-time
//! tests. It is intended for Linux SBC recorder experiments and bench tools.
//!
//! Linux userspace GPIO timing is not a substitute for hardware validation.
//! Recorder mode is the primary target. Responder mode is exposed through the
//! same bus traits for experimentation, but strict SDI-12 responder compliance
//! depends on the target kernel, GPIO backend, interface circuit, and measured
//! scheduling jitter.

#![deny(unsafe_code)]

use sdi12_bus::{
    BIT_TIME_US, BusEvent, Delay, DetectBreak, DetectIdle, DriveLine, Duration, ErrorType, Flush,
    FrameMode, LineState, MonotonicClock, ReadByte, ReleaseLine, SetFrameMode, WaitForEvent,
    WriteByte,
};
use std::time::{Duration as StdDuration, Instant};

const HALF_BIT_US: u64 = BIT_TIME_US / 2;
const DEFAULT_POLL_US: u64 = BIT_TIME_US / 4;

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

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum GpioLevel {
    Active,
    Inactive,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct LevelMapping {
    marking: GpioLevel,
    spacing: GpioLevel,
}

impl LevelMapping {
    pub const ACTIVE_HIGH_SPACING: Self = Self {
        marking: GpioLevel::Inactive,
        spacing: GpioLevel::Active,
    };

    pub const ACTIVE_HIGH_MARKING: Self = Self {
        marking: GpioLevel::Active,
        spacing: GpioLevel::Inactive,
    };

    pub const fn new(marking: GpioLevel, spacing: GpioLevel) -> Option<Self> {
        if matches!(
            (marking, spacing),
            (GpioLevel::Active, GpioLevel::Inactive) | (GpioLevel::Inactive, GpioLevel::Active)
        ) {
            Some(Self { marking, spacing })
        } else {
            None
        }
    }

    pub const fn level_for_state(self, state: LineState) -> GpioLevel {
        match state {
            LineState::Marking => self.marking,
            LineState::Spacing => self.spacing,
        }
    }

    pub const fn state_for_level(self, level: GpioLevel) -> LineState {
        if matches!(
            (self.marking, level),
            (GpioLevel::Active, GpioLevel::Active) | (GpioLevel::Inactive, GpioLevel::Inactive)
        ) {
            LineState::Marking
        } else {
            LineState::Spacing
        }
    }
}

impl Default for LevelMapping {
    fn default() -> Self {
        Self::ACTIVE_HIGH_SPACING
    }
}

pub trait SemanticLine {
    type Error;

    fn drive(&mut self, state: LineState) -> Result<(), Self::Error>;
    fn release(&mut self) -> Result<(), Self::Error>;
    fn sample(&mut self) -> Result<LineState, Self::Error>;
}

pub trait Timer {
    fn delay(&mut self, duration: Duration);
    fn now(&mut self) -> Duration;
}

#[derive(Debug, Clone)]
pub struct StdTimer {
    epoch: Instant,
}

impl StdTimer {
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
        }
    }
}

impl Default for StdTimer {
    fn default() -> Self {
        Self::new()
    }
}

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
pub struct LinuxGpioBus<L, T = StdTimer> {
    line: L,
    timer: T,
    mode: FrameMode,
    poll_interval: Duration,
}

impl<L> LinuxGpioBus<L, StdTimer> {
    pub fn new(line: L) -> Self {
        Self::with_timer(line, StdTimer::new())
    }
}

impl<L, T> LinuxGpioBus<L, T> {
    pub fn with_timer(line: L, timer: T) -> Self {
        Self {
            line,
            timer,
            mode: FrameMode::Ascii7E1,
            poll_interval: Duration::from_micros(DEFAULT_POLL_US),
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

impl<L, T> ErrorType for LinuxGpioBus<L, T>
where
    L: SemanticLine,
{
    type Error = Error<L::Error>;
}

impl<L, T> SetFrameMode for LinuxGpioBus<L, T>
where
    L: SemanticLine,
{
    fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
        self.mode = mode;
        Ok(())
    }
}

impl<L, T> DriveLine for LinuxGpioBus<L, T>
where
    L: SemanticLine,
{
    fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
        self.line.drive(state).map_err(Error::Line)
    }
}

impl<L, T> ReleaseLine for LinuxGpioBus<L, T>
where
    L: SemanticLine,
{
    fn release_line(&mut self) -> Result<(), Self::Error> {
        self.line.release().map_err(Error::Line)
    }
}

impl<L, T> Delay for LinuxGpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
        self.timer.delay(duration);
        Ok(())
    }
}

impl<L, T> MonotonicClock for LinuxGpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn now(&mut self) -> Result<Duration, Self::Error> {
        Ok(self.timer.now())
    }
}

impl<L, T> WriteByte for LinuxGpioBus<L, T>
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

impl<L, T> ReadByte for LinuxGpioBus<L, T>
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

impl<L, T> Flush for LinuxGpioBus<L, T>
where
    L: SemanticLine,
{
    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<L, T> DetectBreak for LinuxGpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn wait_for_break(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
        self.wait_for_run(LineState::Spacing, timeout)
    }
}

impl<L, T> DetectIdle for LinuxGpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn wait_for_idle(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
        self.wait_for_run(LineState::Marking, timeout)
    }
}

impl<L, T> WaitForEvent for LinuxGpioBus<L, T>
where
    L: SemanticLine,
    T: Timer,
{
    fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
        self.read_event(timeout)
    }
}

impl<L, T> LinuxGpioBus<L, T>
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
        if !self.wait_for_state(LineState::Spacing, timeout)? {
            return Ok(None);
        }

        self.timer
            .delay(Duration::from_micros(BIT_TIME_US + HALF_BIT_US));

        let mut raw = 0u8;
        for bit in 0..8 {
            if self.sample_bit()? {
                raw |= 1 << bit;
            }
            self.timer.delay(Duration::from_micros(BIT_TIME_US));
        }

        if !self.sample_bit()? {
            return Err(Error::Protocol(sdi12_core::Error::FramingError));
        }
        Ok(Some(raw))
    }

    fn sample_bit(&mut self) -> Result<bool, Error<L::Error>> {
        Ok(match self.line.sample().map_err(Error::Line)? {
            LineState::Marking => true,
            LineState::Spacing => false,
        })
    }

    fn wait_for_state(
        &mut self,
        state: LineState,
        timeout: Duration,
    ) -> Result<bool, Error<L::Error>> {
        let deadline = self.timer.now().saturating_add(timeout);
        loop {
            if self.line.sample().map_err(Error::Line)? == state {
                return Ok(true);
            }
            let now = self.timer.now();
            if now >= deadline {
                return Ok(false);
            }
            self.timer.delay(duration_min(
                self.poll_interval,
                deadline.saturating_sub(now),
            ));
        }
    }

    fn wait_for_run(
        &mut self,
        state: LineState,
        timeout: Duration,
    ) -> Result<Option<Duration>, Error<L::Error>> {
        let deadline = self.timer.now().saturating_add(timeout);
        loop {
            if self.line.sample().map_err(Error::Line)? == state {
                break;
            }
            let now = self.timer.now();
            if now >= deadline {
                return Ok(None);
            }
            self.timer.delay(duration_min(
                self.poll_interval,
                deadline.saturating_sub(now),
            ));
        }

        let start = self.timer.now();
        loop {
            let now = self.timer.now();
            if now >= deadline {
                return Ok(Some(now.saturating_sub(start)));
            }
            if self.line.sample().map_err(Error::Line)? != state {
                return Ok(Some(now.saturating_sub(start)));
            }
            self.timer.delay(duration_min(
                self.poll_interval,
                deadline.saturating_sub(now),
            ));
        }
    }
}

fn duration_min(a: Duration, b: Duration) -> Duration {
    if a <= b { a } else { b }
}

fn to_std_duration(duration: Duration) -> StdDuration {
    StdDuration::from_micros(duration.as_micros())
}

#[cfg(target_os = "linux")]
pub mod gpiocdev_backend {
    use super::{GpioLevel, LevelMapping, SemanticLine};
    use gpiocdev::line::{Offset, Value};
    use gpiocdev::request::Config;
    use sdi12_bus::LineState;
    use std::path::PathBuf;

    #[derive(Debug, Clone, Copy, Eq, PartialEq)]
    pub enum ReleaseMode {
        Input,
        DriveMarking,
    }

    impl Default for ReleaseMode {
        fn default() -> Self {
            Self::Input
        }
    }

    #[derive(Debug)]
    pub struct GpiocdevLine {
        request: gpiocdev::Request,
        offset: Offset,
        mapping: LevelMapping,
        release_mode: ReleaseMode,
        output_enabled: bool,
    }

    impl GpiocdevLine {
        pub fn open<P>(
            chip: P,
            offset: Offset,
            mapping: LevelMapping,
            release_mode: ReleaseMode,
        ) -> Result<Self, gpiocdev::Error>
        where
            P: Into<PathBuf>,
        {
            let request = gpiocdev::Request::builder()
                .on_chip(chip)
                .with_consumer("sdi12-adapter-linux-gpio")
                .with_line(offset)
                .as_input()
                .request()?;
            Ok(Self {
                request,
                offset,
                mapping,
                release_mode,
                output_enabled: false,
            })
        }

        pub fn into_request(self) -> gpiocdev::Request {
            self.request
        }

        fn set_output(&mut self, value: Value) -> Result<(), gpiocdev::Error> {
            let mut config = Config::default();
            config.with_line(self.offset).as_output(value);
            self.request.reconfigure(&config)?;
            self.request.set_value(self.offset, value)?;
            self.output_enabled = true;
            Ok(())
        }

        fn set_input(&mut self) -> Result<(), gpiocdev::Error> {
            if !self.output_enabled {
                return Ok(());
            }
            let mut config = Config::default();
            config.with_line(self.offset).as_input();
            self.request.reconfigure(&config)?;
            self.output_enabled = false;
            Ok(())
        }

        fn value_for_state(&self, state: LineState) -> Value {
            value_for_level(self.mapping.level_for_state(state))
        }
    }

    impl SemanticLine for GpiocdevLine {
        type Error = gpiocdev::Error;

        fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
            self.set_output(self.value_for_state(state))
        }

        fn release(&mut self) -> Result<(), Self::Error> {
            match self.release_mode {
                ReleaseMode::Input => self.set_input(),
                ReleaseMode::DriveMarking => {
                    self.set_output(self.value_for_state(LineState::Marking))
                }
            }
        }

        fn sample(&mut self) -> Result<LineState, Self::Error> {
            let level = level_for_value(self.request.value(self.offset)?);
            Ok(self.mapping.state_for_level(level))
        }
    }

    fn value_for_level(level: GpioLevel) -> Value {
        match level {
            GpioLevel::Active => Value::Active,
            GpioLevel::Inactive => Value::Inactive,
        }
    }

    fn level_for_value(value: Value) -> GpioLevel {
        match value {
            Value::Active => GpioLevel::Active,
            Value::Inactive => GpioLevel::Inactive,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::convert::Infallible;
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

    #[test]
    fn drive_release_and_clock_capabilities_are_exposed() {
        let mut bus = LinuxGpioBus::with_timer(MockLine::default(), MockTimer::default());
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
    fn writes_ascii_as_semantic_7e1_waveform() {
        let mut bus = LinuxGpioBus::with_timer(MockLine::default(), MockTimer::default());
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
        let mut bus =
            LinuxGpioBus::with_timer(MockLine::with_samples(valid_a), MockTimer::default());
        bus.set_frame_mode(FrameMode::Ascii7E1).unwrap();
        assert_eq!(
            bus.read_byte(Duration::from_millis(10)).unwrap(),
            Some(b'A')
        );

        let bad_parity = [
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
        let mut bus =
            LinuxGpioBus::with_timer(MockLine::with_samples(bad_parity), MockTimer::default());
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
        let mut bus =
            LinuxGpioBus::with_timer(MockLine::with_samples(samples), MockTimer::default());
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
            LinuxGpioBus::with_timer(MockLine::with_samples(break_samples), MockTimer::default());
        bus.set_poll_interval(Duration::from_millis(1));
        assert_eq!(
            bus.wait_for_break(Duration::from_millis(20)).unwrap(),
            Some(Duration::from_millis(2))
        );

        let idle_samples = [
            LineState::Spacing,
            LineState::Marking,
            LineState::Marking,
            LineState::Marking,
            LineState::Spacing,
        ];
        let mut bus =
            LinuxGpioBus::with_timer(MockLine::with_samples(idle_samples), MockTimer::default());
        bus.set_poll_interval(Duration::from_millis(1));
        assert_eq!(
            bus.wait_for_idle(Duration::from_millis(20)).unwrap(),
            Some(Duration::from_millis(2))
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
}
