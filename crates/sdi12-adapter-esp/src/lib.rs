//! ESP32-family SDI-12 adapter bring-up crate.
//!
//! ESP targets may use a timer-backed GPIO bitbang bus, UART plus GPIO/timer
//! support, packed 8N1 UART framing, RMT-assisted waveforms, or a combination
//! of those pieces. This crate is the opt-in family boundary for ESP SDI-12
//! support. It records compile-checked target profiles and validation steps
//! without claiming that a generic ESP UART or RMT channel is already a
//! compliant SDI-12 bus.
//!
//! Current ESP32-S3 status:
//! - GPIO bitbang recorder/sensor: owned-board protocol smoke passed.
//! - RMT-TX/GPIO-RX recorder/sensor: owned-board protocol smoke passed on the
//!   rev B open-drain pull-up harness and was re-benched after the receive
//!   boundary refactor.
//! - RMT-TX/UART-RX recorder: owned-board protocol smoke passed on the rev B
//!   harness after the receive-boundary refactor.
//! - RMT-RX edge capture: probe firmware captures real edges and feeds them
//!   into the host-tested `EdgeDecoder`, but current owned-board captures lose
//!   the final pulse code before idle in steady state; RMT-RX remains
//!   probe/evidence tooling, not a production sensor-role adapter.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

pub use sdi12_adapter_gpio::{GpioBus, LevelMapping, SemanticLine, Timer};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum EspBoard {
    Esp32S3Wroom1,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum EspBackend {
    UartGpioTimer {
        uart: &'static str,
        timer: &'static str,
    },
    RmtUartRx {
        rmt_channel: &'static str,
        uart: &'static str,
    },
    PackedUartGpioTimer {
        uart: &'static str,
        timer: &'static str,
    },
    RmtGpio {
        rmt_channel: &'static str,
    },
    TimerGpioBitbang {
        timer: &'static str,
    },
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Role {
    Recorder,
    Sensor,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum EspUartFrameMode {
    Ascii7E1,
    Binary8N1,
}

impl EspUartFrameMode {
    pub const fn baudrate(self) -> u32 {
        sdi12_bus::BAUD_RATE
    }

    pub const fn data_bits(self) -> u8 {
        match self {
            Self::Ascii7E1 => 7,
            Self::Binary8N1 => 8,
        }
    }

    pub const fn uses_even_parity(self) -> bool {
        match self {
            Self::Ascii7E1 => true,
            Self::Binary8N1 => false,
        }
    }

    pub const fn stop_bits(self) -> u8 {
        1
    }
}

pub const fn uart_fifo_read_timeout(start_deadline: sdi12_bus::Duration) -> sdi12_bus::Duration {
    sdi12_bus::byte_completion_timeout(start_deadline)
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct EspProfile {
    pub board: EspBoard,
    pub backend: EspBackend,
    pub data_pin: &'static str,
    pub role: Role,
}

pub type EspBringupBus<L, T> = GpioBus<L, T>;

#[cfg(all(
    any(target_arch = "xtensa", target_arch = "riscv32"),
    feature = "esp-hal-gpio"
))]
pub mod esp_hal_gpio {
    use core::convert::Infallible;

    use esp_hal::{
        delay::Delay,
        gpio::{Flex, InputConfig, Level, OutputConfig, Pin, Pull},
        time::Instant,
    };
    use sdi12_adapter_gpio::{GpioBus, GpioLevel, LevelMapping, SemanticLine, Timer};
    use sdi12_bus::{Duration, LineState};

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum ReleaseMode {
        Input { pull: Pull },
        DriveMarking,
    }

    impl ReleaseMode {
        pub const fn input_floating() -> Self {
            Self::Input { pull: Pull::None }
        }
    }

    pub struct EspHalLine<'d> {
        pin: Flex<'d>,
        mapping: LevelMapping,
        active_level: Level,
        output_config: OutputConfig,
        release_mode: ReleaseMode,
    }

    impl<'d> EspHalLine<'d> {
        pub fn new(
            pin: impl Pin + 'd,
            mapping: LevelMapping,
            active_level: Level,
            output_config: OutputConfig,
            release_mode: ReleaseMode,
        ) -> Self {
            let mut line = Self {
                pin: Flex::new(pin),
                mapping,
                active_level,
                output_config,
                release_mode,
            };
            let _ = line.release();
            line
        }

        pub fn input_release_active_high(
            pin: impl Pin + 'd,
            mapping: LevelMapping,
            output_config: OutputConfig,
        ) -> Self {
            Self::new(
                pin,
                mapping,
                Level::High,
                output_config,
                ReleaseMode::input_floating(),
            )
        }

        pub fn into_inner(self) -> Flex<'d> {
            self.pin
        }

        pub const fn mapping(&self) -> LevelMapping {
            self.mapping
        }

        pub const fn active_level(&self) -> Level {
            self.active_level
        }

        pub const fn release_mode(&self) -> ReleaseMode {
            self.release_mode
        }

        fn output_level(&self, level: GpioLevel) -> Level {
            match (level, self.active_level) {
                (GpioLevel::Active, Level::High) | (GpioLevel::Inactive, Level::Low) => Level::High,
                (GpioLevel::Active, Level::Low) | (GpioLevel::Inactive, Level::High) => Level::Low,
            }
        }

        fn sampled_level(&self) -> GpioLevel {
            let high = self.pin.is_high();
            match (high, self.active_level) {
                (true, Level::High) | (false, Level::Low) => GpioLevel::Active,
                (true, Level::Low) | (false, Level::High) => GpioLevel::Inactive,
            }
        }
    }

    impl SemanticLine for EspHalLine<'_> {
        type Error = Infallible;

        fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
            let level = self.output_level(self.mapping.level_for_state(state));
            self.pin.set_level(level);
            self.pin.apply_output_config(&self.output_config);
            self.pin.set_input_enable(true);
            self.pin.set_output_enable(true);
            Ok(())
        }

        fn release(&mut self) -> Result<(), Self::Error> {
            match self.release_mode {
                ReleaseMode::Input { pull } => {
                    self.pin.set_output_enable(false);
                    self.pin
                        .apply_input_config(&InputConfig::default().with_pull(pull));
                    self.pin.set_input_enable(true);
                }
                ReleaseMode::DriveMarking => {
                    let level = self.output_level(self.mapping.level_for_state(LineState::Marking));
                    self.pin.set_level(level);
                    self.pin.apply_output_config(&self.output_config);
                    self.pin.set_input_enable(true);
                    self.pin.set_output_enable(true);
                }
            }
            Ok(())
        }

        fn sample(&mut self) -> Result<LineState, Self::Error> {
            Ok(self.mapping.state_for_level(self.sampled_level()))
        }
    }

    #[derive(Default, Clone, Copy)]
    pub struct EspHalDelayTimer {
        delay: Delay,
    }

    impl Timer for EspHalDelayTimer {
        fn delay(&mut self, duration: Duration) {
            self.delay
                .delay(esp_hal::time::Duration::from_micros(duration.as_micros()));
        }

        fn now(&mut self) -> Duration {
            Duration::from_micros(Instant::now().duration_since_epoch().as_micros())
        }
    }

    pub type EspHalGpioBus<'d> = GpioBus<EspHalLine<'d>, EspHalDelayTimer>;

    pub fn gpio_bitbang_bus<'d>(
        pin: impl Pin + 'd,
        mapping: LevelMapping,
        active_level: Level,
        output_config: OutputConfig,
        release_mode: ReleaseMode,
    ) -> EspHalGpioBus<'d> {
        GpioBus::with_timer(
            EspHalLine::new(pin, mapping, active_level, output_config, release_mode),
            EspHalDelayTimer {
                delay: Delay::new(),
            },
        )
    }
}

pub const ESP_RMT_TICK_HZ: u32 = 1_000_000;
pub const ESP_RMT_TICK_US: u32 = 1;
pub const ESP_RMT_BIT_TICKS: u16 = sdi12_bus::BIT_TIME_US as u16;
pub const ESP_RMT_RECORDER_BREAK_TICKS: u16 =
    sdi12_bus::RECORDER_FLOWCHART_BREAK.as_micros() as u16;
pub const ESP_RMT_MARK_BEFORE_COMMAND_TICKS: u16 =
    sdi12_bus::MARK_BEFORE_COMMAND.as_micros() as u16;
pub const ESP_RMT_RECORDER_COMMAND_MARK_TICKS: u16 =
    sdi12_bus::RECORDER_FLOWCHART_MARK_BEFORE_COMMAND.as_micros() as u16;
pub const ESP_RMT_SENSOR_RESPONSE_MARK_TICKS: u16 =
    sdi12_bus::SENSOR_FLOWCHART_MARK_BEFORE_RESPONSE.as_micros() as u16;
pub const ESP_RMT_BREAK_RECOGNIZE_ALWAYS_TICKS: u16 =
    sdi12_bus::BREAK_RECOGNIZE_ALWAYS.as_micros() as u16;
pub const ESP_RMT_MAX_PULSE_TICKS: u16 = 0x7fff;
pub const ESP_RMT_BYTE_HALF_PULSES: usize = 10;
pub const ESP_RMT_RECORDER_COMMAND_PREFIX_HALF_PULSES: usize = 2;
pub const ESP_RMT_SENSOR_RESPONSE_PREFIX_HALF_PULSES: usize = 1;

pub const fn rmt_ticks_from_duration(duration: sdi12_bus::Duration) -> u64 {
    duration.as_micros()
}

const _: () = assert!(sdi12_bus::BIT_TIME_US <= u16::MAX as u64);
const _: () = assert!(sdi12_bus::RECORDER_FLOWCHART_BREAK.as_micros() <= u16::MAX as u64);
const _: () = assert!(sdi12_bus::MARK_BEFORE_COMMAND.as_micros() <= u16::MAX as u64);
const _: () =
    assert!(sdi12_bus::RECORDER_FLOWCHART_MARK_BEFORE_COMMAND.as_micros() <= u16::MAX as u64);
const _: () =
    assert!(sdi12_bus::SENSOR_FLOWCHART_MARK_BEFORE_RESPONSE.as_micros() <= u16::MAX as u64);
const _: () = assert!(sdi12_bus::BREAK_RECOGNIZE_ALWAYS.as_micros() <= u16::MAX as u64);

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RmtLevel {
    Low,
    High,
}

impl RmtLevel {
    pub const fn is_high(self) -> bool {
        matches!(self, Self::High)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RmtLineLevels {
    pub marking: RmtLevel,
    pub spacing: RmtLevel,
}

impl RmtLineLevels {
    pub const ACTIVE_HIGH_SPACING: Self = Self {
        marking: RmtLevel::Low,
        spacing: RmtLevel::High,
    };

    pub const ACTIVE_HIGH_MARKING: Self = Self {
        marking: RmtLevel::High,
        spacing: RmtLevel::Low,
    };

    pub const fn level_for_state(self, state: sdi12_bus::LineState) -> RmtLevel {
        match state {
            sdi12_bus::LineState::Marking => self.marking,
            sdi12_bus::LineState::Spacing => self.spacing,
        }
    }

    pub const fn state_for_level(self, level: RmtLevel) -> sdi12_bus::LineState {
        if level.is_high() == self.marking.is_high() {
            sdi12_bus::LineState::Marking
        } else {
            sdi12_bus::LineState::Spacing
        }
    }
}

impl Default for RmtLineLevels {
    fn default() -> Self {
        Self::ACTIVE_HIGH_SPACING
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RmtHalfPulse {
    pub level: RmtLevel,
    pub ticks: u16,
}

impl RmtHalfPulse {
    pub const fn new(level: RmtLevel, ticks: u16) -> Self {
        Self { level, ticks }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RmtSymbol {
    pub level1: RmtLevel,
    pub length1: u16,
    pub level2: RmtLevel,
    pub length2: u16,
}

impl RmtSymbol {
    pub const END: Self = Self {
        level1: RmtLevel::Low,
        length1: 0,
        level2: RmtLevel::Low,
        length2: 0,
    };

    pub const fn new(level1: RmtLevel, length1: u16, level2: RmtLevel, length2: u16) -> Self {
        Self {
            level1,
            length1,
            level2,
            length2,
        }
    }

    pub const fn from_first(half: RmtHalfPulse) -> Self {
        Self {
            level1: half.level,
            length1: half.ticks,
            level2: RmtLevel::Low,
            length2: 0,
        }
    }

    pub const fn is_end_marker(self) -> bool {
        self.length1 == 0 || self.length2 == 0
    }
}

impl Default for RmtSymbol {
    fn default() -> Self {
        Self::END
    }
}

pub const fn rmt_symbols_for_half_pulses(half_pulses: usize) -> usize {
    half_pulses.div_ceil(2) + 1
}

pub const fn rmt_symbols_for_payload_bytes(payload_bytes: usize) -> usize {
    rmt_symbols_for_half_pulses(payload_bytes.saturating_mul(ESP_RMT_BYTE_HALF_PULSES))
}

pub const fn rmt_symbols_for_recorder_command_bytes(command_bytes: usize) -> usize {
    rmt_symbols_for_half_pulses(
        ESP_RMT_RECORDER_COMMAND_PREFIX_HALF_PULSES
            .saturating_add(command_bytes.saturating_mul(ESP_RMT_BYTE_HALF_PULSES)),
    )
}

pub const fn rmt_symbols_for_sensor_response_bytes(response_bytes: usize) -> usize {
    rmt_symbols_for_half_pulses(
        ESP_RMT_SENSOR_RESPONSE_PREFIX_HALF_PULSES
            .saturating_add(response_bytes.saturating_mul(ESP_RMT_BYTE_HALF_PULSES)),
    )
}

pub const fn rmt_max_finishable_half_pulses(symbols: usize) -> usize {
    symbols.saturating_sub(1).saturating_mul(2)
}

pub const fn rmt_max_state_ticks_for_symbols(symbols: usize) -> u64 {
    (rmt_max_finishable_half_pulses(symbols) as u64).saturating_mul(ESP_RMT_MAX_PULSE_TICKS as u64)
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RmtEncodeError {
    BufferTooSmall,
    PulseTooLong,
    Protocol(sdi12_bus::protocol::Error),
}

impl From<sdi12_bus::protocol::Error> for RmtEncodeError {
    fn from(value: sdi12_bus::protocol::Error) -> Self {
        Self::Protocol(value)
    }
}

fn map_waveform_encode_error(
    error: sdi12_waveform::WaveformEncodeError<RmtEncodeError>,
) -> RmtEncodeError {
    match error {
        sdi12_waveform::WaveformEncodeError::Sink(error) => error,
        sdi12_waveform::WaveformEncodeError::Protocol(error) => RmtEncodeError::Protocol(error),
    }
}

pub struct RmtSymbolEncoder<'a> {
    levels: RmtLineLevels,
    symbols: &'a mut [RmtSymbol],
    half_pulses: usize,
}

impl<'a> RmtSymbolEncoder<'a> {
    pub fn new(levels: RmtLineLevels, symbols: &'a mut [RmtSymbol]) -> Self {
        for symbol in symbols.iter_mut() {
            *symbol = RmtSymbol::END;
        }
        Self::resume(levels, symbols, 0)
    }

    pub fn resume(levels: RmtLineLevels, symbols: &'a mut [RmtSymbol], half_pulses: usize) -> Self {
        Self {
            levels,
            symbols,
            half_pulses,
        }
    }

    pub const fn half_pulses(&self) -> usize {
        self.half_pulses
    }

    pub fn append_state(
        &mut self,
        state: sdi12_bus::LineState,
        ticks: u16,
    ) -> Result<(), RmtEncodeError> {
        self.append_state_ticks(state, u64::from(ticks))
    }

    pub fn append_state_ticks(
        &mut self,
        state: sdi12_bus::LineState,
        ticks: u64,
    ) -> Result<(), RmtEncodeError> {
        let level = self.levels.level_for_state(state);
        self.with_rollback(|encoder| encoder.append_level_inner(level, ticks))
    }

    pub fn append_bit(&mut self, bit: bool) -> Result<(), RmtEncodeError> {
        self.with_rollback(|encoder| {
            sdi12_waveform::append_bit(encoder, bit).map_err(map_waveform_encode_error)
        })
    }

    pub fn append_8n1(&mut self, raw: u8) -> Result<(), RmtEncodeError> {
        self.with_rollback(|encoder| {
            sdi12_waveform::append_8n1_frame(encoder, raw).map_err(map_waveform_encode_error)
        })
    }

    pub fn append_byte(
        &mut self,
        mode: sdi12_bus::FrameMode,
        byte: u8,
    ) -> Result<(), RmtEncodeError> {
        self.with_rollback(|encoder| {
            sdi12_waveform::append_byte(encoder, mode, byte).map_err(map_waveform_encode_error)
        })
    }

    pub fn append_bytes(
        &mut self,
        mode: sdi12_bus::FrameMode,
        bytes: &[u8],
    ) -> Result<(), RmtEncodeError> {
        self.with_rollback(|encoder| {
            sdi12_waveform::append_bytes(encoder, mode, bytes).map_err(map_waveform_encode_error)
        })
    }

    pub fn finish(self) -> Result<usize, RmtEncodeError> {
        if self.half_pulses == 0 {
            return Err(RmtEncodeError::BufferTooSmall);
        }

        let used_symbols = self.half_pulses.div_ceil(2);
        if self.half_pulses % 2 != 0 {
            let Some(last) = self.symbols.get_mut(used_symbols - 1) else {
                return Err(RmtEncodeError::BufferTooSmall);
            };
            last.level2 = last.level1;
            last.length2 = 1;
        }

        let Some(end) = self.symbols.get_mut(used_symbols) else {
            return Err(RmtEncodeError::BufferTooSmall);
        };
        *end = RmtSymbol::END;
        Ok(used_symbols + 1)
    }

    fn append_level_inner(
        &mut self,
        level: RmtLevel,
        mut ticks: u64,
    ) -> Result<(), RmtEncodeError> {
        if ticks == 0 {
            return Ok(());
        }

        while ticks > 0 {
            let chunk = ticks.min(u64::from(ESP_RMT_MAX_PULSE_TICKS)) as u16;
            if !self.try_extend_last(level, chunk)? {
                self.push_half(RmtHalfPulse::new(level, chunk))?;
            }
            ticks -= u64::from(chunk);
        }
        self.ensure_finishable()
    }

    fn with_rollback<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, RmtEncodeError>,
    ) -> Result<T, RmtEncodeError> {
        let start_half_pulses = self.half_pulses;
        let first_touched = start_half_pulses.saturating_sub(1) / 2;
        let first_touched_symbol = self.symbols.get(first_touched).copied();

        let result = f(self);
        if result.is_err() {
            self.half_pulses = start_half_pulses;
            if let Some(symbol) = first_touched_symbol {
                self.symbols[first_touched] = symbol;
            }
            for symbol in self
                .symbols
                .iter_mut()
                .skip(first_touched.saturating_add(1))
            {
                *symbol = RmtSymbol::END;
            }
        }
        result
    }

    fn ensure_finishable(&self) -> Result<(), RmtEncodeError> {
        if rmt_symbols_for_half_pulses(self.half_pulses) <= self.symbols.len() {
            Ok(())
        } else {
            Err(RmtEncodeError::BufferTooSmall)
        }
    }

    fn try_extend_last(&mut self, level: RmtLevel, ticks: u16) -> Result<bool, RmtEncodeError> {
        if self.half_pulses == 0 {
            return Ok(false);
        }

        let half_index = self.half_pulses - 1;
        let symbol = &mut self.symbols[half_index / 2];
        let (last_level, last_ticks) = if half_index % 2 == 0 {
            (symbol.level1, &mut symbol.length1)
        } else {
            (symbol.level2, &mut symbol.length2)
        };

        if last_level != level {
            return Ok(false);
        }

        let Some(next_ticks) = last_ticks.checked_add(ticks) else {
            return Err(RmtEncodeError::PulseTooLong);
        };
        if next_ticks > ESP_RMT_MAX_PULSE_TICKS {
            return Ok(false);
        }

        *last_ticks = next_ticks;
        Ok(true)
    }

    fn push_half(&mut self, half: RmtHalfPulse) -> Result<(), RmtEncodeError> {
        let symbol_index = self.half_pulses / 2;
        let Some(symbol) = self.symbols.get_mut(symbol_index) else {
            return Err(RmtEncodeError::BufferTooSmall);
        };

        if self.half_pulses % 2 == 0 {
            *symbol = RmtSymbol::from_first(half);
        } else {
            symbol.level2 = half.level;
            symbol.length2 = half.ticks;
        }

        self.half_pulses += 1;
        Ok(())
    }
}

impl sdi12_waveform::TimedRunSink for RmtSymbolEncoder<'_> {
    type Error = RmtEncodeError;

    fn push_run(
        &mut self,
        state: sdi12_bus::LineState,
        duration: sdi12_bus::Duration,
    ) -> Result<(), Self::Error> {
        self.append_state_ticks(state, rmt_ticks_from_duration(duration))
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ExpectedRmtEcho<const SYMBOLS: usize> {
    symbols: [RmtSymbol; SYMBOLS],
    half_pulses: usize,
    truncated: bool,
}

impl<const SYMBOLS: usize> ExpectedRmtEcho<SYMBOLS> {
    pub const fn new() -> Self {
        Self {
            symbols: [RmtSymbol::END; SYMBOLS],
            half_pulses: 0,
            truncated: false,
        }
    }

    pub fn clear(&mut self) {
        self.half_pulses = 0;
        self.truncated = false;
        for symbol in self.symbols.iter_mut() {
            *symbol = RmtSymbol::END;
        }
    }

    pub const fn is_empty(&self) -> bool {
        self.half_pulses == 0
    }

    pub const fn half_pulses(&self) -> usize {
        self.half_pulses
    }

    pub const fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn symbols(&self) -> &[RmtSymbol] {
        if SYMBOLS == 0 {
            &self.symbols[..0]
        } else if self.half_pulses == 0 {
            &self.symbols[..1]
        } else {
            let count = rmt_symbols_for_half_pulses(self.half_pulses).min(SYMBOLS);
            &self.symbols[..count]
        }
    }

    pub fn record_symbols(&mut self, levels: RmtLineLevels, symbols: &[RmtSymbol]) {
        for symbol in symbols {
            if symbol.length1 == 0 {
                break;
            }
            if self
                .record_half(levels, RmtHalfPulse::new(symbol.level1, symbol.length1))
                .is_err()
            {
                self.truncated = true;
                break;
            }

            if symbol.length2 == 0 {
                break;
            }
            if self
                .record_half(levels, RmtHalfPulse::new(symbol.level2, symbol.length2))
                .is_err()
            {
                self.truncated = true;
                break;
            }
        }

        self.finish_symbols(levels);
    }

    fn record_half(
        &mut self,
        levels: RmtLineLevels,
        half: RmtHalfPulse,
    ) -> Result<(), RmtEncodeError> {
        if SYMBOLS == 0 {
            return Err(RmtEncodeError::BufferTooSmall);
        }

        let mut encoder = RmtSymbolEncoder::resume(levels, &mut self.symbols, self.half_pulses);
        encoder.append_state_ticks(levels.state_for_level(half.level), u64::from(half.ticks))?;
        self.half_pulses = encoder.half_pulses();
        Ok(())
    }

    fn finish_symbols(&mut self, levels: RmtLineLevels) {
        if self.half_pulses == 0 {
            if let Some(first) = self.symbols.first_mut() {
                *first = RmtSymbol::END;
            }
            return;
        }

        if RmtSymbolEncoder::resume(levels, &mut self.symbols, self.half_pulses)
            .finish()
            .is_err()
        {
            self.truncated = true;
        }
    }
}

impl<const SYMBOLS: usize> Default for ExpectedRmtEcho<SYMBOLS> {
    fn default() -> Self {
        Self::new()
    }
}

pub fn encode_recorder_wake_symbols(
    levels: RmtLineLevels,
    out: &mut [RmtSymbol],
) -> Result<usize, RmtEncodeError> {
    let mut encoder = RmtSymbolEncoder::new(levels, out);
    sdi12_waveform::encode_recorder_wake(&mut encoder).map_err(map_waveform_encode_error)?;
    encoder.finish()
}

pub fn encode_recorder_command_symbols(
    levels: RmtLineLevels,
    command: &[u8],
    out: &mut [RmtSymbol],
) -> Result<usize, RmtEncodeError> {
    let mut encoder = RmtSymbolEncoder::new(levels, out);
    sdi12_waveform::encode_recorder_command(&mut encoder, command)
        .map_err(map_waveform_encode_error)?;
    encoder.finish()
}

pub fn encode_sensor_response_symbols(
    levels: RmtLineLevels,
    mode: sdi12_bus::FrameMode,
    response: &[u8],
    out: &mut [RmtSymbol],
) -> Result<usize, RmtEncodeError> {
    let mut encoder = RmtSymbolEncoder::new(levels, out);
    sdi12_waveform::encode_sensor_response(&mut encoder, mode, response)
        .map_err(map_waveform_encode_error)?;
    encoder.finish()
}

pub type EdgeRun = sdi12_waveform::TimedRun;
pub type EdgeDecoder = sdi12_waveform::EdgeDecoder<128>;
pub type EdgeDecodeError<E> = sdi12_waveform::EdgeDecodeError<E>;

pub const fn edge_run_from_rmt_half(
    levels: RmtLineLevels,
    half: RmtHalfPulse,
    tick_micros: u64,
) -> EdgeRun {
    EdgeRun::new(
        levels.state_for_level(half.level),
        sdi12_bus::Duration::from_micros((half.ticks as u64).saturating_mul(tick_micros)),
    )
}

pub fn feed_rmt_half_to_edge_decoder<const RUNS: usize, E>(
    decoder: &mut sdi12_waveform::EdgeDecoder<RUNS>,
    levels: RmtLineLevels,
    half: RmtHalfPulse,
    tick_micros: u64,
    emit: impl FnMut(sdi12_bus::BusEvent) -> Result<(), E>,
) -> Result<(), sdi12_waveform::EdgeDecodeError<E>> {
    let run = edge_run_from_rmt_half(levels, half, tick_micros);
    decoder.feed_run(run.state, run.duration, emit)
}

/// Finish an ESP RMT RX capture that ended because the SDI-12 line returned to
/// marking idle.
///
/// ESP RMT RX may omit the final idle half-pulse from the captured symbols. The
/// terminal marking run must still be supplied to the edge decoder so a final
/// stop bit can be sampled. This cannot reconstruct a data pulse that RMT RX
/// failed to report before the terminal idle run.
pub fn finish_rmt_rx_capture<const RUNS: usize, E>(
    decoder: &mut sdi12_waveform::EdgeDecoder<RUNS>,
    terminal_idle: sdi12_bus::Duration,
    emit: impl FnMut(sdi12_bus::BusEvent) -> Result<(), E>,
) -> Result<(), sdi12_waveform::EdgeDecodeError<E>> {
    decoder.feed_run(sdi12_bus::LineState::Marking, terminal_idle, emit)
}

#[cfg(all(
    any(target_arch = "xtensa", target_arch = "riscv32"),
    feature = "esp-hal-uart"
))]
pub mod esp_hal_uart {
    use super::EspUartFrameMode;
    use esp_hal::{
        Blocking,
        uart::{Config, ConfigError, DataBits, Parity, RxError, StopBits, Uart},
    };
    use sdi12_adapter_gpio::Timer;
    use sdi12_bus::{
        BusEvent, Delay, Duration, ErrorType, Flush, FrameMode, MonotonicClock, ReadByte,
        ReleaseLine, SetFrameMode, WaitForEvent,
    };

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum EspUartRxBusError {
        Config(ConfigError),
        Rx(RxError),
    }

    pub fn config_for_frame_mode(mode: EspUartFrameMode) -> Config {
        let config = Config::default()
            .with_baudrate(mode.baudrate())
            .with_stop_bits(StopBits::_1);

        match mode {
            EspUartFrameMode::Ascii7E1 => config
                .with_data_bits(DataBits::_7)
                .with_parity(Parity::Even),
            EspUartFrameMode::Binary8N1 => config
                .with_data_bits(DataBits::_8)
                .with_parity(Parity::None),
        }
    }

    pub fn ascii_7e1_config() -> Config {
        config_for_frame_mode(EspUartFrameMode::Ascii7E1)
    }

    pub fn binary_8n1_config() -> Config {
        config_for_frame_mode(EspUartFrameMode::Binary8N1)
    }

    pub fn hardware_frame_mode(mode: FrameMode) -> EspUartFrameMode {
        match mode {
            FrameMode::Ascii7E1 => EspUartFrameMode::Ascii7E1,
            FrameMode::PackedAscii7E1Over8N1 | FrameMode::Binary8N1 => EspUartFrameMode::Binary8N1,
        }
    }

    pub fn config_for_bus_frame_mode(mode: FrameMode) -> Config {
        config_for_frame_mode(hardware_frame_mode(mode))
    }

    pub struct EspUartRxBus<'d, T> {
        uart: Uart<'d, Blocking>,
        timer: T,
        mode: FrameMode,
        poll_interval: Duration,
    }

    impl<'d, T> EspUartRxBus<'d, T> {
        pub fn new(uart: Uart<'d, Blocking>, timer: T) -> Self {
            Self {
                uart,
                timer,
                mode: FrameMode::Ascii7E1,
                poll_interval: Duration::from_micros(sdi12_bus::BIT_TIME_US / 16),
            }
        }

        pub fn into_parts(self) -> (Uart<'d, Blocking>, T) {
            (self.uart, self.timer)
        }

        pub const fn frame_mode(&self) -> FrameMode {
            self.mode
        }

        pub const fn poll_interval(&self) -> Duration {
            self.poll_interval
        }

        pub fn set_poll_interval(&mut self, poll_interval: Duration) {
            self.poll_interval = poll_interval;
        }

        fn clear_rx_state(&mut self) -> Result<(), EspUartRxBusError> {
            const DRAIN_BUF_LEN: usize = 16;
            const DRAIN_ITERATIONS: usize = 16;

            let _ = self.uart.check_for_rx_errors();
            let mut buf = [0u8; DRAIN_BUF_LEN];
            for _ in 0..DRAIN_ITERATIONS {
                match self.uart.read_buffered(&mut buf) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(_) => {
                        let _ = self.uart.check_for_rx_errors();
                    }
                }
            }
            Ok(())
        }

        fn rx_error_event(error: RxError) -> BusEvent {
            match error {
                RxError::ParityMismatch => BusEvent::ParityError,
                RxError::FrameFormatViolated
                | RxError::GlitchOccurred
                | RxError::FifoOverflowed => BusEvent::FramingError,
                _ => BusEvent::FramingError,
            }
        }
    }

    impl<T> ErrorType for EspUartRxBus<'_, T> {
        type Error = EspUartRxBusError;
    }

    impl<T> SetFrameMode for EspUartRxBus<'_, T> {
        fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
            if self.mode == mode {
                return Ok(());
            }
            self.uart
                .apply_config(&config_for_bus_frame_mode(mode))
                .map_err(EspUartRxBusError::Config)?;
            self.mode = mode;
            Ok(())
        }
    }

    impl<T> ReleaseLine for EspUartRxBus<'_, T> {
        fn release_line(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    impl<T> Delay for EspUartRxBus<'_, T>
    where
        T: Timer,
    {
        fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
            self.timer.delay(duration);
            Ok(())
        }
    }

    impl<T> MonotonicClock for EspUartRxBus<'_, T>
    where
        T: Timer,
    {
        fn now(&mut self) -> Result<Duration, Self::Error> {
            Ok(self.timer.now())
        }
    }

    impl<T> ReadByte for EspUartRxBus<'_, T>
    where
        T: Timer,
    {
        fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
            let deadline = self
                .timer
                .now()
                .saturating_add(super::uart_fifo_read_timeout(timeout));
            let mut buf = [0u8; 1];

            loop {
                match self.uart.read_buffered(&mut buf) {
                    Ok(0) => {}
                    Ok(_) => return Ok(Some(buf[0])),
                    Err(error) => return Err(EspUartRxBusError::Rx(error)),
                }

                let now = self.timer.now();
                if now >= deadline {
                    return Ok(None);
                }
                let remaining = deadline.saturating_sub(now);
                self.timer.delay(remaining.min(self.poll_interval));
            }
        }

        fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            let deadline = self
                .timer
                .now()
                .saturating_add(super::uart_fifo_read_timeout(timeout));
            let mut buf = [0u8; 1];

            loop {
                match self.uart.read_buffered(&mut buf) {
                    Ok(0) => {}
                    Ok(_) => return Ok(BusEvent::Byte(buf[0])),
                    Err(error) => return Ok(Self::rx_error_event(error)),
                }

                let now = self.timer.now();
                if now >= deadline {
                    return Ok(BusEvent::Timeout);
                }
                let remaining = deadline.saturating_sub(now);
                self.timer.delay(remaining.min(self.poll_interval));
            }
        }
    }

    impl<T> Flush for EspUartRxBus<'_, T> {
        fn flush(&mut self) -> Result<(), Self::Error> {
            self.clear_rx_state()
        }
    }

    impl<T> WaitForEvent for EspUartRxBus<'_, T>
    where
        T: Timer,
    {
        fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            self.read_event(timeout)
        }
    }
}

#[cfg(all(
    any(target_arch = "xtensa", target_arch = "riscv32"),
    feature = "esp-hal-rmt"
))]
pub mod esp_hal_rmt {
    use esp_hal::{
        Blocking,
        gpio::Level,
        rmt::{Channel, Error as HalRmtError, PulseCode, RxChannelConfig, Tx, TxChannelConfig},
    };
    use sdi12_bus::{
        BusEvent, Delay, DetectBreak, DetectIdle, DriveLine, Duration, ErrorType, Flush, FrameMode,
        LineState, MonotonicClock, ReadByte, ReleaseLine, SetFrameMode, WaitForEvent, WriteByte,
    };

    use super::{
        ESP_RMT_BREAK_RECOGNIZE_ALWAYS_TICKS, ESP_RMT_MARK_BEFORE_COMMAND_TICKS,
        ESP_RMT_RECORDER_BREAK_TICKS, ExpectedRmtEcho, RmtEncodeError, RmtLevel, RmtLineLevels,
        RmtSymbol, RmtSymbolEncoder, rmt_max_state_ticks_for_symbols, rmt_symbols_for_half_pulses,
    };

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum EspRmtTxBusError<E> {
        Inner(E),
        Encode(RmtEncodeError),
        Rmt(HalRmtError),
        ChannelTaken,
    }

    impl<E> From<RmtEncodeError> for EspRmtTxBusError<E> {
        fn from(value: RmtEncodeError) -> Self {
            Self::Encode(value)
        }
    }

    pub struct EspRmtTxBus<'d, R, const SYMBOLS: usize> {
        tx: Option<Channel<'d, Blocking, Tx>>,
        inner: R,
        levels: RmtLineLevels,
        mode: FrameMode,
        symbols: [RmtSymbol; SYMBOLS],
        pulse_codes: [PulseCode; SYMBOLS],
        expected_echo: ExpectedRmtEcho<SYMBOLS>,
        half_pulses: usize,
        pending_drive: Option<LineState>,
        pending_rx_mode: Option<FrameMode>,
        rx_needs_flush: bool,
    }

    impl<'d, R, const SYMBOLS: usize> EspRmtTxBus<'d, R, SYMBOLS> {
        pub fn new_unprimed(
            tx: Channel<'d, Blocking, Tx>,
            inner: R,
            levels: RmtLineLevels,
        ) -> Self {
            Self {
                tx: Some(tx),
                inner,
                levels,
                mode: FrameMode::Ascii7E1,
                symbols: [RmtSymbol::END; SYMBOLS],
                pulse_codes: [PulseCode::end_marker(); SYMBOLS],
                expected_echo: ExpectedRmtEcho::new(),
                half_pulses: 0,
                pending_drive: None,
                pending_rx_mode: Some(FrameMode::Ascii7E1),
                rx_needs_flush: false,
            }
        }

        pub fn try_new_released(
            tx: Channel<'d, Blocking, Tx>,
            inner: R,
            levels: RmtLineLevels,
        ) -> Result<Self, EspRmtTxBusError<R::Error>>
        where
            R: ErrorType,
        {
            let mut bus = Self::new_unprimed(tx, inner, levels);
            bus.prime_released()?;
            Ok(bus)
        }

        pub fn into_parts(self) -> (Channel<'d, Blocking, Tx>, R) {
            (
                self.tx
                    .expect("RMT TX channel should be present outside active transactions"),
                self.inner,
            )
        }

        pub const fn frame_mode(&self) -> FrameMode {
            self.mode
        }

        pub fn expected_local_waveform(&self) -> &[RmtSymbol] {
            self.expected_echo.symbols()
        }

        pub const fn expected_local_waveform_half_pulses(&self) -> usize {
            self.expected_echo.half_pulses()
        }

        pub const fn expected_local_waveform_truncated(&self) -> bool {
            self.expected_echo.truncated()
        }

        pub fn clear_expected_local_waveform(&mut self) {
            self.expected_echo.clear();
        }

        pub fn inner_ref(&self) -> &R {
            &self.inner
        }

        pub fn inner_mut(&mut self) -> &mut R {
            &mut self.inner
        }

        pub fn prime_released(&mut self) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: ErrorType,
        {
            self.flush()?;
            if SYMBOLS < 2 {
                return Err(EspRmtTxBusError::Encode(RmtEncodeError::BufferTooSmall));
            }
            let marking = level_from_rmt(self.levels.level_for_state(LineState::Marking));
            self.pulse_codes[0] = PulseCode::new(marking, 1, marking, 1);
            self.pulse_codes[1] = PulseCode::end_marker();
            self.transmit_pulse_codes(2)?;
            self.reset_tx_buffer();
            self.expected_echo.clear();
            Ok(())
        }

        pub fn prepare_rx_after_local_tx(&mut self) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: Flush + SetFrameMode,
        {
            if self.half_pulses > 0 {
                self.flush()?;
            }
            if let Some(mode) = self.pending_rx_mode.take() {
                self.inner
                    .set_frame_mode(mode)
                    .map_err(EspRmtTxBusError::Inner)?;
            }
            if self.rx_needs_flush {
                self.inner.flush().map_err(EspRmtTxBusError::Inner)?;
                self.rx_needs_flush = false;
            }
            Ok(())
        }

        fn begin_local_tx_if_prepared(&mut self) {
            if self.half_pulses == 0 && !self.rx_needs_flush {
                self.expected_echo.clear();
            }
        }

        fn append_pending_state(
            &mut self,
            duration: Duration,
        ) -> Result<bool, EspRmtTxBusError<R::Error>>
        where
            R: ErrorType,
        {
            let Some(state) = self.pending_drive else {
                return Ok(false);
            };
            self.begin_local_tx_if_prepared();
            let mut encoder =
                RmtSymbolEncoder::resume(self.levels, &mut self.symbols, self.half_pulses);
            encoder.append_state_ticks(state, rmt_ticks_from_duration(duration))?;
            ensure_finishable::<R::Error, SYMBOLS>(encoder.half_pulses())?;
            self.half_pulses = encoder.half_pulses();
            Ok(true)
        }

        fn append_pending_state_chunked(
            &mut self,
            duration: Duration,
        ) -> Result<bool, EspRmtTxBusError<R::Error>>
        where
            R: ErrorType,
        {
            if self.pending_drive.is_none() {
                return Ok(false);
            }

            let max_chunk_ticks = rmt_max_state_ticks_for_symbols(SYMBOLS);
            if max_chunk_ticks == 0 {
                return Err(EspRmtTxBusError::Encode(RmtEncodeError::BufferTooSmall));
            }

            let mut remaining = duration.as_micros();
            while remaining > 0 {
                let chunk = remaining.min(max_chunk_ticks);
                match self.append_pending_state(Duration::from_micros(chunk)) {
                    Ok(true) => {
                        remaining -= chunk;
                        if remaining > 0 {
                            self.flush()?;
                        }
                    }
                    Err(EspRmtTxBusError::Encode(RmtEncodeError::BufferTooSmall))
                        if self.half_pulses > 0 =>
                    {
                        self.flush()?;
                    }
                    Err(error) => return Err(error),
                    Ok(false) => return Ok(false),
                }
            }
            Ok(true)
        }

        fn append_byte(&mut self, byte: u8) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: ErrorType,
        {
            self.begin_local_tx_if_prepared();
            self.pending_drive = None;
            let mut encoder =
                RmtSymbolEncoder::resume(self.levels, &mut self.symbols, self.half_pulses);
            encoder.append_byte(self.mode, byte)?;
            ensure_finishable::<R::Error, SYMBOLS>(encoder.half_pulses())?;
            self.half_pulses = encoder.half_pulses();
            Ok(())
        }

        fn append_byte_or_flush(&mut self, byte: u8) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: ErrorType,
        {
            match self.append_byte(byte) {
                Err(EspRmtTxBusError::Encode(RmtEncodeError::BufferTooSmall))
                    if self.half_pulses > 0 =>
                {
                    self.flush()?;
                    self.append_byte(byte)
                }
                result => result,
            }
        }

        fn reset_tx_buffer(&mut self) {
            self.half_pulses = 0;
            self.pending_drive = None;
            for symbol in self.symbols.iter_mut() {
                *symbol = RmtSymbol::END;
            }
            for pulse_code in self.pulse_codes.iter_mut() {
                *pulse_code = PulseCode::end_marker();
            }
        }

        fn transmit_pulse_codes(
            &mut self,
            symbol_count: usize,
        ) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: ErrorType,
        {
            let tx = self.tx.take().ok_or(EspRmtTxBusError::ChannelTaken)?;
            let transaction = match tx.transmit(&self.pulse_codes[..symbol_count]) {
                Ok(transaction) => transaction,
                Err((error, tx)) => {
                    self.tx = Some(tx);
                    return Err(EspRmtTxBusError::Rmt(error));
                }
            };

            match transaction.wait() {
                Ok(tx) => {
                    self.expected_echo
                        .record_symbols(self.levels, &self.symbols[..symbol_count]);
                    self.tx = Some(tx);
                    self.rx_needs_flush = true;
                    Ok(())
                }
                Err((error, tx)) => {
                    self.tx = Some(tx);
                    Err(EspRmtTxBusError::Rmt(error))
                }
            }
        }
    }

    impl<R, const SYMBOLS: usize> ErrorType for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ErrorType,
    {
        type Error = EspRmtTxBusError<R::Error>;
    }

    impl<R, const SYMBOLS: usize> SetFrameMode for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ErrorType,
    {
        fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
            self.mode = mode;
            self.pending_rx_mode = Some(mode);
            Ok(())
        }
    }

    impl<R, const SYMBOLS: usize> DriveLine for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ErrorType,
    {
        fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
            self.pending_drive = Some(state);
            Ok(())
        }
    }

    impl<R, const SYMBOLS: usize> ReleaseLine for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ReleaseLine + Flush + SetFrameMode,
    {
        fn release_line(&mut self) -> Result<(), Self::Error> {
            self.prepare_rx_after_local_tx()?;
            self.inner.release_line().map_err(EspRmtTxBusError::Inner)
        }
    }

    impl<R, const SYMBOLS: usize> Delay for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: Delay,
    {
        fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
            match self.append_pending_state_chunked(duration) {
                Ok(true) => Ok(()),
                Err(error) => Err(error),
                Ok(false) => self.inner.delay(duration).map_err(EspRmtTxBusError::Inner),
            }
        }
    }

    impl<R, const SYMBOLS: usize> MonotonicClock for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: MonotonicClock,
    {
        fn now(&mut self) -> Result<Duration, Self::Error> {
            self.inner.now().map_err(EspRmtTxBusError::Inner)
        }
    }

    impl<R, const SYMBOLS: usize> WriteByte for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ErrorType,
    {
        fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
            self.append_byte_or_flush(byte)
        }
    }

    impl<R, const SYMBOLS: usize> ReadByte for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ReadByte + Flush + SetFrameMode,
    {
        fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
            self.prepare_rx_after_local_tx()?;
            self.inner
                .read_byte(timeout)
                .map_err(EspRmtTxBusError::Inner)
        }

        fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            self.prepare_rx_after_local_tx()?;
            self.inner
                .read_event(timeout)
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    impl<R, const SYMBOLS: usize> Flush for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ErrorType,
    {
        fn flush(&mut self) -> Result<(), Self::Error> {
            if self.half_pulses == 0 {
                Ok(())
            } else {
                let result = (|| {
                    let encoder =
                        RmtSymbolEncoder::resume(self.levels, &mut self.symbols, self.half_pulses);
                    let symbol_count = encoder.finish()?;
                    copy_symbols_as_pulse_codes(
                        &self.symbols[..symbol_count],
                        &mut self.pulse_codes,
                    )?;
                    self.transmit_pulse_codes(symbol_count)
                })();
                self.reset_tx_buffer();
                result
            }
        }
    }

    impl<R, const SYMBOLS: usize> DetectBreak for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: DetectBreak + Flush + SetFrameMode,
    {
        fn wait_for_break(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
            self.prepare_rx_after_local_tx()?;
            self.inner
                .wait_for_break(timeout)
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    impl<R, const SYMBOLS: usize> DetectIdle for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: DetectIdle + Flush + SetFrameMode,
    {
        fn wait_for_idle(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
            self.prepare_rx_after_local_tx()?;
            self.inner
                .wait_for_idle(timeout)
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    impl<R, const SYMBOLS: usize> WaitForEvent for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: WaitForEvent + Flush + SetFrameMode,
    {
        fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            self.prepare_rx_after_local_tx()?;
            self.inner
                .wait_for_event(timeout)
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    fn ensure_finishable<E, const SYMBOLS: usize>(
        half_pulses: usize,
    ) -> Result<(), EspRmtTxBusError<E>> {
        if rmt_symbols_for_half_pulses(half_pulses) <= SYMBOLS {
            Ok(())
        } else {
            Err(EspRmtTxBusError::Encode(RmtEncodeError::BufferTooSmall))
        }
    }

    fn rmt_ticks_from_duration(duration: Duration) -> u64 {
        duration.as_micros()
    }

    /// Push-pull single-driver TX configuration for line probes and standalone
    /// waveform captures. Shared SDI-12 buses should use
    /// [`tx_open_drain_channel_config`] so released marking is not an active
    /// contention source.
    pub fn tx_channel_config() -> TxChannelConfig {
        tx_push_pull_probe_channel_config()
    }

    pub fn tx_push_pull_probe_channel_config() -> TxChannelConfig {
        TxChannelConfig::default()
            .with_clk_divider(1)
            .with_idle_output(false)
            .with_carrier_modulation(false)
    }

    pub fn tx_open_drain_channel_config() -> TxChannelConfig {
        TxChannelConfig::default()
            .with_clk_divider(1)
            .with_idle_output_level(Level::High)
            .with_idle_output(true)
            .with_carrier_modulation(false)
    }

    pub fn rx_break_detector_config() -> RxChannelConfig {
        RxChannelConfig::default()
            .with_clk_divider(1)
            .with_idle_threshold(ESP_RMT_BREAK_RECOGNIZE_ALWAYS_TICKS)
    }

    pub fn recorder_break_and_mark_pulses(
        spacing_level: Level,
        marking_level: Level,
    ) -> [PulseCode; 2] {
        [
            PulseCode::new(
                spacing_level,
                ESP_RMT_RECORDER_BREAK_TICKS,
                marking_level,
                ESP_RMT_MARK_BEFORE_COMMAND_TICKS,
            ),
            PulseCode::end_marker(),
        ]
    }

    pub const fn level_from_rmt(level: RmtLevel) -> Level {
        if level.is_high() {
            Level::High
        } else {
            Level::Low
        }
    }

    pub const fn pulse_code_from_symbol(symbol: RmtSymbol) -> PulseCode {
        PulseCode::new(
            level_from_rmt(symbol.level1),
            symbol.length1,
            level_from_rmt(symbol.level2),
            symbol.length2,
        )
    }

    pub fn copy_symbols_as_pulse_codes(
        symbols: &[RmtSymbol],
        out: &mut [PulseCode],
    ) -> Result<usize, RmtEncodeError> {
        if out.len() < symbols.len() {
            return Err(RmtEncodeError::BufferTooSmall);
        }
        for (src, dst) in symbols.iter().zip(out.iter_mut()) {
            *dst = pulse_code_from_symbol(*src);
        }
        Ok(symbols.len())
    }

    pub fn encode_recorder_command_pulse_codes(
        levels: RmtLineLevels,
        command: &[u8],
        symbols: &mut [RmtSymbol],
        pulse_codes: &mut [PulseCode],
    ) -> Result<usize, RmtEncodeError> {
        let symbol_count = super::encode_recorder_command_symbols(levels, command, symbols)?;
        copy_symbols_as_pulse_codes(&symbols[..symbol_count], pulse_codes)
    }

    pub fn encode_sensor_response_pulse_codes(
        levels: RmtLineLevels,
        mode: sdi12_bus::FrameMode,
        response: &[u8],
        symbols: &mut [RmtSymbol],
        pulse_codes: &mut [PulseCode],
    ) -> Result<usize, RmtEncodeError> {
        let symbol_count = super::encode_sensor_response_symbols(levels, mode, response, symbols)?;
        copy_symbols_as_pulse_codes(&symbols[..symbol_count], pulse_codes)
    }
}

impl EspProfile {
    pub const fn new(
        board: EspBoard,
        backend: EspBackend,
        data_pin: &'static str,
        role: Role,
    ) -> Self {
        Self {
            board,
            backend,
            data_pin,
            role,
        }
    }

    pub const fn esp32_s3_wroom1_recorder(
        data_pin: &'static str,
        rmt_channel: &'static str,
    ) -> Self {
        Self::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::RmtGpio { rmt_channel },
            data_pin,
            Role::Recorder,
        )
    }

    pub const fn esp32_s3_wroom1_sensor(data_pin: &'static str, rmt_channel: &'static str) -> Self {
        Self::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::RmtGpio { rmt_channel },
            data_pin,
            Role::Sensor,
        )
    }

    pub const fn esp32_s3_wroom1_uart_recorder(
        uart: &'static str,
        data_pin: &'static str,
        timer: &'static str,
    ) -> Self {
        Self::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::UartGpioTimer { uart, timer },
            data_pin,
            Role::Recorder,
        )
    }

    pub const fn esp32_s3_wroom1_rmt_uart_recorder(
        data_pin: &'static str,
        rmt_channel: &'static str,
        uart: &'static str,
    ) -> Self {
        Self::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::RmtUartRx { rmt_channel, uart },
            data_pin,
            Role::Recorder,
        )
    }

    pub const fn esp32_s3_wroom1_uart_sensor(
        uart: &'static str,
        data_pin: &'static str,
        timer: &'static str,
    ) -> Self {
        Self::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::UartGpioTimer { uart, timer },
            data_pin,
            Role::Sensor,
        )
    }

    pub const fn esp32_s3_wroom1_gpio_recorder(
        data_pin: &'static str,
        timer: &'static str,
    ) -> Self {
        Self::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::TimerGpioBitbang { timer },
            data_pin,
            Role::Recorder,
        )
    }

    pub const fn esp32_s3_wroom1_gpio_sensor(data_pin: &'static str, timer: &'static str) -> Self {
        Self::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::TimerGpioBitbang { timer },
            data_pin,
            Role::Sensor,
        )
    }
}

#[cfg(feature = "evidence")]
impl EspProfile {
    pub const fn evidence_board(self) -> sdi12_bringup::evidence::BoardFamily<'static> {
        match self.board {
            EspBoard::Esp32S3Wroom1 => sdi12_bringup::evidence::BoardFamily::Esp32S3Wroom1,
        }
    }

    pub const fn evidence_role(self) -> sdi12_bringup::evidence::HardwareRole {
        match self.role {
            Role::Recorder => sdi12_bringup::evidence::HardwareRole::Recorder,
            Role::Sensor => sdi12_bringup::evidence::HardwareRole::Sensor,
        }
    }

    pub const fn evidence_target_triple(self) -> &'static str {
        match self.board {
            EspBoard::Esp32S3Wroom1 => "xtensa-esp32s3-none-elf",
        }
    }

    pub const fn evidence_backend(self) -> &'static str {
        match self.backend {
            EspBackend::UartGpioTimer { .. } => "UART/GPIO/timer",
            EspBackend::RmtUartRx { .. } => "RMT/UART-RX",
            EspBackend::PackedUartGpioTimer { .. } => "packed UART/GPIO/timer",
            EspBackend::RmtGpio { .. } => "RMT/GPIO",
            EspBackend::TimerGpioBitbang { .. } => "timer/GPIO bitbang",
        }
    }

    pub const fn evidence_backend_detail(self) -> sdi12_bringup::evidence::BackendDetail<'static> {
        match self.backend {
            EspBackend::UartGpioTimer { uart, timer } => {
                sdi12_bringup::evidence::BackendDetail::EspUartGpioTimer { uart, timer }
            }
            EspBackend::RmtUartRx { rmt_channel, uart } => {
                sdi12_bringup::evidence::BackendDetail::EspRmtUartRx { rmt_channel, uart }
            }
            EspBackend::PackedUartGpioTimer { uart, timer } => {
                sdi12_bringup::evidence::BackendDetail::EspPackedUartGpioTimer { uart, timer }
            }
            EspBackend::RmtGpio { rmt_channel } => {
                sdi12_bringup::evidence::BackendDetail::EspRmtGpio { rmt_channel }
            }
            EspBackend::TimerGpioBitbang { timer } => {
                sdi12_bringup::evidence::BackendDetail::EspTimerGpioBitbang { timer }
            }
        }
    }

    pub const fn evidence_capabilities(self) -> sdi12_bus::BusProvenance {
        match self.backend {
            EspBackend::UartGpioTimer { .. } | EspBackend::PackedUartGpioTimer { .. } => {
                sdi12_bus::BusProvenance::byte_stream(sdi12_bus::EchoProvenance::Drained)
            }
            EspBackend::RmtUartRx { .. } => sdi12_bus::BusProvenance::new(
                sdi12_bus::TxTimingProvenance::HardwareWaveform,
                sdi12_bus::RxTimingProvenance::PeripheralByte,
                sdi12_bus::DetectionProvenance::NotSupported,
                sdi12_bus::DetectionProvenance::NotSupported,
                sdi12_bus::ReleaseProvenance::HighImpedance,
                sdi12_bus::EchoProvenance::Drained,
            ),
            EspBackend::RmtGpio { .. } => sdi12_bus::BusProvenance::new(
                sdi12_bus::TxTimingProvenance::HardwareWaveform,
                sdi12_bus::RxTimingProvenance::SoftwareSampled,
                sdi12_bus::DetectionProvenance::SoftwareMeasured,
                sdi12_bus::DetectionProvenance::SoftwareMeasured,
                sdi12_bus::ReleaseProvenance::HighImpedance,
                sdi12_bus::EchoProvenance::Suppressed,
            ),
            EspBackend::TimerGpioBitbang { .. } => {
                sdi12_adapter_gpio::GPIO_INPUT_RELEASE_PROVENANCE
            }
        }
    }

    pub const fn evidence_profile(
        self,
        label: &'static str,
        interface_circuit: &'static str,
        counterpart: sdi12_bringup::evidence::Counterpart<'static>,
    ) -> sdi12_bringup::evidence::HardwareProfile<'static> {
        sdi12_bringup::evidence::HardwareProfile::new(
            label,
            self.evidence_board(),
            self.evidence_role(),
            "sdi12-adapter-esp",
        )
        .with_backend(self.evidence_backend())
        .with_backend_detail(self.evidence_backend_detail())
        .with_target_triple(self.evidence_target_triple())
        .with_data_pin(self.data_pin)
        .with_interface_circuit(interface_circuit)
        .with_counterpart(counterpart)
        .with_capabilities(self.evidence_capabilities())
    }

    pub const fn recorder_hil_case(
        self,
        label: &'static str,
        interface_circuit: &'static str,
        counterpart: sdi12_bringup::evidence::Counterpart<'static>,
        options: sdi12_bringup::RecorderSmokeOptions,
    ) -> sdi12_bringup::evidence::RecorderHilCase<'static> {
        sdi12_bringup::evidence::RecorderHilCase::new(
            self.evidence_profile(label, interface_circuit, counterpart),
            options,
        )
    }

    pub const fn demo_sensor_hil_case(
        self,
        label: &'static str,
        interface_circuit: &'static str,
        counterpart: sdi12_bringup::evidence::Counterpart<'static>,
    ) -> sdi12_bringup::evidence::SensorHilCase<'static> {
        sdi12_bringup::evidence::SensorHilCase::new(self.evidence_profile(
            label,
            interface_circuit,
            counterpart,
        ))
    }
}

pub const VALIDATION_STEPS: &[&str] = &[
    "target-check esp-hal UART config for SDI-12 ASCII 7E1 and binary 8N1",
    "target-check esp-hal RMT config and pulse-code types for break/mark timing",
    "target-check RMT-TX/GPIO-RX recorder and sensor firmware with a separate receive tap",
    "validate UART 1200-baud 7E1 support or choose packed 8N1",
    "bench RMT-TX recorder against GPIO sensor before RMT-TX sensor pairings",
    "capture RMT or GPIO break generation and release timing",
    "capture ESP RMT RX edge streams through the shared EdgeDecoder before promoting RMT-RX",
    "capture ASCII and high-volume binary frame timing",
    "verify parity/framing event handling or documented retry fallback",
    "validate responder break/idle detection under interrupt load",
    "verify protocol line release through the selected owned-board harness",
];

#[cfg(all(test, feature = "evidence"))]
mod evidence_tests {
    use super::*;
    use sdi12_bringup::evidence::{
        BoardFamily, BringupEvidence, Counterpart, EvidenceField, HardwareRole,
    };
    use sdi12_core::Address;

    #[test]
    fn esp_profile_maps_to_shared_hardware_evidence_profile() {
        let profile = EspProfile::esp32_s3_wroom1_recorder("GPIO4", "RMT0").evidence_profile(
            "esp recorder",
            "bench interface rev A",
            Counterpart::KnownGoodSensor("bench sensor"),
        );

        assert_eq!(profile.board, BoardFamily::Esp32S3Wroom1);
        assert_eq!(profile.role, HardwareRole::Recorder);
        assert_eq!(profile.adapter_crate, "sdi12-adapter-esp");
        assert_eq!(profile.backend, Some("RMT/GPIO"));
        assert_eq!(
            profile.backend_detail,
            Some(sdi12_bringup::evidence::BackendDetail::EspRmtGpio {
                rmt_channel: "RMT0"
            })
        );
        assert_eq!(profile.target_triple, Some("xtensa-esp32s3-none-elf"));
        assert_eq!(profile.data_pin, Some("GPIO4"));
        assert_eq!(profile.interface_circuit, Some("bench interface rev A"));
        assert_eq!(
            profile.capabilities.tx_timing,
            sdi12_bus::TxTimingProvenance::HardwareWaveform
        );
        assert_eq!(
            profile.capabilities.rx_timing,
            sdi12_bus::RxTimingProvenance::SoftwareSampled
        );
    }

    #[test]
    fn esp_backend_detail_matches_uart_backend_variants() {
        let uart = EspProfile::esp32_s3_wroom1_uart_sensor("UART1", "GPIO5", "TIMG0")
            .evidence_profile(
                "esp uart sensor",
                "bench interface rev A",
                Counterpart::KnownGoodRecorder("bench recorder"),
            );
        let packed = EspProfile::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::PackedUartGpioTimer {
                uart: "UART2",
                timer: "TIMG1",
            },
            "GPIO6",
            Role::Recorder,
        )
        .evidence_profile(
            "esp packed recorder",
            "bench interface rev A",
            Counterpart::KnownGoodSensor("bench sensor"),
        );

        assert_eq!(uart.backend, Some("UART/GPIO/timer"));
        assert_eq!(
            uart.backend_detail,
            Some(sdi12_bringup::evidence::BackendDetail::EspUartGpioTimer {
                uart: "UART1",
                timer: "TIMG0",
            })
        );
        assert_eq!(packed.backend, Some("packed UART/GPIO/timer"));
        assert_eq!(
            packed.backend_detail,
            Some(
                sdi12_bringup::evidence::BackendDetail::EspPackedUartGpioTimer {
                    uart: "UART2",
                    timer: "TIMG1",
                },
            )
        );
    }

    #[test]
    fn esp_rmt_uart_profile_reports_composed_capabilities() {
        let profile =
            EspProfile::esp32_s3_wroom1_rmt_uart_recorder("GPIO4 TX / GPIO5 RX", "RMT0", "UART1")
                .evidence_profile(
                    "esp rmt uart recorder",
                    "bench interface rev B",
                    Counterpart::KnownGoodSensor("esp sensor"),
                );

        assert_eq!(profile.backend, Some("RMT/UART-RX"));
        assert_eq!(
            profile.backend_detail,
            Some(sdi12_bringup::evidence::BackendDetail::EspRmtUartRx {
                rmt_channel: "RMT0",
                uart: "UART1",
            })
        );
        assert_eq!(
            profile.capabilities,
            sdi12_bus::BusProvenance::new(
                sdi12_bus::TxTimingProvenance::HardwareWaveform,
                sdi12_bus::RxTimingProvenance::PeripheralByte,
                sdi12_bus::DetectionProvenance::NotSupported,
                sdi12_bus::DetectionProvenance::NotSupported,
                sdi12_bus::ReleaseProvenance::HighImpedance,
                sdi12_bus::EchoProvenance::Drained,
            )
        );
    }

    #[test]
    fn esp_gpio_profile_constructors_use_timer_bitbang_backend() {
        let recorder = EspProfile::esp32_s3_wroom1_gpio_recorder("GPIO4", "esp-hal Delay")
            .evidence_profile(
                "esp gpio recorder",
                "bench interface rev A",
                Counterpart::KnownGoodSensor("bench sensor"),
            );
        let sensor = EspProfile::esp32_s3_wroom1_gpio_sensor("GPIO4", "esp-hal Delay")
            .evidence_profile(
                "esp gpio sensor",
                "bench interface rev A",
                Counterpart::KnownGoodRecorder("bench recorder"),
            );

        assert_eq!(recorder.role, HardwareRole::Recorder);
        assert_eq!(sensor.role, HardwareRole::Sensor);
        assert_eq!(recorder.backend, Some("timer/GPIO bitbang"));
        assert_eq!(sensor.backend, Some("timer/GPIO bitbang"));
        assert_eq!(
            recorder.backend_detail,
            Some(
                sdi12_bringup::evidence::BackendDetail::EspTimerGpioBitbang {
                    timer: "esp-hal Delay",
                }
            )
        );
        assert_eq!(
            recorder.capabilities,
            sdi12_adapter_gpio::GPIO_INPUT_RELEASE_PROVENANCE
        );
        assert_eq!(sensor.data_pin, Some("GPIO4"));
    }

    #[test]
    fn esp_profiles_create_recorder_and_demo_sensor_hil_cases() {
        let address = Address::zero();
        let recorder = EspProfile::esp32_s3_wroom1_recorder("GPIO4", "RMT0").recorder_hil_case(
            "esp recorder",
            "bench interface rev A",
            Counterpart::Board {
                family: BoardFamily::Esp32S3Wroom1,
                role: HardwareRole::Sensor,
                label: "esp demo sensor",
            },
            sdi12_bringup::RecorderSmokeOptions::full(address),
        );
        let sensor = EspProfile::esp32_s3_wroom1_sensor("GPIO4", "RMT4").demo_sensor_hil_case(
            "esp demo sensor",
            "bench interface rev A",
            Counterpart::Board {
                family: BoardFamily::Esp32S3Wroom1,
                role: HardwareRole::Recorder,
                label: "esp recorder",
            },
        );
        let mut recorder_commands =
            heapless::String::<{ sdi12_bringup::RECORDER_SMOKE_COMMAND_SEQUENCE_CAPACITY }>::new();
        let mut sensor_commands = heapless::String::<
            { sdi12_bringup::BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY },
        >::new();
        let mut missing = heapless::Vec::<EvidenceField, 32>::new();

        recorder
            .write_command_sequence(&mut recorder_commands)
            .unwrap();
        sensor
            .write_demo_command_sequence(address, &mut sensor_commands)
            .unwrap();

        assert_eq!(recorder_commands.as_str(), sensor_commands.as_str());
        assert!(recorder_commands.as_str().contains("0I!"));
        assert_eq!(
            recorder.missing_required_evidence_fields(
                &BringupEvidence::new(recorder.profile),
                &mut missing,
            ),
            missing.len(),
        );
        assert!(missing.contains(&EvidenceField::GitCommit));
        assert!(missing.contains(&EvidenceField::RecorderBreakTiming));
        assert!(missing.contains(&EvidenceField::RecorderSmokeSummary));
    }
}

#[cfg(test)]
mod frame_mode_tests {
    use super::*;

    #[test]
    fn frame_modes_match_sdi12_serial_requirements() {
        assert_eq!(EspUartFrameMode::Ascii7E1.baudrate(), 1200);
        assert_eq!(EspUartFrameMode::Ascii7E1.data_bits(), 7);
        assert!(EspUartFrameMode::Ascii7E1.uses_even_parity());
        assert_eq!(EspUartFrameMode::Ascii7E1.stop_bits(), 1);

        assert_eq!(EspUartFrameMode::Binary8N1.baudrate(), 1200);
        assert_eq!(EspUartFrameMode::Binary8N1.data_bits(), 8);
        assert!(!EspUartFrameMode::Binary8N1.uses_even_parity());
        assert_eq!(EspUartFrameMode::Binary8N1.stop_bits(), 1);
    }

    #[test]
    fn uart_fifo_read_timeout_includes_byte_completion_allowance() {
        assert_eq!(
            uart_fifo_read_timeout(sdi12_bus::INTER_CHARACTER_MAX),
            sdi12_bus::Duration::from_micros(
                sdi12_bus::INTER_CHARACTER_MAX.as_micros() + sdi12_bus::BYTE_TIME_7E1_US
            )
        );
        assert_eq!(
            uart_fifo_read_timeout(sdi12_bus::RESPONSE_START_MAX),
            sdi12_bus::Duration::from_micros(
                sdi12_bus::RESPONSE_START_MAX.as_micros() + sdi12_bus::BYTE_TIME_7E1_US
            )
        );
    }

    #[test]
    fn rmt_tick_plan_matches_sdi12_timing_boundaries() {
        assert_eq!(ESP_RMT_TICK_HZ, 1_000_000);
        assert_eq!(ESP_RMT_TICK_US, 1);
        assert_eq!(ESP_RMT_RECORDER_BREAK_TICKS, 12_500);
        assert_eq!(ESP_RMT_MARK_BEFORE_COMMAND_TICKS, 8_330);
        assert_eq!(ESP_RMT_BREAK_RECOGNIZE_ALWAYS_TICKS, 12_000);
    }

    #[test]
    fn rmt_wake_symbols_encode_break_and_spec_mark() {
        let mut symbols = [RmtSymbol::END; 4];
        let count =
            encode_recorder_wake_symbols(RmtLineLevels::ACTIVE_HIGH_SPACING, &mut symbols).unwrap();

        assert_eq!(count, 2);
        assert_eq!(
            symbols[0],
            RmtSymbol::new(
                RmtLevel::High,
                ESP_RMT_RECORDER_BREAK_TICKS,
                RmtLevel::Low,
                ESP_RMT_MARK_BEFORE_COMMAND_TICKS,
            )
        );
        assert_eq!(symbols[1], RmtSymbol::END);
    }

    #[test]
    fn rmt_recorder_command_symbols_encode_flowchart_mark_and_7e1() {
        let mut symbols = [RmtSymbol::END; 16];
        let count = encode_recorder_command_symbols(
            RmtLineLevels::ACTIVE_HIGH_SPACING,
            b"0!",
            &mut symbols,
        )
        .unwrap();

        assert!(count > 2);
        assert_eq!(
            symbols[0],
            RmtSymbol::new(
                RmtLevel::High,
                ESP_RMT_RECORDER_BREAK_TICKS,
                RmtLevel::Low,
                ESP_RMT_RECORDER_COMMAND_MARK_TICKS,
            )
        );

        let halves = collect_halves::<32>(&symbols[..count]);
        assert_eq!(
            halves[2],
            RmtHalfPulse::new(RmtLevel::High, 5 * ESP_RMT_BIT_TICKS)
        );
        assert_eq!(
            halves[3],
            RmtHalfPulse::new(RmtLevel::Low, 2 * ESP_RMT_BIT_TICKS)
        );
        assert_eq!(
            halves[4],
            RmtHalfPulse::new(RmtLevel::High, 2 * ESP_RMT_BIT_TICKS)
        );
        assert_eq!(
            halves[5],
            RmtHalfPulse::new(RmtLevel::Low, ESP_RMT_BIT_TICKS)
        );
        assert!(symbols[count - 1].is_end_marker());
    }

    #[test]
    fn rmt_sensor_response_symbols_support_binary_8n1() {
        let mut symbols = [RmtSymbol::END; 16];
        let count = encode_sensor_response_symbols(
            RmtLineLevels::ACTIVE_HIGH_SPACING,
            sdi12_bus::FrameMode::Binary8N1,
            &[0xff],
            &mut symbols,
        )
        .unwrap();

        let halves = collect_halves::<32>(&symbols[..count]);
        assert_eq!(
            halves[0],
            RmtHalfPulse::new(RmtLevel::Low, ESP_RMT_SENSOR_RESPONSE_MARK_TICKS)
        );
        assert_eq!(
            halves[1],
            RmtHalfPulse::new(RmtLevel::High, ESP_RMT_BIT_TICKS)
        );
        assert_eq!(
            halves[2],
            RmtHalfPulse::new(RmtLevel::Low, 9 * ESP_RMT_BIT_TICKS)
        );
        assert!(symbols[count - 1].is_end_marker());
    }

    #[test]
    fn rmt_symbol_encoder_reports_small_buffers() {
        let mut symbols = [RmtSymbol::END; 1];
        let error = encode_recorder_command_symbols(
            RmtLineLevels::ACTIVE_HIGH_SPACING,
            b"0!",
            &mut symbols,
        )
        .unwrap_err();

        assert_eq!(error, RmtEncodeError::BufferTooSmall);
    }

    #[test]
    fn rmt_symbol_capacity_helpers_size_ascii_and_reject_giant_binary_as_single_tx() {
        const SMOKE_SAFE_SYMBOLS: usize = 512;

        assert_eq!(rmt_symbols_for_payload_bytes(0), 1);
        assert_eq!(rmt_symbols_for_recorder_command_bytes(2), 12);
        assert_eq!(rmt_max_finishable_half_pulses(6), 10);
        assert_eq!(
            rmt_max_state_ticks_for_symbols(6),
            10 * u64::from(ESP_RMT_MAX_PULSE_TICKS)
        );
        assert!(
            rmt_symbols_for_sensor_response_bytes(sdi12_core::MAX_METADATA_RESPONSE_CHARS)
                <= SMOKE_SAFE_SYMBOLS
        );
        assert!(
            rmt_symbols_for_sensor_response_bytes(sdi12_core::MAX_HIGH_VOLUME_BINARY_PAYLOAD)
                > SMOKE_SAFE_SYMBOLS
        );
    }

    #[test]
    fn rmt_symbol_encoder_splits_pulses_longer_than_one_rmt_half() {
        let mut symbols = [RmtSymbol::END; 4];
        let count = {
            let mut encoder =
                RmtSymbolEncoder::new(RmtLineLevels::ACTIVE_HIGH_MARKING, &mut symbols);
            encoder
                .append_state_ticks(
                    sdi12_bus::LineState::Spacing,
                    u64::from(ESP_RMT_MAX_PULSE_TICKS) + 5,
                )
                .unwrap();
            encoder.finish().unwrap()
        };

        assert_eq!(count, 2);
        assert_eq!(
            symbols[0],
            RmtSymbol::new(RmtLevel::Low, ESP_RMT_MAX_PULSE_TICKS, RmtLevel::Low, 5,)
        );
        assert_eq!(symbols[1], RmtSymbol::END);
    }

    #[test]
    fn rmt_symbol_encoder_rolls_back_failed_byte_append() {
        let mut symbols = [RmtSymbol::END; 2];
        let error = {
            let mut encoder =
                RmtSymbolEncoder::new(RmtLineLevels::ACTIVE_HIGH_MARKING, &mut symbols);
            encoder
                .append_state(sdi12_bus::LineState::Marking, 100)
                .unwrap();
            let error = encoder
                .append_byte(sdi12_bus::FrameMode::Binary8N1, 0x55)
                .unwrap_err();
            assert_eq!(encoder.half_pulses(), 1);
            error
        };

        assert_eq!(error, RmtEncodeError::BufferTooSmall);
        assert_eq!(
            symbols[0],
            RmtSymbol::new(RmtLevel::High, 100, RmtLevel::Low, 0)
        );
        assert_eq!(symbols[1], RmtSymbol::END);
    }

    #[test]
    fn rmt_symbol_encoder_never_accepts_an_unfinishable_append() {
        let mut symbols = [RmtSymbol::END; 6];
        let (first_count, second_error) = {
            let mut encoder =
                RmtSymbolEncoder::new(RmtLineLevels::ACTIVE_HIGH_MARKING, &mut symbols);
            encoder
                .append_byte(sdi12_bus::FrameMode::Binary8N1, 0x55)
                .unwrap();
            let first_count = encoder.half_pulses();
            let second_error = encoder
                .append_byte(sdi12_bus::FrameMode::Binary8N1, 0xaa)
                .unwrap_err();
            assert_eq!(encoder.half_pulses(), first_count);
            (first_count, second_error)
        };

        assert_eq!(first_count, 10);
        assert_eq!(second_error, RmtEncodeError::BufferTooSmall);
        let count = RmtSymbolEncoder::resume(
            RmtLineLevels::ACTIVE_HIGH_MARKING,
            &mut symbols,
            first_count,
        )
        .finish()
        .unwrap();
        assert_eq!(count, symbols.len());
        assert!(symbols[count - 1].is_end_marker());
    }

    #[test]
    fn edge_decoder_decodes_ascii_7e1_byte_runs() {
        let mut runs = heapless::Vec::<EdgeRun, 64>::new();
        push_line_bits(&mut runs, sdi12_bus::LineState::Marking, 3);
        push_ascii_frame(&mut runs, b'0', None);
        push_ascii_frame(&mut runs, b'!', None);

        let events = decode_events(sdi12_bus::FrameMode::Ascii7E1, runs.as_slice());

        assert_eq!(
            events.as_slice(),
            &[
                sdi12_bus::BusEvent::Byte(b'0'),
                sdi12_bus::BusEvent::Byte(b'!')
            ]
        );
    }

    #[test]
    fn edge_decoder_reports_ascii_parity_and_framing_errors() {
        let mut parity_runs = heapless::Vec::<EdgeRun, 32>::new();
        push_ascii_frame(&mut parity_runs, b'0', Some(true));

        let parity_events = decode_events(sdi12_bus::FrameMode::Ascii7E1, parity_runs.as_slice());
        assert_eq!(
            parity_events.as_slice(),
            &[sdi12_bus::BusEvent::ParityError]
        );

        let mut framing_runs = heapless::Vec::<EdgeRun, 32>::new();
        push_ascii_frame_without_stop(&mut framing_runs, b'0');

        let framing_events = decode_events(sdi12_bus::FrameMode::Ascii7E1, framing_runs.as_slice());
        assert_eq!(
            framing_events.as_slice(),
            &[sdi12_bus::BusEvent::FramingError]
        );
    }

    #[test]
    fn edge_decoder_reports_break_without_decoding_it_as_a_byte() {
        let mut runs = heapless::Vec::<EdgeRun, 64>::new();
        push_run(
            &mut runs,
            sdi12_bus::LineState::Spacing,
            sdi12_bus::BREAK_RECOGNIZE_ALWAYS,
        );
        push_line_bits(&mut runs, sdi12_bus::LineState::Marking, 12);
        push_ascii_frame(&mut runs, b'?', None);

        let events = decode_events(sdi12_bus::FrameMode::Ascii7E1, runs.as_slice());

        assert_eq!(
            events.as_slice(),
            &[
                sdi12_bus::BusEvent::Break(sdi12_bus::BREAK_RECOGNIZE_ALWAYS),
                sdi12_bus::BusEvent::Byte(b'?')
            ]
        );
    }

    #[test]
    fn edge_decoder_decodes_binary_8n1_runs() {
        let mut runs = heapless::Vec::<EdgeRun, 64>::new();
        push_binary_frame(&mut runs, 0x00);
        push_binary_frame(&mut runs, 0xff);

        let events = decode_events(sdi12_bus::FrameMode::Binary8N1, runs.as_slice());

        assert_eq!(
            events.as_slice(),
            &[
                sdi12_bus::BusEvent::Byte(0x00),
                sdi12_bus::BusEvent::Byte(0xff)
            ]
        );
    }

    #[test]
    fn edge_runs_convert_from_rmt_levels_with_mapping() {
        let run = edge_run_from_rmt_half(
            RmtLineLevels::ACTIVE_HIGH_MARKING,
            RmtHalfPulse::new(RmtLevel::Low, 17),
            ESP_RMT_TICK_US.into(),
        );

        assert_eq!(run.state, sdi12_bus::LineState::Spacing);
        assert_eq!(run.duration, sdi12_bus::Duration::from_micros(17));
    }

    #[test]
    fn rmt_rx_capture_terminal_idle_completes_final_ascii_byte() {
        let missing_final_marking_half = [
            RmtHalfPulse::new(RmtLevel::Low, 4165),
            RmtHalfPulse::new(RmtLevel::High, 1666),
            RmtHalfPulse::new(RmtLevel::Low, 1666),
            RmtHalfPulse::new(RmtLevel::High, 833),
            RmtHalfPulse::new(RmtLevel::Low, 833),
            RmtHalfPulse::new(RmtLevel::High, 833),
            RmtHalfPulse::new(RmtLevel::Low, 833),
            RmtHalfPulse::new(RmtLevel::High, 1666),
            RmtHalfPulse::new(RmtLevel::Low, 2499),
            RmtHalfPulse::new(RmtLevel::High, 1666),
            RmtHalfPulse::new(RmtLevel::Low, 1666),
            RmtHalfPulse::new(RmtLevel::High, 833),
            RmtHalfPulse::new(RmtLevel::Low, 833),
            RmtHalfPulse::new(RmtLevel::High, 833),
            RmtHalfPulse::new(RmtLevel::Low, 3332),
        ];

        let without_terminal_idle = decode_rmt_halves(
            sdi12_bus::FrameMode::Ascii7E1,
            &missing_final_marking_half,
            sdi12_bus::Duration::zero(),
        );
        assert_eq!(
            without_terminal_idle.as_slice(),
            &[
                sdi12_bus::BusEvent::Byte(b'0'),
                sdi12_bus::BusEvent::Byte(b'\r')
            ]
        );

        let with_terminal_idle = decode_rmt_halves(
            sdi12_bus::FrameMode::Ascii7E1,
            &missing_final_marking_half,
            sdi12_bus::Duration::from_millis(20),
        );
        assert_eq!(
            with_terminal_idle.as_slice(),
            &[
                sdi12_bus::BusEvent::Byte(b'0'),
                sdi12_bus::BusEvent::Byte(b'\r'),
                sdi12_bus::BusEvent::Byte(b'\n')
            ]
        );
    }

    #[test]
    fn rmt_rx_capture_missing_final_pulse_code_is_not_reconstructable() {
        let missing_final_pulse_code = [
            RmtHalfPulse::new(RmtLevel::Low, 4165),
            RmtHalfPulse::new(RmtLevel::High, 1666),
            RmtHalfPulse::new(RmtLevel::Low, 1666),
            RmtHalfPulse::new(RmtLevel::High, 833),
            RmtHalfPulse::new(RmtLevel::Low, 833),
            RmtHalfPulse::new(RmtLevel::High, 833),
            RmtHalfPulse::new(RmtLevel::Low, 833),
            RmtHalfPulse::new(RmtLevel::High, 1666),
            RmtHalfPulse::new(RmtLevel::Low, 2499),
            RmtHalfPulse::new(RmtLevel::High, 1666),
            RmtHalfPulse::new(RmtLevel::Low, 1666),
            RmtHalfPulse::new(RmtLevel::High, 833),
            RmtHalfPulse::new(RmtLevel::Low, 833),
            RmtHalfPulse::new(RmtLevel::High, 833),
        ];

        let events = decode_rmt_halves(
            sdi12_bus::FrameMode::Ascii7E1,
            &missing_final_pulse_code,
            sdi12_bus::Duration::from_millis(20),
        );

        assert_eq!(
            events.as_slice(),
            &[
                sdi12_bus::BusEvent::Byte(b'0'),
                sdi12_bus::BusEvent::Byte(b'\r'),
                sdi12_bus::BusEvent::Byte(b'z')
            ]
        );
    }

    #[test]
    fn expected_rmt_echo_accumulates_successful_tx_waveforms() {
        let mut echo = ExpectedRmtEcho::<8>::new();

        echo.record_symbols(
            RmtLineLevels::ACTIVE_HIGH_MARKING,
            &[
                RmtSymbol::new(RmtLevel::High, 10, RmtLevel::Low, 20),
                RmtSymbol::END,
            ],
        );
        echo.record_symbols(
            RmtLineLevels::ACTIVE_HIGH_MARKING,
            &[
                RmtSymbol::new(RmtLevel::Low, 5, RmtLevel::High, 15),
                RmtSymbol::END,
            ],
        );

        let halves = collect_halves::<8>(echo.symbols());
        assert_eq!(echo.half_pulses(), 3);
        assert!(!echo.truncated());
        assert_eq!(halves[0], RmtHalfPulse::new(RmtLevel::High, 10));
        assert_eq!(halves[1], RmtHalfPulse::new(RmtLevel::Low, 25));
        assert_eq!(halves[2], RmtHalfPulse::new(RmtLevel::High, 15));
    }

    #[test]
    fn expected_rmt_echo_reports_truncation_without_losing_prior_waveform() {
        let mut echo = ExpectedRmtEcho::<2>::new();

        echo.record_symbols(
            RmtLineLevels::ACTIVE_HIGH_MARKING,
            &[
                RmtSymbol::new(RmtLevel::High, 10, RmtLevel::Low, 20),
                RmtSymbol::new(RmtLevel::High, 30, RmtLevel::Low, 40),
                RmtSymbol::END,
            ],
        );

        let halves = collect_halves::<4>(echo.symbols());
        assert_eq!(echo.half_pulses(), 2);
        assert!(echo.truncated());
        assert_eq!(
            halves.as_slice(),
            &[
                RmtHalfPulse::new(RmtLevel::High, 10),
                RmtHalfPulse::new(RmtLevel::Low, 20)
            ]
        );

        echo.clear();
        assert!(echo.is_empty());
        assert!(!echo.truncated());
    }

    fn collect_halves<const N: usize>(symbols: &[RmtSymbol]) -> heapless::Vec<RmtHalfPulse, N> {
        let mut halves = heapless::Vec::new();
        for symbol in symbols {
            if symbol.length1 == 0 {
                break;
            }
            halves
                .push(RmtHalfPulse::new(symbol.level1, symbol.length1))
                .unwrap();
            if symbol.length2 == 0 {
                break;
            }
            halves
                .push(RmtHalfPulse::new(symbol.level2, symbol.length2))
                .unwrap();
        }
        halves
    }

    fn decode_events(
        mode: sdi12_bus::FrameMode,
        runs: &[EdgeRun],
    ) -> heapless::Vec<sdi12_bus::BusEvent, 16> {
        let mut events = heapless::Vec::new();
        EdgeDecoder::new(mode)
            .decode_runs(runs, |event| events.push(event).map_err(|_| ()))
            .unwrap();
        events
    }

    fn decode_rmt_halves(
        mode: sdi12_bus::FrameMode,
        halves: &[RmtHalfPulse],
        terminal_idle: sdi12_bus::Duration,
    ) -> heapless::Vec<sdi12_bus::BusEvent, 16> {
        let mut events = heapless::Vec::new();
        let mut decoder = EdgeDecoder::new(mode);
        for half in halves {
            feed_rmt_half_to_edge_decoder(
                &mut decoder,
                RmtLineLevels::ACTIVE_HIGH_MARKING,
                *half,
                ESP_RMT_TICK_US.into(),
                |event| events.push(event).map_err(|_| ()),
            )
            .unwrap();
        }
        finish_rmt_rx_capture(&mut decoder, terminal_idle, |event| {
            events.push(event).map_err(|_| ())
        })
        .unwrap();
        events
    }

    fn push_ascii_frame<const N: usize>(
        runs: &mut heapless::Vec<EdgeRun, N>,
        byte: u8,
        parity_override: Option<bool>,
    ) {
        push_line_bits(runs, sdi12_bus::LineState::Spacing, 1);
        for bit in 0..7 {
            push_bit(runs, byte & (1 << bit) != 0);
        }
        let parity = parity_override.unwrap_or(byte.count_ones() % 2 != 0);
        push_bit(runs, parity);
        push_line_bits(runs, sdi12_bus::LineState::Marking, 1);
    }

    fn push_ascii_frame_without_stop<const N: usize>(
        runs: &mut heapless::Vec<EdgeRun, N>,
        byte: u8,
    ) {
        push_line_bits(runs, sdi12_bus::LineState::Spacing, 1);
        for bit in 0..7 {
            push_bit(runs, byte & (1 << bit) != 0);
        }
        push_bit(runs, byte.count_ones() % 2 != 0);
        push_line_bits(runs, sdi12_bus::LineState::Spacing, 1);
    }

    fn push_binary_frame<const N: usize>(runs: &mut heapless::Vec<EdgeRun, N>, byte: u8) {
        push_line_bits(runs, sdi12_bus::LineState::Spacing, 1);
        for bit in 0..8 {
            push_bit(runs, byte & (1 << bit) != 0);
        }
        push_line_bits(runs, sdi12_bus::LineState::Marking, 1);
    }

    fn push_bit<const N: usize>(runs: &mut heapless::Vec<EdgeRun, N>, bit: bool) {
        let state = if bit {
            sdi12_bus::LineState::Marking
        } else {
            sdi12_bus::LineState::Spacing
        };
        push_line_bits(runs, state, 1);
    }

    fn push_line_bits<const N: usize>(
        runs: &mut heapless::Vec<EdgeRun, N>,
        state: sdi12_bus::LineState,
        bits: u64,
    ) {
        push_run(
            runs,
            state,
            sdi12_bus::Duration::from_micros(bits.saturating_mul(sdi12_bus::BIT_TIME_US)),
        );
    }

    fn push_run<const N: usize>(
        runs: &mut heapless::Vec<EdgeRun, N>,
        state: sdi12_bus::LineState,
        duration: sdi12_bus::Duration,
    ) {
        if let Some(last) = runs.last_mut()
            && last.state == state
        {
            last.duration = last.duration.saturating_add(duration);
            return;
        }
        runs.push(EdgeRun::new(state, duration)).unwrap();
    }
}
