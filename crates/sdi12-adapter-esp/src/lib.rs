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
//! - RMT-RX edge capture: owned-board protocol smoke passed with the local
//!   streaming `esp-hal` RX patch. The blocking path is hardware-proven; the
//!   async receive path and async composed RMT-TX/RMT-RX recorder path are
//!   opt-in and hardware-proven on the same streaming transaction model.

#![cfg_attr(not(feature = "std"), no_std)]
#![allow(async_fn_in_trait)]
#![deny(unsafe_code)]

pub use sdi12_bitbang::GpioBus;
pub use sdi12_bus::line::{LevelMapping, SemanticLine, Timer};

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
        gpio::{Flex, InputConfig, Level, Output, OutputConfig, OutputPin, Pin, Pull},
        time::Instant,
    };
    use sdi12_bitbang::GpioBus;
    use sdi12_bus::{
        Duration, LineState, ReleaseProvenance,
        line::{
            DataDirError, DataDirLine, DirectionPin, GpioLevel, LevelMapping, SemanticLine, Timer,
        },
    };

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

        fn release_behavior(&self) -> ReleaseProvenance {
            match self.release_mode {
                ReleaseMode::Input { .. } => ReleaseProvenance::HighImpedance,
                ReleaseMode::DriveMarking => ReleaseProvenance::DriveMarking,
            }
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

    pub struct EspHalActiveHighDir<'d> {
        pin: Output<'d>,
    }

    impl<'d> EspHalActiveHighDir<'d> {
        pub fn new(pin: impl OutputPin + 'd, output_config: OutputConfig) -> Self {
            Self {
                pin: Output::new(pin, Level::Low, output_config),
            }
        }

        pub fn into_inner(self) -> Output<'d> {
            self.pin
        }
    }

    impl DirectionPin for EspHalActiveHighDir<'_> {
        type Error = Infallible;

        fn set_transmit(&mut self) -> Result<(), Self::Error> {
            self.pin.set_high();
            Ok(())
        }

        fn set_receive(&mut self) -> Result<(), Self::Error> {
            self.pin.set_low();
            Ok(())
        }
    }

    pub type EspHalDataDirLine<'d> = DataDirLine<EspHalLine<'d>, EspHalActiveHighDir<'d>>;
    pub type EspHalPhyGpioBus<'d> = GpioBus<EspHalDataDirLine<'d>, EspHalDelayTimer>;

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

    pub fn phy_data_dir_bus<'d>(
        data_pin: impl Pin + 'd,
        dir_pin: impl OutputPin + 'd,
        output_config: OutputConfig,
    ) -> Result<EspHalPhyGpioBus<'d>, DataDirError<Infallible, Infallible>> {
        let data = EspHalLine::input_release_active_high(
            data_pin,
            LevelMapping::ACTIVE_HIGH_SPACING,
            output_config,
        );
        let dir = EspHalActiveHighDir::new(dir_pin, output_config);
        let line = DataDirLine::new(data, dir)?;
        Ok(GpioBus::with_timer(
            line,
            EspHalDelayTimer {
                delay: Delay::new(),
            },
        ))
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
    sdi12_bus::MARK_BEFORE_RESPONSE.as_micros() as u16;
pub const ESP_RMT_BREAK_RECOGNIZE_ALWAYS_TICKS: u16 =
    sdi12_bus::BREAK_RECOGNIZE_ALWAYS.as_micros() as u16;
pub const ESP_RMT_MAX_PULSE_TICKS: u16 = 0x7fff;
pub const ESP_RMT_BYTE_HALF_PULSES: usize = 10;
pub const ESP_RMT_RECORDER_COMMAND_PREFIX_HALF_PULSES: usize = 2;
pub const ESP_RMT_SENSOR_RESPONSE_PREFIX_HALF_PULSES: usize = 1;
pub const ESP_RMT_RX_TICK_US: u16 = 3;
pub const ESP_RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS: u16 = 30_000;
pub const ESP_RMT_RX_RESPONSE_START_IDLE_THRESHOLD_TICKS: u16 = 5_200;
pub const ESP_RMT_RX_TERMINAL_IDLE_THRESHOLD_TICKS: u16 = 1_700;
pub const ESP_RMT_RX_BINARY_TERMINAL_IDLE_THRESHOLD_TICKS: u16 = 3_400;
pub const ESP_RMT_RX_FILTER_THRESHOLD_TICKS: u8 = 17;
pub const ESP_RMT_TX_STREAMING_MEMORY_BLOCKS: u8 = 4;
pub const ESP_RMT_RX_STREAMING_MEMORY_BLOCKS: u8 = 4;

pub const fn rmt_ticks_from_duration(duration: sdi12_bus::Duration) -> u64 {
    duration.as_micros()
}

pub fn response_mark_delay_after_terminal_marking(
    terminal_marking: sdi12_bus::Duration,
) -> sdi12_bus::Duration {
    let post_stop_marking =
        terminal_marking.saturating_sub(sdi12_bus::Duration::from_micros(sdi12_bus::BIT_TIME_US));
    sdi12_bus::MARK_BEFORE_RESPONSE.saturating_sub(post_stop_marking)
}

const _: () = assert!(sdi12_bus::BIT_TIME_US <= u16::MAX as u64);
const _: () = assert!(sdi12_bus::RECORDER_FLOWCHART_BREAK.as_micros() <= u16::MAX as u64);
const _: () = assert!(sdi12_bus::MARK_BEFORE_COMMAND.as_micros() <= u16::MAX as u64);
const _: () =
    assert!(sdi12_bus::RECORDER_FLOWCHART_MARK_BEFORE_COMMAND.as_micros() <= u16::MAX as u64);
const _: () = assert!(sdi12_bus::MARK_BEFORE_RESPONSE.as_micros() <= u16::MAX as u64);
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
    use sdi12_bus::{
        BusEvent, Delay, Duration, ErrorType, Flush, FrameMode, MonotonicClock, ReadByte,
        ReleaseLine, SetFrameMode, WaitForEvent, line::Timer,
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
    #[cfg(feature = "async")]
    use core::{
        future::Future,
        task::{Context, Poll, Waker},
    };

    #[cfg(feature = "async")]
    use esp_hal::Async;
    #[cfg(feature = "async")]
    use esp_hal::rmt::AsyncRxStreamingTransaction;
    use esp_hal::{
        Blocking,
        gpio::Level,
        rmt::{
            Channel, Error as HalRmtError, PulseCode, Rx, RxChannelConfig, RxStreamDebugSnapshot,
            RxStreamPoll, RxStreamingTransaction, Tx, TxChannelConfig,
        },
    };
    #[cfg(feature = "async")]
    use sdi12_bus::{
        AsyncDelay, AsyncDetectBreak, AsyncDetectIdle, AsyncDriveLine, AsyncFlush,
        AsyncMonotonicClock, AsyncReadByte, AsyncReleaseLine, AsyncSetFrameMode, AsyncWaitForEvent,
        AsyncWriteByte,
    };
    use sdi12_bus::{
        BusEvent, Delay, DetectBreak, DetectIdle, DriveLine, Duration, ErrorType, Flush, FrameMode,
        LineState, MonotonicClock, ReadByte, ReleaseLine, SetFrameMode, WaitForEvent, WriteByte,
        line::{SemanticLine, Timer},
    };

    use super::{
        ESP_RMT_BREAK_RECOGNIZE_ALWAYS_TICKS, ESP_RMT_MARK_BEFORE_COMMAND_TICKS,
        ESP_RMT_RECORDER_BREAK_TICKS, ExpectedRmtEcho, RmtEncodeError, RmtLevel, RmtLineLevels,
        RmtSymbol, RmtSymbolEncoder, edge_run_from_rmt_half, finish_rmt_rx_capture,
        rmt_max_state_ticks_for_symbols, rmt_symbols_for_half_pulses,
    };

    /// ESP RMT RX tick period used by the streaming backend.
    ///
    /// A 3 us RX tick is still much smaller than SDI-12's 833 us bit cells,
    /// while allowing one 15-bit RMT idle threshold to cover the full no-break
    /// awake window. That avoids a capture restart boundary while a recorder
    /// may legally send the follow-up command.
    pub const RMT_RX_TICK_US: u16 = super::ESP_RMT_RX_TICK_US;

    /// Long RMT RX idle cutoff for streaming captures.
    ///
    /// This is intentionally longer than SDI-12's 87 ms idle-before-break
    /// window so post-response no-break commands cannot land on a receiver
    /// cancel/re-arm boundary.
    pub const RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS: u16 =
        super::ESP_RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS;

    /// Capture idle cutoff for short response-start waits.
    pub const RMT_RX_RESPONSE_START_IDLE_THRESHOLD_TICKS: u16 =
        super::ESP_RMT_RX_RESPONSE_START_IDLE_THRESHOLD_TICKS;

    /// Short RMT RX idle cutoff used after byte capture is under way.
    ///
    /// This is long enough for same-level runs seen in valid SDI-12 command
    /// bytes after adjacent runs merge, but short enough for an RMT-backed
    /// sensor to complete the command's final byte and begin its response
    /// inside the response-start window when using the spec response mark.
    pub const RMT_RX_TERMINAL_IDLE_THRESHOLD_TICKS: u16 =
        super::ESP_RMT_RX_TERMINAL_IDLE_THRESHOLD_TICKS;

    /// Terminal idle cutoff for 8N1-like frames.
    ///
    /// A legal 8N1 byte can hold the line in one state for nine consecutive
    /// bit cells: start plus eight zero bits for `0x00`, or eight one bits
    /// plus stop for `0xff`. The shorter ASCII cutoff would split such bytes
    /// mid-frame, so binary/packed modes use this wider threshold.
    pub const RMT_RX_BINARY_TERMINAL_IDLE_THRESHOLD_TICKS: u16 =
        super::ESP_RMT_RX_BINARY_TERMINAL_IDLE_THRESHOLD_TICKS;

    /// RMT RX glitch filter at [`RMT_RX_TICK_US`].
    ///
    /// SDI-12's shortest legitimate bit cell is roughly 833 us, so filtering
    /// pulses shorter than 50 us rejects bench wiring noise without masking
    /// protocol edges.
    pub const RMT_RX_FILTER_THRESHOLD_TICKS: u8 = super::ESP_RMT_RX_FILTER_THRESHOLD_TICKS;

    /// Default RMT TX memory blocks for SDI-12 waveform generation.
    ///
    /// ESP32-S3 has a fixed TX/RX channel split; assigning the SDI-12 TX
    /// channel the TX-side memory region lets ordinary command and response
    /// frames transmit without relying on mid-frame refill timing.
    pub const RMT_TX_STREAMING_MEMORY_BLOCKS: u8 = super::ESP_RMT_TX_STREAMING_MEMORY_BLOCKS;

    /// Default RMT RX memory blocks for streaming SDI-12 capture.
    ///
    /// Four blocks gives the software drain path enough ring-buffer headroom
    /// for long responses and logging-heavy probes while still leaving plenty
    /// of RMT memory for the paired TX channel on ESP32-S3-class devices.
    pub const RMT_RX_STREAMING_MEMORY_BLOCKS: u8 = super::ESP_RMT_RX_STREAMING_MEMORY_BLOCKS;

    /// Extra wall-clock allowance for RMT captures that have already been
    /// armed in the SDI-12 response-start window.
    ///
    /// RMT may not surface short responses until terminal idle finalizes the
    /// capture. The idle threshold still enforces that an edge arrived before
    /// the protocol response-start deadline; this allowance gives the hardware
    /// capture time to finish and hand the decoder a complete short packet.
    pub const RMT_RX_POST_TX_CAPTURE_COMPLETION_MAX: Duration = Duration::from_millis(750);

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum RmtRxBufferError {
        EventQueueFull,
        RunQueueFull,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum EspRmtRxBusError {
        Rmt(HalRmtError),
        Protocol(sdi12_bus::protocol::Error),
        DecodeBufferTooSmall,
        DecodeNonMonotonicTime,
        Buffer(RmtRxBufferError),
        ChannelTaken,
    }

    impl EspRmtRxBusError {
        fn from_decode_error(error: super::EdgeDecodeError<RmtRxBufferError>) -> Self {
            match error {
                super::EdgeDecodeError::Emit(error) => Self::Buffer(error),
                super::EdgeDecodeError::BufferTooSmall => Self::DecodeBufferTooSmall,
                super::EdgeDecodeError::NonMonotonicTime => Self::DecodeNonMonotonicTime,
            }
        }
    }

    #[derive(Debug, Clone, Copy, Eq, PartialEq)]
    enum RmtRxReadIdleMode {
        Terminal,
        CaptureUntilPayloadStart,
    }

    #[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
    pub struct EspRmtRxHardwareStats {
        pub stream_completed: bool,
        pub stream_total: usize,
        pub hw_offset: usize,
        pub memsize_codes: usize,
        pub rx_enabled: bool,
        pub mem_owner: bool,
        pub idle_threshold: u16,
        pub raw_end: bool,
        pub raw_error: bool,
        pub raw_threshold: bool,
    }

    #[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
    pub struct EspRmtRxDebugStats {
        pub stream_starts: u32,
        pub stream_cancels: u32,
        pub stream_aborts: u32,
        pub threshold_updates: u32,
        pub polls_pending: u32,
        pub polls_drained: u32,
        pub polls_end: u32,
        pub polls_error: u32,
        pub timeout_aborts: u32,
        pub terminal_idle_feeds: u32,
        pub raw_pulse_codes: u32,
        pub raw_half_pulses: u32,
        pub last_poll_total: usize,
        pub last_idle_threshold_ticks: Option<u16>,
        pub last_hardware: EspRmtRxHardwareStats,
    }

    #[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
    pub struct EspRmtRxCaptureStats {
        pub active: bool,
        pub threshold_updates: u32,
        pub polls_pending: u32,
        pub polls_drained: u32,
        pub polls_end: u32,
        pub polls_error: u32,
        pub raw_pulse_codes: u32,
        pub raw_half_pulses: u32,
        pub last_poll_total: usize,
        pub last_idle_threshold_ticks: Option<u16>,
        pub last_hardware: EspRmtRxHardwareStats,
    }

    pub trait ArmRxAfterLocalTx: ErrorType {
        fn arm_rx_after_local_tx(&mut self) -> Result<(), Self::Error>;

        fn take_response_mark_delay_override(&mut self) -> Option<Duration> {
            None
        }
    }

    pub trait PrepareLocalTx: ErrorType {
        fn prepare_for_local_tx(&mut self) -> Result<(), Self::Error>;
    }

    impl<L, T> ArmRxAfterLocalTx for sdi12_bitbang::GpioBus<L, T>
    where
        L: SemanticLine,
    {
        fn arm_rx_after_local_tx(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    impl<L, T> PrepareLocalTx for sdi12_bitbang::GpioBus<L, T>
    where
        L: SemanticLine,
    {
        fn prepare_for_local_tx(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[cfg(feature = "esp-hal-uart")]
    impl<T> ArmRxAfterLocalTx for super::esp_hal_uart::EspUartRxBus<'_, T> {
        fn arm_rx_after_local_tx(&mut self) -> Result<(), Self::Error> {
            self.flush()
        }
    }

    #[cfg(feature = "esp-hal-uart")]
    impl<T> PrepareLocalTx for super::esp_hal_uart::EspUartRxBus<'_, T> {
        fn prepare_for_local_tx(&mut self) -> Result<(), Self::Error> {
            self.flush()
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum EspRmtTxBusError<E> {
        Inner(E),
        Encode(RmtEncodeError),
        Rmt(HalRmtError),
        ChannelTaken,
    }

    pub struct EspRmtRxBus<'d, T, const EVENTS: usize, const RUNS: usize> {
        rx: Option<Channel<'d, Blocking, Rx>>,
        stream: Option<RxStreamingTransaction<'d>>,
        timer: T,
        levels: RmtLineLevels,
        tick_micros: u64,
        mode: FrameMode,
        terminal_idle: Duration,
        poll_interval: Duration,
        initial_mark_required: Option<Duration>,
        initial_mark_accumulated: Duration,
        response_mark_delay_override: Option<Duration>,
        read_idle_mode: RmtRxReadIdleMode,
        current_idle_threshold_ticks: Option<u16>,
        decoder: sdi12_waveform::EdgeDecoder<RUNS>,
        events: heapless::Deque<BusEvent, EVENTS>,
        trace_events: heapless::Deque<BusEvent, EVENTS>,
        runs: heapless::Deque<super::EdgeRun, RUNS>,
        trace_runs: heapless::Deque<super::EdgeRun, RUNS>,
        debug_stats: EspRmtRxDebugStats,
        current_capture_stats: EspRmtRxCaptureStats,
        last_completed_capture_stats: EspRmtRxCaptureStats,
        last_timeout_capture_stats: EspRmtRxCaptureStats,
    }

    impl<'d, T, const EVENTS: usize, const RUNS: usize> EspRmtRxBus<'d, T, EVENTS, RUNS> {
        pub fn new(rx: Channel<'d, Blocking, Rx>, timer: T, levels: RmtLineLevels) -> Self {
            Self {
                rx: Some(rx),
                stream: None,
                timer,
                levels,
                tick_micros: u64::from(RMT_RX_TICK_US),
                mode: FrameMode::Ascii7E1,
                terminal_idle: Duration::from_micros(
                    u64::from(RMT_RX_TERMINAL_IDLE_THRESHOLD_TICKS)
                        .saturating_mul(u64::from(RMT_RX_TICK_US)),
                ),
                poll_interval: Duration::from_micros(sdi12_bus::BIT_TIME_US / 4),
                initial_mark_required: None,
                initial_mark_accumulated: Duration::zero(),
                response_mark_delay_override: None,
                read_idle_mode: RmtRxReadIdleMode::Terminal,
                current_idle_threshold_ticks: None,
                decoder: sdi12_waveform::EdgeDecoder::with_initial_state(
                    FrameMode::Ascii7E1,
                    LineState::Marking,
                ),
                events: heapless::Deque::new(),
                trace_events: heapless::Deque::new(),
                runs: heapless::Deque::new(),
                trace_runs: heapless::Deque::new(),
                debug_stats: EspRmtRxDebugStats::default(),
                current_capture_stats: EspRmtRxCaptureStats::default(),
                last_completed_capture_stats: EspRmtRxCaptureStats::default(),
                last_timeout_capture_stats: EspRmtRxCaptureStats::default(),
            }
        }

        pub fn into_parts(self) -> (Channel<'d, Blocking, Rx>, T) {
            (
                self.rx
                    .expect("RMT RX channel should be present outside active transactions"),
                self.timer,
            )
        }

        pub const fn frame_mode(&self) -> FrameMode {
            self.mode
        }

        pub const fn terminal_idle(&self) -> Duration {
            self.terminal_idle
        }

        pub fn set_terminal_idle(&mut self, duration: Duration) {
            self.terminal_idle = duration;
        }

        pub const fn tick_micros(&self) -> u64 {
            self.tick_micros
        }

        pub fn set_tick_micros(&mut self, tick_micros: u64) {
            self.tick_micros = tick_micros.max(1);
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

        pub fn timer_mut(&mut self) -> &mut T {
            &mut self.timer
        }

        pub fn debug_trace_runs(&self) -> impl Iterator<Item = &super::EdgeRun> {
            self.trace_runs.iter()
        }

        pub fn debug_trace_events(&self) -> impl Iterator<Item = &BusEvent> {
            self.trace_events.iter()
        }

        pub const fn debug_initial_mark_required(&self) -> Option<Duration> {
            self.initial_mark_required
        }

        pub const fn debug_initial_mark_accumulated(&self) -> Duration {
            self.initial_mark_accumulated
        }

        pub const fn debug_rx_stats(&self) -> EspRmtRxDebugStats {
            self.debug_stats
        }

        pub const fn debug_current_capture_stats(&self) -> EspRmtRxCaptureStats {
            self.current_capture_stats
        }

        pub const fn debug_last_completed_capture_stats(&self) -> EspRmtRxCaptureStats {
            self.last_completed_capture_stats
        }

        pub const fn debug_last_timeout_capture_stats(&self) -> EspRmtRxCaptureStats {
            self.last_timeout_capture_stats
        }

        pub fn debug_reset_rx_stats(&mut self) {
            self.debug_stats = EspRmtRxDebugStats::default();
            self.current_capture_stats = EspRmtRxCaptureStats::default();
            self.last_completed_capture_stats = EspRmtRxCaptureStats::default();
            self.last_timeout_capture_stats = EspRmtRxCaptureStats::default();
        }

        fn clear_decoded(&mut self) {
            self.events.clear();
            self.trace_events.clear();
            self.runs.clear();
            self.trace_runs.clear();
            self.initial_mark_required = None;
            self.initial_mark_accumulated = Duration::zero();
            self.response_mark_delay_override = None;
            self.read_idle_mode = RmtRxReadIdleMode::Terminal;
            self.reset_decoder();
        }

        fn clear_decoded_preserving_trace(&mut self) {
            self.events.clear();
            self.trace_events.clear();
            self.runs.clear();
            self.initial_mark_required = None;
            self.initial_mark_accumulated = Duration::zero();
            self.response_mark_delay_override = None;
            self.read_idle_mode = RmtRxReadIdleMode::Terminal;
            self.reset_decoder();
        }

        pub fn require_initial_marking_before_decode(&mut self, duration: Duration) {
            self.cancel_stream();
            self.clear_decoded();
            if duration.as_micros() > 0 {
                self.initial_mark_required = Some(duration);
                self.read_idle_mode = RmtRxReadIdleMode::CaptureUntilPayloadStart;
            }
        }

        fn reset_decoder(&mut self) {
            self.decoder =
                sdi12_waveform::EdgeDecoder::with_initial_state(self.mode, LineState::Marking);
        }

        fn cancel_stream(&mut self) {
            if let Some(stream) = self.stream.take() {
                self.rx = Some(stream.cancel());
                self.current_idle_threshold_ticks = None;
                self.debug_stats.stream_cancels = self.debug_stats.stream_cancels.saturating_add(1);
            }
        }

        fn abort_stream_capture(&mut self) {
            self.debug_stats.stream_aborts = self.debug_stats.stream_aborts.saturating_add(1);
            self.cancel_stream();
            self.clear_decoded_preserving_trace();
        }

        fn ensure_stream_started(
            &mut self,
            idle_threshold_ticks: u16,
        ) -> Result<(), EspRmtRxBusError> {
            if let Some(stream) = self.stream.as_mut() {
                if self.current_idle_threshold_ticks != Some(idle_threshold_ticks) {
                    stream.set_idle_threshold(idle_threshold_ticks);
                    self.current_idle_threshold_ticks = Some(idle_threshold_ticks);
                    self.debug_stats.threshold_updates =
                        self.debug_stats.threshold_updates.saturating_add(1);
                    self.debug_stats.last_idle_threshold_ticks = Some(idle_threshold_ticks);
                    self.current_capture_stats.threshold_updates = self
                        .current_capture_stats
                        .threshold_updates
                        .saturating_add(1);
                    self.current_capture_stats.last_idle_threshold_ticks =
                        Some(idle_threshold_ticks);
                }
                return Ok(());
            }
            let mut rx = self.rx.take().ok_or(EspRmtRxBusError::ChannelTaken)?;
            rx.set_idle_threshold(idle_threshold_ticks);
            self.stream = Some(rx.receive_streaming());
            self.current_idle_threshold_ticks = Some(idle_threshold_ticks);
            self.debug_stats.stream_starts = self.debug_stats.stream_starts.saturating_add(1);
            self.debug_stats.last_idle_threshold_ticks = Some(idle_threshold_ticks);
            self.current_capture_stats = EspRmtRxCaptureStats {
                active: true,
                last_idle_threshold_ticks: Some(idle_threshold_ticks),
                ..EspRmtRxCaptureStats::default()
            };
            Ok(())
        }

        fn poll_stream_once(
            &mut self,
            idle_threshold_ticks: u16,
        ) -> Result<RxStreamPoll, EspRmtRxBusError> {
            self.ensure_stream_started(idle_threshold_ticks)?;
            let mut stream = self.stream.take().ok_or(EspRmtRxBusError::ChannelTaken)?;
            self.record_hardware_snapshot(stream.debug_snapshot());
            let poll = match stream.poll_drain(|code| self.feed_pulse_code(code)) {
                Ok(poll) => poll,
                Err(error) => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.rx = Some(stream.cancel());
                    self.current_idle_threshold_ticks = None;
                    self.reset_decoder();
                    self.debug_stats.polls_error = self.debug_stats.polls_error.saturating_add(1);
                    self.current_capture_stats.polls_error =
                        self.current_capture_stats.polls_error.saturating_add(1);
                    self.current_capture_stats.active = false;
                    self.last_completed_capture_stats = self.current_capture_stats;
                    return Err(error);
                }
            };

            match poll {
                RxStreamPoll::Pending => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.debug_stats.polls_pending =
                        self.debug_stats.polls_pending.saturating_add(1);
                    self.current_capture_stats.polls_pending =
                        self.current_capture_stats.polls_pending.saturating_add(1);
                    self.stream = Some(stream);
                }
                RxStreamPoll::Drained { total } => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.debug_stats.polls_drained =
                        self.debug_stats.polls_drained.saturating_add(1);
                    self.debug_stats.last_poll_total = total;
                    self.current_capture_stats.polls_drained =
                        self.current_capture_stats.polls_drained.saturating_add(1);
                    self.current_capture_stats.last_poll_total = total;
                    self.stream = Some(stream);
                }
                RxStreamPoll::End { total } => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.debug_stats.polls_end = self.debug_stats.polls_end.saturating_add(1);
                    self.debug_stats.last_poll_total = total;
                    self.current_capture_stats.polls_end =
                        self.current_capture_stats.polls_end.saturating_add(1);
                    self.current_capture_stats.last_poll_total = total;
                    self.feed_terminal_idle()?;
                    self.reset_decoder();
                    self.rx = Some(stream.into_channel());
                    self.current_idle_threshold_ticks = None;
                    self.current_capture_stats.active = false;
                    self.last_completed_capture_stats = self.current_capture_stats;
                }
                RxStreamPoll::Error { total } => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.debug_stats.polls_error = self.debug_stats.polls_error.saturating_add(1);
                    self.debug_stats.last_poll_total = total;
                    self.current_capture_stats.polls_error =
                        self.current_capture_stats.polls_error.saturating_add(1);
                    self.current_capture_stats.last_poll_total = total;
                    self.feed_terminal_idle()?;
                    self.reset_decoder();
                    self.rx = Some(stream.into_channel());
                    self.current_idle_threshold_ticks = None;
                    self.current_capture_stats.active = false;
                    self.last_completed_capture_stats = self.current_capture_stats;
                    return Err(EspRmtRxBusError::Rmt(HalRmtError::ReceiverError));
                }
            }

            Ok(poll)
        }

        fn record_hardware_snapshot(&mut self, snapshot: RxStreamDebugSnapshot) {
            let hardware = EspRmtRxHardwareStats {
                stream_completed: snapshot.completed,
                stream_total: snapshot.total,
                hw_offset: snapshot.hw_offset,
                memsize_codes: snapshot.memsize_codes,
                rx_enabled: snapshot.rx_enabled,
                mem_owner: snapshot.mem_owner,
                idle_threshold: snapshot.idle_threshold,
                raw_end: snapshot.raw_end,
                raw_error: snapshot.raw_error,
                raw_threshold: snapshot.raw_threshold,
            };
            self.debug_stats.last_hardware = hardware;
            self.current_capture_stats.last_hardware = hardware;
        }

        fn feed_pulse_code(&mut self, code: PulseCode) -> Result<(), EspRmtRxBusError> {
            self.debug_stats.raw_pulse_codes = self.debug_stats.raw_pulse_codes.saturating_add(1);
            self.current_capture_stats.raw_pulse_codes =
                self.current_capture_stats.raw_pulse_codes.saturating_add(1);
            if code.length1() == 0 {
                return Ok(());
            }
            self.feed_half(rmt_half_from_hal(code.level1(), code.length1()))?;
            if code.length2() == 0 {
                return Ok(());
            }
            self.feed_half(rmt_half_from_hal(code.level2(), code.length2()))
        }

        fn feed_half(&mut self, half: super::RmtHalfPulse) -> Result<(), EspRmtRxBusError> {
            self.debug_stats.raw_half_pulses = self.debug_stats.raw_half_pulses.saturating_add(1);
            self.current_capture_stats.raw_half_pulses =
                self.current_capture_stats.raw_half_pulses.saturating_add(1);
            let run = edge_run_from_rmt_half(self.levels, half, self.tick_micros);
            self.push_trace_run(run);
            if self.consume_initial_mark_qualifier(run)? {
                return Ok(());
            }
            self.feed_run(run)
        }

        fn feed_run(&mut self, run: super::EdgeRun) -> Result<(), EspRmtRxBusError> {
            if self.read_idle_mode == RmtRxReadIdleMode::CaptureUntilPayloadStart
                && run.state == LineState::Spacing
                && run.duration < sdi12_bus::BREAK_RECOGNIZE_ALWAYS
            {
                self.read_idle_mode = RmtRxReadIdleMode::Terminal;
            }
            self.push_run(run)?;
            let events = &mut self.events;
            let trace_events = &mut self.trace_events;
            self.decoder
                .feed_run(run.state, run.duration, |event| {
                    if trace_events.is_full() {
                        let _ = trace_events.pop_front();
                    }
                    let _ = trace_events.push_back(event);
                    events
                        .push_back(event)
                        .map_err(|_| RmtRxBufferError::EventQueueFull)
                })
                .map_err(EspRmtRxBusError::from_decode_error)
        }

        fn consume_initial_mark_qualifier(
            &mut self,
            run: super::EdgeRun,
        ) -> Result<bool, EspRmtRxBusError> {
            let Some(required) = self.initial_mark_required else {
                return Ok(false);
            };

            match run.state {
                LineState::Marking => {
                    self.initial_mark_accumulated =
                        self.initial_mark_accumulated.saturating_add(run.duration);
                    if self.initial_mark_accumulated >= required {
                        let qualified_mark =
                            super::EdgeRun::new(LineState::Marking, self.initial_mark_accumulated);
                        self.initial_mark_required = None;
                        self.initial_mark_accumulated = Duration::zero();
                        self.reset_decoder();
                        self.feed_run(qualified_mark)?;
                    }
                }
                LineState::Spacing => {
                    if run.duration < sdi12_bus::BREAK_RECOGNIZE_ALWAYS {
                        self.initial_mark_required = None;
                        self.initial_mark_accumulated = Duration::zero();
                        self.reset_decoder();
                        self.feed_run(run)?;
                        return Ok(true);
                    }
                    self.initial_mark_accumulated = Duration::zero();
                }
            }

            Ok(true)
        }

        fn feed_terminal_idle(&mut self) -> Result<(), EspRmtRxBusError> {
            self.debug_stats.terminal_idle_feeds =
                self.debug_stats.terminal_idle_feeds.saturating_add(1);
            let terminal_idle = self.terminal_idle_duration();
            self.response_mark_delay_override = Some(
                super::response_mark_delay_after_terminal_marking(terminal_idle),
            );
            self.push_run(super::EdgeRun::new(LineState::Marking, terminal_idle))?;
            let events = &mut self.events;
            let trace_events = &mut self.trace_events;
            finish_rmt_rx_capture(&mut self.decoder, terminal_idle, |event| {
                if trace_events.is_full() {
                    let _ = trace_events.pop_front();
                }
                let _ = trace_events.push_back(event);
                events
                    .push_back(event)
                    .map_err(|_| RmtRxBufferError::EventQueueFull)
            })
            .map_err(EspRmtRxBusError::from_decode_error)
        }

        fn push_run(&mut self, run: super::EdgeRun) -> Result<(), EspRmtRxBusError> {
            if run.duration.as_micros() == 0 {
                return Ok(());
            }
            let minimum = match run.state {
                LineState::Spacing => sdi12_bus::BREAK_RECOGNIZE_MIN,
                LineState::Marking => sdi12_bus::MARK_RECOGNIZE_MIN,
            };
            if run.duration < minimum {
                return Ok(());
            }
            if let Some(last) = self.runs.back_mut() {
                if last.state == run.state {
                    last.duration = last.duration.saturating_add(run.duration);
                    return Ok(());
                }
            }
            self.runs
                .push_back(run)
                .map_err(|_| EspRmtRxBusError::Buffer(RmtRxBufferError::RunQueueFull))
        }

        fn push_trace_run(&mut self, run: super::EdgeRun) {
            if run.duration.as_micros() == 0 {
                return;
            }
            if let Some(last) = self.trace_runs.back_mut() {
                if last.state == run.state {
                    last.duration = last.duration.saturating_add(run.duration);
                    return;
                }
            }
            if self.trace_runs.is_full() {
                let _ = self.trace_runs.pop_front();
            }
            let _ = self.trace_runs.push_back(run);
        }

        fn pop_event(&mut self) -> Option<BusEvent> {
            self.events.pop_front()
        }

        fn discard_front_matching_event(&mut self, mut matches: impl FnMut(BusEvent) -> bool) {
            if let Some(event) = self.events.front().copied() {
                if matches(event) {
                    let _ = self.events.pop_front();
                }
            }
        }

        fn pop_run(&mut self, state: LineState) -> Option<Duration> {
            while let Some(run) = self.runs.pop_front() {
                if run.state == state {
                    return Some(run.duration);
                }
            }
            None
        }

        fn deadline(&mut self, timeout: Duration) -> Result<Duration, EspRmtRxBusError>
        where
            T: Timer,
        {
            Ok(self.timer.now().saturating_add(timeout))
        }

        fn wait_until_deadline(&mut self, deadline: Duration) -> Result<bool, EspRmtRxBusError>
        where
            T: Timer,
        {
            let now = self.timer.now();
            if now >= deadline {
                self.debug_stats.timeout_aborts = self.debug_stats.timeout_aborts.saturating_add(1);
                self.current_capture_stats.active = false;
                self.last_timeout_capture_stats = self.current_capture_stats;
                self.abort_stream_capture();
                return Ok(false);
            }
            self.timer.delay(duration_min(
                self.poll_interval,
                deadline.saturating_sub(now),
            ));
            Ok(true)
        }

        fn byte_read_idle_threshold_ticks(&self, timeout: Duration) -> u16 {
            match self.read_idle_mode {
                RmtRxReadIdleMode::Terminal => self.terminal_idle_threshold_ticks(),
                RmtRxReadIdleMode::CaptureUntilPayloadStart => {
                    if timeout >= sdi12_bus::IDLE_BEFORE_BREAK_REQUIRED {
                        RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS
                    } else {
                        RMT_RX_RESPONSE_START_IDLE_THRESHOLD_TICKS
                    }
                }
            }
        }

        fn terminal_idle_threshold_ticks(&self) -> u16 {
            let configured = self.duration_to_ticks(self.terminal_idle);
            match self.mode {
                FrameMode::Binary8N1 | FrameMode::PackedAscii7E1Over8N1 => {
                    configured.max(RMT_RX_BINARY_TERMINAL_IDLE_THRESHOLD_TICKS)
                }
                FrameMode::Ascii7E1 => configured,
            }
        }

        fn terminal_idle_duration(&self) -> Duration {
            self.ticks_to_duration(self.terminal_idle_threshold_ticks())
        }

        fn ticks_to_duration(&self, ticks: u16) -> Duration {
            Duration::from_micros(u64::from(ticks).saturating_mul(self.tick_micros))
        }

        fn duration_to_ticks(&self, duration: Duration) -> u16 {
            let micros = duration.as_micros();
            let ticks =
                micros.saturating_add(self.tick_micros.saturating_sub(1)) / self.tick_micros;
            ticks.min(u16::MAX as u64) as u16
        }

        fn read_event_wait_duration(
            &self,
            timeout: Duration,
            idle_allowance: Duration,
        ) -> Duration {
            let byte_deadline =
                sdi12_bus::byte_completion_timeout(timeout).saturating_add(idle_allowance);
            if self.read_idle_mode == RmtRxReadIdleMode::CaptureUntilPayloadStart {
                duration_max(byte_deadline, RMT_RX_POST_TX_CAPTURE_COMPLETION_MAX)
            } else {
                byte_deadline
            }
        }
    }

    impl<E> From<RmtEncodeError> for EspRmtTxBusError<E> {
        fn from(value: RmtEncodeError) -> Self {
            Self::Encode(value)
        }
    }

    impl<T, const EVENTS: usize, const RUNS: usize> ErrorType for EspRmtRxBus<'_, T, EVENTS, RUNS> {
        type Error = EspRmtRxBusError;
    }

    impl<T, const EVENTS: usize, const RUNS: usize> SetFrameMode for EspRmtRxBus<'_, T, EVENTS, RUNS> {
        fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
            if self.mode != mode {
                self.cancel_stream();
                self.mode = mode;
                self.clear_decoded();
            }
            self.decoder.set_frame_mode(mode);
            Ok(())
        }
    }

    impl<T, const EVENTS: usize, const RUNS: usize> ReleaseLine for EspRmtRxBus<'_, T, EVENTS, RUNS> {
        fn release_line(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    impl<T, const EVENTS: usize, const RUNS: usize> Delay for EspRmtRxBus<'_, T, EVENTS, RUNS>
    where
        T: Timer,
    {
        fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
            self.timer.delay(duration);
            Ok(())
        }
    }

    impl<T, const EVENTS: usize, const RUNS: usize> MonotonicClock for EspRmtRxBus<'_, T, EVENTS, RUNS>
    where
        T: Timer,
    {
        fn now(&mut self) -> Result<Duration, Self::Error> {
            Ok(self.timer.now())
        }
    }

    impl<T, const EVENTS: usize, const RUNS: usize> ReadByte for EspRmtRxBus<'_, T, EVENTS, RUNS>
    where
        T: Timer,
    {
        fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
            let deadline = self.deadline(timeout)?;
            loop {
                let now = self.timer.now();
                if now >= deadline {
                    return Ok(None);
                }
                match self.read_event(deadline.saturating_sub(now))? {
                    BusEvent::Byte(byte) => return Ok(Some(byte)),
                    BusEvent::Timeout => return Ok(None),
                    BusEvent::ParityError => {
                        return Err(EspRmtRxBusError::Protocol(
                            sdi12_bus::protocol::Error::ParityError,
                        ));
                    }
                    BusEvent::FramingError => {
                        return Err(EspRmtRxBusError::Protocol(
                            sdi12_bus::protocol::Error::FramingError,
                        ));
                    }
                    BusEvent::BusContention => {
                        return Err(EspRmtRxBusError::Protocol(
                            sdi12_bus::protocol::Error::BusContention,
                        ));
                    }
                    BusEvent::Break(_) | BusEvent::Idle(_) => {}
                }
            }
        }

        fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            let idle_threshold_ticks = self.byte_read_idle_threshold_ticks(timeout);
            let idle_allowance = self.ticks_to_duration(idle_threshold_ticks);
            let payload_start_deadline = self.deadline(timeout)?;
            let deadline = self.deadline(self.read_event_wait_duration(timeout, idle_allowance))?;
            loop {
                if let Some(event) = self.pop_event() {
                    if self.read_idle_mode == RmtRxReadIdleMode::CaptureUntilPayloadStart
                        && matches!(event, BusEvent::Idle(_))
                        && self.timer.now() < payload_start_deadline
                    {
                        continue;
                    }
                    return Ok(event);
                }
                let poll = self.poll_stream_once(idle_threshold_ticks)?;
                if let Some(event) = self.pop_event() {
                    if self.read_idle_mode == RmtRxReadIdleMode::CaptureUntilPayloadStart
                        && matches!(event, BusEvent::Idle(_))
                        && self.timer.now() < payload_start_deadline
                    {
                        continue;
                    }
                    return Ok(event);
                }
                if matches!(poll, RxStreamPoll::End { .. }) {
                    if self.read_idle_mode == RmtRxReadIdleMode::CaptureUntilPayloadStart
                        && self.timer.now() < payload_start_deadline
                    {
                        continue;
                    }
                    return Ok(BusEvent::Timeout);
                }
                if !self.wait_until_deadline(deadline)? {
                    return Ok(BusEvent::Timeout);
                }
            }
        }
    }

    impl<T, const EVENTS: usize, const RUNS: usize> Flush for EspRmtRxBus<'_, T, EVENTS, RUNS> {
        fn flush(&mut self) -> Result<(), Self::Error> {
            if self.stream.is_some() {
                let _ = self.poll_stream_once(
                    self.byte_read_idle_threshold_ticks(sdi12_bus::RESPONSE_START_RECEIVE_MAX),
                );
            }
            self.cancel_stream();
            self.clear_decoded();
            Ok(())
        }
    }

    impl<T, const EVENTS: usize, const RUNS: usize> ArmRxAfterLocalTx
        for EspRmtRxBus<'_, T, EVENTS, RUNS>
    {
        fn arm_rx_after_local_tx(&mut self) -> Result<(), Self::Error> {
            self.require_initial_marking_before_decode(post_tx_initial_mark_qualifier());
            self.ensure_stream_started(RMT_RX_RESPONSE_START_IDLE_THRESHOLD_TICKS)
        }

        fn take_response_mark_delay_override(&mut self) -> Option<Duration> {
            self.response_mark_delay_override.take()
        }
    }

    impl<T, const EVENTS: usize, const RUNS: usize> PrepareLocalTx
        for EspRmtRxBus<'_, T, EVENTS, RUNS>
    {
        fn prepare_for_local_tx(&mut self) -> Result<(), Self::Error> {
            self.flush()
        }
    }

    impl<T, const EVENTS: usize, const RUNS: usize> WaitForEvent for EspRmtRxBus<'_, T, EVENTS, RUNS>
    where
        T: Timer,
    {
        fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            self.read_event(timeout)
        }
    }

    impl<T, const EVENTS: usize, const RUNS: usize> DetectBreak for EspRmtRxBus<'_, T, EVENTS, RUNS>
    where
        T: Timer,
    {
        fn wait_for_break(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
            let deadline = self.deadline(timeout)?;
            loop {
                if let Some(duration) = self.pop_run(LineState::Spacing) {
                    self.discard_front_matching_event(|event| matches!(event, BusEvent::Break(_)));
                    return Ok(Some(duration));
                }
                let _ = self.poll_stream_once(RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS)?;
                if let Some(duration) = self.pop_run(LineState::Spacing) {
                    self.discard_front_matching_event(|event| matches!(event, BusEvent::Break(_)));
                    return Ok(Some(duration));
                }
                if !self.wait_until_deadline(deadline)? {
                    return Ok(None);
                }
            }
        }
    }

    impl<T, const EVENTS: usize, const RUNS: usize> DetectIdle for EspRmtRxBus<'_, T, EVENTS, RUNS>
    where
        T: Timer,
    {
        fn wait_for_idle(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
            let deadline = self.deadline(timeout)?;
            loop {
                if let Some(duration) = self.pop_run(LineState::Marking) {
                    self.discard_front_matching_event(|event| matches!(event, BusEvent::Idle(_)));
                    return Ok(Some(duration));
                }
                let _ = self.poll_stream_once(RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS)?;
                if let Some(duration) = self.pop_run(LineState::Marking) {
                    self.discard_front_matching_event(|event| matches!(event, BusEvent::Idle(_)));
                    return Ok(Some(duration));
                }
                if !self.wait_until_deadline(deadline)? {
                    return Ok(None);
                }
            }
        }
    }

    #[cfg(feature = "async")]
    pub struct AsyncEspRmtRxBus<'d, const EVENTS: usize, const RUNS: usize> {
        rx: Option<Channel<'d, Async, Rx>>,
        stream: Option<AsyncRxStreamingTransaction<'d>>,
        levels: RmtLineLevels,
        tick_micros: u64,
        mode: FrameMode,
        terminal_idle: Duration,
        initial_mark_required: Option<Duration>,
        initial_mark_accumulated: Duration,
        response_mark_delay_override: Option<Duration>,
        read_idle_mode: RmtRxReadIdleMode,
        current_idle_threshold_ticks: Option<u16>,
        decoder: sdi12_waveform::EdgeDecoder<RUNS>,
        events: heapless::Deque<BusEvent, EVENTS>,
        trace_events: heapless::Deque<BusEvent, EVENTS>,
        runs: heapless::Deque<super::EdgeRun, RUNS>,
        trace_runs: heapless::Deque<super::EdgeRun, RUNS>,
        debug_stats: EspRmtRxDebugStats,
        current_capture_stats: EspRmtRxCaptureStats,
        last_completed_capture_stats: EspRmtRxCaptureStats,
        last_timeout_capture_stats: EspRmtRxCaptureStats,
    }

    #[cfg(feature = "async")]
    impl<'d, const EVENTS: usize, const RUNS: usize> AsyncEspRmtRxBus<'d, EVENTS, RUNS> {
        pub fn new(rx: Channel<'d, Async, Rx>, levels: RmtLineLevels) -> Self {
            Self {
                rx: Some(rx),
                stream: None,
                levels,
                tick_micros: u64::from(RMT_RX_TICK_US),
                mode: FrameMode::Ascii7E1,
                terminal_idle: Duration::from_micros(
                    u64::from(RMT_RX_TERMINAL_IDLE_THRESHOLD_TICKS)
                        .saturating_mul(u64::from(RMT_RX_TICK_US)),
                ),
                initial_mark_required: None,
                initial_mark_accumulated: Duration::zero(),
                response_mark_delay_override: None,
                read_idle_mode: RmtRxReadIdleMode::Terminal,
                current_idle_threshold_ticks: None,
                decoder: sdi12_waveform::EdgeDecoder::with_initial_state(
                    FrameMode::Ascii7E1,
                    LineState::Marking,
                ),
                events: heapless::Deque::new(),
                trace_events: heapless::Deque::new(),
                runs: heapless::Deque::new(),
                trace_runs: heapless::Deque::new(),
                debug_stats: EspRmtRxDebugStats::default(),
                current_capture_stats: EspRmtRxCaptureStats::default(),
                last_completed_capture_stats: EspRmtRxCaptureStats::default(),
                last_timeout_capture_stats: EspRmtRxCaptureStats::default(),
            }
        }

        pub fn into_parts(self) -> Channel<'d, Async, Rx> {
            self.rx
                .expect("RMT RX channel should be present outside active transactions")
        }

        pub const fn frame_mode(&self) -> FrameMode {
            self.mode
        }

        pub const fn terminal_idle(&self) -> Duration {
            self.terminal_idle
        }

        pub fn set_terminal_idle(&mut self, duration: Duration) {
            self.terminal_idle = duration;
        }

        pub const fn tick_micros(&self) -> u64 {
            self.tick_micros
        }

        pub fn set_tick_micros(&mut self, tick_micros: u64) {
            self.tick_micros = tick_micros.max(1);
        }

        pub fn debug_trace_runs(&self) -> impl Iterator<Item = &super::EdgeRun> {
            self.trace_runs.iter()
        }

        pub fn debug_trace_events(&self) -> impl Iterator<Item = &BusEvent> {
            self.trace_events.iter()
        }

        pub const fn debug_initial_mark_required(&self) -> Option<Duration> {
            self.initial_mark_required
        }

        pub const fn debug_initial_mark_accumulated(&self) -> Duration {
            self.initial_mark_accumulated
        }

        pub const fn debug_rx_stats(&self) -> EspRmtRxDebugStats {
            self.debug_stats
        }

        pub const fn debug_current_capture_stats(&self) -> EspRmtRxCaptureStats {
            self.current_capture_stats
        }

        pub const fn debug_last_completed_capture_stats(&self) -> EspRmtRxCaptureStats {
            self.last_completed_capture_stats
        }

        pub const fn debug_last_timeout_capture_stats(&self) -> EspRmtRxCaptureStats {
            self.last_timeout_capture_stats
        }

        pub fn debug_reset_rx_stats(&mut self) {
            self.debug_stats = EspRmtRxDebugStats::default();
            self.current_capture_stats = EspRmtRxCaptureStats::default();
            self.last_completed_capture_stats = EspRmtRxCaptureStats::default();
            self.last_timeout_capture_stats = EspRmtRxCaptureStats::default();
        }

        fn clear_decoded(&mut self) {
            self.events.clear();
            self.trace_events.clear();
            self.runs.clear();
            self.trace_runs.clear();
            self.initial_mark_required = None;
            self.initial_mark_accumulated = Duration::zero();
            self.response_mark_delay_override = None;
            self.read_idle_mode = RmtRxReadIdleMode::Terminal;
            self.reset_decoder();
        }

        fn clear_decoded_preserving_trace(&mut self) {
            self.events.clear();
            self.trace_events.clear();
            self.runs.clear();
            self.initial_mark_required = None;
            self.initial_mark_accumulated = Duration::zero();
            self.response_mark_delay_override = None;
            self.read_idle_mode = RmtRxReadIdleMode::Terminal;
            self.reset_decoder();
        }

        pub fn require_initial_marking_before_decode(&mut self, duration: Duration) {
            self.cancel_stream();
            self.clear_decoded();
            if duration.as_micros() > 0 {
                self.initial_mark_required = Some(duration);
                self.read_idle_mode = RmtRxReadIdleMode::CaptureUntilPayloadStart;
            }
        }

        fn reset_decoder(&mut self) {
            self.decoder =
                sdi12_waveform::EdgeDecoder::with_initial_state(self.mode, LineState::Marking);
        }

        fn cancel_stream(&mut self) {
            if let Some(stream) = self.stream.take() {
                self.rx = Some(stream.cancel());
                self.current_idle_threshold_ticks = None;
                self.debug_stats.stream_cancels = self.debug_stats.stream_cancels.saturating_add(1);
            }
        }

        fn abort_stream_capture(&mut self) {
            self.debug_stats.stream_aborts = self.debug_stats.stream_aborts.saturating_add(1);
            self.cancel_stream();
            self.clear_decoded_preserving_trace();
        }

        fn ensure_stream_started(
            &mut self,
            idle_threshold_ticks: u16,
        ) -> Result<(), EspRmtRxBusError> {
            if let Some(stream) = self.stream.as_mut() {
                if self.current_idle_threshold_ticks != Some(idle_threshold_ticks) {
                    stream.set_idle_threshold(idle_threshold_ticks);
                    self.current_idle_threshold_ticks = Some(idle_threshold_ticks);
                    self.debug_stats.threshold_updates =
                        self.debug_stats.threshold_updates.saturating_add(1);
                    self.debug_stats.last_idle_threshold_ticks = Some(idle_threshold_ticks);
                    self.current_capture_stats.threshold_updates = self
                        .current_capture_stats
                        .threshold_updates
                        .saturating_add(1);
                    self.current_capture_stats.last_idle_threshold_ticks =
                        Some(idle_threshold_ticks);
                }
                return Ok(());
            }
            let mut rx = self.rx.take().ok_or(EspRmtRxBusError::ChannelTaken)?;
            rx.set_idle_threshold(idle_threshold_ticks);
            self.stream = Some(rx.receive_streaming());
            self.current_idle_threshold_ticks = Some(idle_threshold_ticks);
            self.debug_stats.stream_starts = self.debug_stats.stream_starts.saturating_add(1);
            self.debug_stats.last_idle_threshold_ticks = Some(idle_threshold_ticks);
            self.current_capture_stats = EspRmtRxCaptureStats {
                active: true,
                last_idle_threshold_ticks: Some(idle_threshold_ticks),
                ..EspRmtRxCaptureStats::default()
            };
            Ok(())
        }

        fn poll_stream_once(
            &mut self,
            idle_threshold_ticks: u16,
        ) -> Result<RxStreamPoll, EspRmtRxBusError> {
            self.ensure_stream_started(idle_threshold_ticks)?;
            let mut stream = self.stream.take().ok_or(EspRmtRxBusError::ChannelTaken)?;
            self.record_hardware_snapshot(stream.debug_snapshot());
            let poll = match stream.poll_drain(|code| self.feed_pulse_code(code)) {
                Ok(poll) => poll,
                Err(error) => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.rx = Some(stream.cancel());
                    self.current_idle_threshold_ticks = None;
                    self.reset_decoder();
                    self.debug_stats.polls_error = self.debug_stats.polls_error.saturating_add(1);
                    self.current_capture_stats.polls_error =
                        self.current_capture_stats.polls_error.saturating_add(1);
                    self.current_capture_stats.active = false;
                    self.last_completed_capture_stats = self.current_capture_stats;
                    return Err(error);
                }
            };
            self.finish_stream_poll(stream, poll)
        }

        async fn wait_stream_once_until(
            &mut self,
            idle_threshold_ticks: u16,
            deadline: Duration,
        ) -> Result<Option<RxStreamPoll>, EspRmtRxBusError> {
            self.ensure_stream_started(idle_threshold_ticks)?;
            let now = Self::instant_now();
            if now >= deadline {
                self.debug_stats.timeout_aborts = self.debug_stats.timeout_aborts.saturating_add(1);
                self.current_capture_stats.active = false;
                self.last_timeout_capture_stats = self.current_capture_stats;
                self.abort_stream_capture();
                return Ok(None);
            }

            let mut stream = self.stream.take().ok_or(EspRmtRxBusError::ChannelTaken)?;
            self.record_hardware_snapshot(stream.debug_snapshot());
            let remaining = deadline.saturating_sub(now);
            let result = embassy_time::with_timeout(
                to_embassy_duration(remaining),
                stream.wait_drain(|code| self.feed_pulse_code(code)),
            )
            .await;

            let poll = match result {
                Ok(Ok(poll)) => poll,
                Ok(Err(error)) => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.rx = Some(stream.cancel());
                    self.current_idle_threshold_ticks = None;
                    self.reset_decoder();
                    self.debug_stats.polls_error = self.debug_stats.polls_error.saturating_add(1);
                    self.current_capture_stats.polls_error =
                        self.current_capture_stats.polls_error.saturating_add(1);
                    self.current_capture_stats.active = false;
                    self.last_completed_capture_stats = self.current_capture_stats;
                    return Err(error);
                }
                Err(_) => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.stream = Some(stream);
                    self.debug_stats.timeout_aborts =
                        self.debug_stats.timeout_aborts.saturating_add(1);
                    self.current_capture_stats.active = false;
                    self.last_timeout_capture_stats = self.current_capture_stats;
                    self.abort_stream_capture();
                    return Ok(None);
                }
            };

            self.finish_stream_poll(stream, poll).map(Some)
        }

        fn finish_stream_poll(
            &mut self,
            stream: AsyncRxStreamingTransaction<'d>,
            poll: RxStreamPoll,
        ) -> Result<RxStreamPoll, EspRmtRxBusError> {
            match poll {
                RxStreamPoll::Pending => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.debug_stats.polls_pending =
                        self.debug_stats.polls_pending.saturating_add(1);
                    self.current_capture_stats.polls_pending =
                        self.current_capture_stats.polls_pending.saturating_add(1);
                    self.stream = Some(stream);
                }
                RxStreamPoll::Drained { total } => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.debug_stats.polls_drained =
                        self.debug_stats.polls_drained.saturating_add(1);
                    self.debug_stats.last_poll_total = total;
                    self.current_capture_stats.polls_drained =
                        self.current_capture_stats.polls_drained.saturating_add(1);
                    self.current_capture_stats.last_poll_total = total;
                    self.stream = Some(stream);
                }
                RxStreamPoll::End { total } => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.debug_stats.polls_end = self.debug_stats.polls_end.saturating_add(1);
                    self.debug_stats.last_poll_total = total;
                    self.current_capture_stats.polls_end =
                        self.current_capture_stats.polls_end.saturating_add(1);
                    self.current_capture_stats.last_poll_total = total;
                    self.feed_terminal_idle()?;
                    self.reset_decoder();
                    self.rx = Some(stream.into_channel());
                    self.current_idle_threshold_ticks = None;
                    self.current_capture_stats.active = false;
                    self.last_completed_capture_stats = self.current_capture_stats;
                }
                RxStreamPoll::Error { total } => {
                    self.record_hardware_snapshot(stream.debug_snapshot());
                    self.debug_stats.polls_error = self.debug_stats.polls_error.saturating_add(1);
                    self.debug_stats.last_poll_total = total;
                    self.current_capture_stats.polls_error =
                        self.current_capture_stats.polls_error.saturating_add(1);
                    self.current_capture_stats.last_poll_total = total;
                    self.feed_terminal_idle()?;
                    self.reset_decoder();
                    self.rx = Some(stream.into_channel());
                    self.current_idle_threshold_ticks = None;
                    self.current_capture_stats.active = false;
                    self.last_completed_capture_stats = self.current_capture_stats;
                    return Err(EspRmtRxBusError::Rmt(HalRmtError::ReceiverError));
                }
            }

            Ok(poll)
        }

        fn record_hardware_snapshot(&mut self, snapshot: RxStreamDebugSnapshot) {
            let hardware = EspRmtRxHardwareStats {
                stream_completed: snapshot.completed,
                stream_total: snapshot.total,
                hw_offset: snapshot.hw_offset,
                memsize_codes: snapshot.memsize_codes,
                rx_enabled: snapshot.rx_enabled,
                mem_owner: snapshot.mem_owner,
                idle_threshold: snapshot.idle_threshold,
                raw_end: snapshot.raw_end,
                raw_error: snapshot.raw_error,
                raw_threshold: snapshot.raw_threshold,
            };
            self.debug_stats.last_hardware = hardware;
            self.current_capture_stats.last_hardware = hardware;
        }

        fn feed_pulse_code(&mut self, code: PulseCode) -> Result<(), EspRmtRxBusError> {
            self.debug_stats.raw_pulse_codes = self.debug_stats.raw_pulse_codes.saturating_add(1);
            self.current_capture_stats.raw_pulse_codes =
                self.current_capture_stats.raw_pulse_codes.saturating_add(1);
            if code.length1() == 0 {
                return Ok(());
            }
            self.feed_half(rmt_half_from_hal(code.level1(), code.length1()))?;
            if code.length2() == 0 {
                return Ok(());
            }
            self.feed_half(rmt_half_from_hal(code.level2(), code.length2()))
        }

        fn feed_half(&mut self, half: super::RmtHalfPulse) -> Result<(), EspRmtRxBusError> {
            self.debug_stats.raw_half_pulses = self.debug_stats.raw_half_pulses.saturating_add(1);
            self.current_capture_stats.raw_half_pulses =
                self.current_capture_stats.raw_half_pulses.saturating_add(1);
            let run = edge_run_from_rmt_half(self.levels, half, self.tick_micros);
            self.push_trace_run(run);
            if self.consume_initial_mark_qualifier(run)? {
                return Ok(());
            }
            self.feed_run(run)
        }

        fn feed_run(&mut self, run: super::EdgeRun) -> Result<(), EspRmtRxBusError> {
            if self.read_idle_mode == RmtRxReadIdleMode::CaptureUntilPayloadStart
                && run.state == LineState::Spacing
                && run.duration < sdi12_bus::BREAK_RECOGNIZE_ALWAYS
            {
                self.read_idle_mode = RmtRxReadIdleMode::Terminal;
            }
            self.push_run(run)?;
            let events = &mut self.events;
            let trace_events = &mut self.trace_events;
            self.decoder
                .feed_run(run.state, run.duration, |event| {
                    if trace_events.is_full() {
                        let _ = trace_events.pop_front();
                    }
                    let _ = trace_events.push_back(event);
                    events
                        .push_back(event)
                        .map_err(|_| RmtRxBufferError::EventQueueFull)
                })
                .map_err(EspRmtRxBusError::from_decode_error)
        }

        fn consume_initial_mark_qualifier(
            &mut self,
            run: super::EdgeRun,
        ) -> Result<bool, EspRmtRxBusError> {
            let Some(required) = self.initial_mark_required else {
                return Ok(false);
            };

            match run.state {
                LineState::Marking => {
                    self.initial_mark_accumulated =
                        self.initial_mark_accumulated.saturating_add(run.duration);
                    if self.initial_mark_accumulated >= required {
                        let qualified_mark =
                            super::EdgeRun::new(LineState::Marking, self.initial_mark_accumulated);
                        self.initial_mark_required = None;
                        self.initial_mark_accumulated = Duration::zero();
                        self.reset_decoder();
                        self.feed_run(qualified_mark)?;
                    }
                }
                LineState::Spacing => {
                    if run.duration < sdi12_bus::BREAK_RECOGNIZE_ALWAYS {
                        self.initial_mark_required = None;
                        self.initial_mark_accumulated = Duration::zero();
                        self.reset_decoder();
                        self.feed_run(run)?;
                        return Ok(true);
                    }
                    self.initial_mark_accumulated = Duration::zero();
                }
            }

            Ok(true)
        }

        fn feed_terminal_idle(&mut self) -> Result<(), EspRmtRxBusError> {
            self.debug_stats.terminal_idle_feeds =
                self.debug_stats.terminal_idle_feeds.saturating_add(1);
            let terminal_idle = self.terminal_idle_duration();
            self.response_mark_delay_override = Some(
                super::response_mark_delay_after_terminal_marking(terminal_idle),
            );
            self.push_run(super::EdgeRun::new(LineState::Marking, terminal_idle))?;
            let events = &mut self.events;
            let trace_events = &mut self.trace_events;
            finish_rmt_rx_capture(&mut self.decoder, terminal_idle, |event| {
                if trace_events.is_full() {
                    let _ = trace_events.pop_front();
                }
                let _ = trace_events.push_back(event);
                events
                    .push_back(event)
                    .map_err(|_| RmtRxBufferError::EventQueueFull)
            })
            .map_err(EspRmtRxBusError::from_decode_error)
        }

        fn push_run(&mut self, run: super::EdgeRun) -> Result<(), EspRmtRxBusError> {
            if run.duration.as_micros() == 0 {
                return Ok(());
            }
            let minimum = match run.state {
                LineState::Spacing => sdi12_bus::BREAK_RECOGNIZE_MIN,
                LineState::Marking => sdi12_bus::MARK_RECOGNIZE_MIN,
            };
            if run.duration < minimum {
                return Ok(());
            }
            if let Some(last) = self.runs.back_mut() {
                if last.state == run.state {
                    last.duration = last.duration.saturating_add(run.duration);
                    return Ok(());
                }
            }
            self.runs
                .push_back(run)
                .map_err(|_| EspRmtRxBusError::Buffer(RmtRxBufferError::RunQueueFull))
        }

        fn push_trace_run(&mut self, run: super::EdgeRun) {
            if run.duration.as_micros() == 0 {
                return;
            }
            if let Some(last) = self.trace_runs.back_mut() {
                if last.state == run.state {
                    last.duration = last.duration.saturating_add(run.duration);
                    return;
                }
            }
            if self.trace_runs.is_full() {
                let _ = self.trace_runs.pop_front();
            }
            let _ = self.trace_runs.push_back(run);
        }

        fn pop_event(&mut self) -> Option<BusEvent> {
            self.events.pop_front()
        }

        fn discard_front_matching_event(&mut self, mut matches: impl FnMut(BusEvent) -> bool) {
            if let Some(event) = self.events.front().copied() {
                if matches(event) {
                    let _ = self.events.pop_front();
                }
            }
        }

        fn pop_run(&mut self, state: LineState) -> Option<Duration> {
            while let Some(run) = self.runs.pop_front() {
                if run.state == state {
                    return Some(run.duration);
                }
            }
            None
        }

        fn deadline(timeout: Duration) -> Duration {
            Self::instant_now().saturating_add(timeout)
        }

        fn instant_now() -> Duration {
            Duration::from_micros(embassy_time::Instant::now().as_micros())
        }

        fn byte_read_idle_threshold_ticks(&self, timeout: Duration) -> u16 {
            match self.read_idle_mode {
                RmtRxReadIdleMode::Terminal => self.terminal_idle_threshold_ticks(),
                RmtRxReadIdleMode::CaptureUntilPayloadStart => {
                    if timeout >= sdi12_bus::IDLE_BEFORE_BREAK_REQUIRED {
                        RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS
                    } else {
                        RMT_RX_RESPONSE_START_IDLE_THRESHOLD_TICKS
                    }
                }
            }
        }

        fn terminal_idle_threshold_ticks(&self) -> u16 {
            let configured = self.duration_to_ticks(self.terminal_idle);
            match self.mode {
                FrameMode::Binary8N1 | FrameMode::PackedAscii7E1Over8N1 => {
                    configured.max(RMT_RX_BINARY_TERMINAL_IDLE_THRESHOLD_TICKS)
                }
                FrameMode::Ascii7E1 => configured,
            }
        }

        fn terminal_idle_duration(&self) -> Duration {
            self.ticks_to_duration(self.terminal_idle_threshold_ticks())
        }

        fn ticks_to_duration(&self, ticks: u16) -> Duration {
            Duration::from_micros(u64::from(ticks).saturating_mul(self.tick_micros))
        }

        fn duration_to_ticks(&self, duration: Duration) -> u16 {
            let micros = duration.as_micros();
            let ticks =
                micros.saturating_add(self.tick_micros.saturating_sub(1)) / self.tick_micros;
            ticks.min(u16::MAX as u64) as u16
        }

        fn read_event_wait_duration(
            &self,
            timeout: Duration,
            idle_allowance: Duration,
        ) -> Duration {
            let byte_deadline =
                sdi12_bus::byte_completion_timeout(timeout).saturating_add(idle_allowance);
            if self.read_idle_mode == RmtRxReadIdleMode::CaptureUntilPayloadStart {
                duration_max(byte_deadline, RMT_RX_POST_TX_CAPTURE_COMPLETION_MAX)
            } else {
                byte_deadline
            }
        }
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> ErrorType for AsyncEspRmtRxBus<'_, EVENTS, RUNS> {
        type Error = EspRmtRxBusError;
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> AsyncSetFrameMode
        for AsyncEspRmtRxBus<'_, EVENTS, RUNS>
    {
        async fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
            if self.mode != mode {
                self.cancel_stream();
                self.mode = mode;
                self.clear_decoded();
            }
            self.decoder.set_frame_mode(mode);
            Ok(())
        }
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> AsyncReleaseLine
        for AsyncEspRmtRxBus<'_, EVENTS, RUNS>
    {
        async fn release_line(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> AsyncDelay for AsyncEspRmtRxBus<'_, EVENTS, RUNS> {
        async fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
            embassy_time::Timer::after(to_embassy_duration(duration)).await;
            Ok(())
        }
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> AsyncMonotonicClock
        for AsyncEspRmtRxBus<'_, EVENTS, RUNS>
    {
        async fn now(&mut self) -> Result<Duration, Self::Error> {
            Ok(Self::instant_now())
        }
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> AsyncReadByte for AsyncEspRmtRxBus<'_, EVENTS, RUNS> {
        async fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
            let deadline = Self::deadline(timeout);
            loop {
                let now = Self::instant_now();
                if now >= deadline {
                    return Ok(None);
                }
                match self.read_event(deadline.saturating_sub(now)).await? {
                    BusEvent::Byte(byte) => return Ok(Some(byte)),
                    BusEvent::Timeout => return Ok(None),
                    BusEvent::ParityError => {
                        return Err(EspRmtRxBusError::Protocol(
                            sdi12_bus::protocol::Error::ParityError,
                        ));
                    }
                    BusEvent::FramingError => {
                        return Err(EspRmtRxBusError::Protocol(
                            sdi12_bus::protocol::Error::FramingError,
                        ));
                    }
                    BusEvent::BusContention => {
                        return Err(EspRmtRxBusError::Protocol(
                            sdi12_bus::protocol::Error::BusContention,
                        ));
                    }
                    BusEvent::Break(_) | BusEvent::Idle(_) => {}
                }
            }
        }

        async fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            let idle_threshold_ticks = self.byte_read_idle_threshold_ticks(timeout);
            let idle_allowance = self.ticks_to_duration(idle_threshold_ticks);
            let payload_start_deadline = Self::deadline(timeout);
            let deadline = Self::deadline(self.read_event_wait_duration(timeout, idle_allowance));
            loop {
                if let Some(event) = self.pop_event() {
                    if self.read_idle_mode == RmtRxReadIdleMode::CaptureUntilPayloadStart
                        && matches!(event, BusEvent::Idle(_))
                        && Self::instant_now() < payload_start_deadline
                    {
                        continue;
                    }
                    return Ok(event);
                }
                let Some(poll) = self
                    .wait_stream_once_until(idle_threshold_ticks, deadline)
                    .await?
                else {
                    return Ok(BusEvent::Timeout);
                };
                if let Some(event) = self.pop_event() {
                    if self.read_idle_mode == RmtRxReadIdleMode::CaptureUntilPayloadStart
                        && matches!(event, BusEvent::Idle(_))
                        && Self::instant_now() < payload_start_deadline
                    {
                        continue;
                    }
                    return Ok(event);
                }
                if matches!(poll, RxStreamPoll::End { .. }) {
                    if self.read_idle_mode == RmtRxReadIdleMode::CaptureUntilPayloadStart
                        && Self::instant_now() < payload_start_deadline
                    {
                        continue;
                    }
                    return Ok(BusEvent::Timeout);
                }
            }
        }
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> AsyncFlush for AsyncEspRmtRxBus<'_, EVENTS, RUNS> {
        async fn flush(&mut self) -> Result<(), Self::Error> {
            if self.stream.is_some() {
                let _ = self.poll_stream_once(
                    self.byte_read_idle_threshold_ticks(sdi12_bus::RESPONSE_START_RECEIVE_MAX),
                );
            }
            self.cancel_stream();
            self.clear_decoded();
            Ok(())
        }
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> ArmRxAfterLocalTx
        for AsyncEspRmtRxBus<'_, EVENTS, RUNS>
    {
        fn arm_rx_after_local_tx(&mut self) -> Result<(), Self::Error> {
            self.require_initial_marking_before_decode(post_tx_initial_mark_qualifier());
            self.ensure_stream_started(RMT_RX_RESPONSE_START_IDLE_THRESHOLD_TICKS)
        }

        fn take_response_mark_delay_override(&mut self) -> Option<Duration> {
            self.response_mark_delay_override.take()
        }
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> PrepareLocalTx for AsyncEspRmtRxBus<'_, EVENTS, RUNS> {
        fn prepare_for_local_tx(&mut self) -> Result<(), Self::Error> {
            self.cancel_stream();
            self.clear_decoded();
            Ok(())
        }
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> AsyncWaitForEvent
        for AsyncEspRmtRxBus<'_, EVENTS, RUNS>
    {
        async fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            self.read_event(timeout).await
        }
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> AsyncDetectBreak
        for AsyncEspRmtRxBus<'_, EVENTS, RUNS>
    {
        async fn wait_for_break(
            &mut self,
            timeout: Duration,
        ) -> Result<Option<Duration>, Self::Error> {
            let deadline = Self::deadline(timeout);
            loop {
                if let Some(duration) = self.pop_run(LineState::Spacing) {
                    self.discard_front_matching_event(|event| matches!(event, BusEvent::Break(_)));
                    return Ok(Some(duration));
                }
                let Some(_) = self
                    .wait_stream_once_until(RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS, deadline)
                    .await?
                else {
                    return Ok(None);
                };
                if let Some(duration) = self.pop_run(LineState::Spacing) {
                    self.discard_front_matching_event(|event| matches!(event, BusEvent::Break(_)));
                    return Ok(Some(duration));
                }
            }
        }
    }

    #[cfg(feature = "async")]
    impl<const EVENTS: usize, const RUNS: usize> AsyncDetectIdle
        for AsyncEspRmtRxBus<'_, EVENTS, RUNS>
    {
        async fn wait_for_idle(
            &mut self,
            timeout: Duration,
        ) -> Result<Option<Duration>, Self::Error> {
            let deadline = Self::deadline(timeout);
            loop {
                if let Some(duration) = self.pop_run(LineState::Marking) {
                    self.discard_front_matching_event(|event| matches!(event, BusEvent::Idle(_)));
                    return Ok(Some(duration));
                }
                let Some(_) = self
                    .wait_stream_once_until(RMT_RX_CAPTURE_IDLE_THRESHOLD_TICKS, deadline)
                    .await?
                else {
                    return Ok(None);
                };
                if let Some(duration) = self.pop_run(LineState::Marking) {
                    self.discard_front_matching_event(|event| matches!(event, BusEvent::Idle(_)));
                    return Ok(Some(duration));
                }
            }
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
        deferred_response_mark: Option<DeferredResponseMark>,
        rx_needs_flush: bool,
        rx_armed_after_tx: bool,
    }

    #[derive(Debug, Clone, Copy)]
    struct DeferredResponseMark {
        started_at: Duration,
        duration: Duration,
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
                deferred_response_mark: None,
                rx_needs_flush: false,
                rx_armed_after_tx: false,
            }
        }

        pub fn try_new_released(
            tx: Channel<'d, Blocking, Tx>,
            inner: R,
            levels: RmtLineLevels,
        ) -> Result<Self, EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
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
            R: ArmRxAfterLocalTx + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
        {
            // DATA+DIR support for RMT TX belongs at this turnaround seam: put
            // the external transceiver in receive before emitting the marking
            // idle primer. The GPIO `DataDirLine` path proves the sequencing
            // first; a peripheral-gated RMT variant should preserve the same
            // mark-before-release invariant here.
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

        pub fn finish_local_tx(&mut self) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
        {
            // Symmetric DATA+DIR seam: complete pending RMT symbols before the
            // composed line releases or direction control returns to receive.
            self.materialize_deferred_response_mark()?;
            if self.half_pulses > 0 {
                self.flush()?;
            }
            Ok(())
        }

        pub fn prepare_rx_after_local_tx(&mut self) -> Result<Duration, EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
        {
            self.finish_local_tx()?;
            if let Some(mode) = self.pending_rx_mode.take() {
                self.inner
                    .set_frame_mode(mode)
                    .map_err(EspRmtTxBusError::Inner)?;
            }
            if self.rx_needs_flush {
                self.inner.flush().map_err(EspRmtTxBusError::Inner)?;
                self.inner
                    .arm_rx_after_local_tx()
                    .map_err(EspRmtTxBusError::Inner)?;
                self.rx_needs_flush = false;
            }
            Ok(Duration::zero())
        }

        fn begin_local_tx_if_prepared(&mut self) {
            if self.half_pulses == 0
                && self.deferred_response_mark.is_none()
                && !self.rx_needs_flush
            {
                self.expected_echo.clear();
            }
        }

        fn defer_response_mark(
            &mut self,
            duration: Duration,
        ) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: MonotonicClock,
        {
            self.begin_local_tx_if_prepared();
            self.deferred_response_mark = Some(DeferredResponseMark {
                started_at: self.inner.now().map_err(EspRmtTxBusError::Inner)?,
                duration,
            });
            Ok(())
        }

        fn materialize_deferred_response_mark(&mut self) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: MonotonicClock,
        {
            let Some(mark) = self.deferred_response_mark.take() else {
                return Ok(());
            };
            let now = self.inner.now().map_err(EspRmtTxBusError::Inner)?;
            let elapsed = now.saturating_sub(mark.started_at);
            let remaining = mark.duration.saturating_sub(elapsed);
            if remaining.as_micros() == 0 {
                return Ok(());
            }

            self.pending_drive = Some(LineState::Marking);
            self.append_pending_state(remaining)?;
            Ok(())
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
            R: ArmRxAfterLocalTx + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
        {
            self.materialize_deferred_response_mark()?;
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
            R: MonotonicClock,
        {
            self.materialize_deferred_response_mark()?;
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
            R: ArmRxAfterLocalTx + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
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
            self.deferred_response_mark = None;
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
            R: ArmRxAfterLocalTx + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
        {
            self.inner
                .prepare_for_local_tx()
                .map_err(EspRmtTxBusError::Inner)?;
            self.rx_armed_after_tx = false;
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
                    self.tx = Some(tx);
                    self.rx_needs_flush = true;
                    let arm_result = self.arm_inner_after_completed_tx();
                    self.expected_echo
                        .record_symbols(self.levels, &self.symbols[..symbol_count]);
                    arm_result?;
                    Ok(())
                }
                Err((error, tx)) => {
                    self.tx = Some(tx);
                    Err(EspRmtTxBusError::Rmt(error))
                }
            }
        }

        fn arm_inner_after_completed_tx(&mut self) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx + SetFrameMode,
        {
            if let Some(mode) = self.pending_rx_mode.take() {
                self.inner
                    .set_frame_mode(mode)
                    .map_err(EspRmtTxBusError::Inner)?;
            }
            self.inner
                .arm_rx_after_local_tx()
                .map_err(EspRmtTxBusError::Inner)?;
            self.rx_needs_flush = false;
            self.rx_armed_after_tx = true;
            Ok(())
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
        R: ArmRxAfterLocalTx + SetFrameMode,
    {
        fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
            let changed = self.mode != mode;
            self.mode = mode;
            if self.half_pulses == 0 {
                if changed {
                    self.inner
                        .set_frame_mode(mode)
                        .map_err(EspRmtTxBusError::Inner)?;
                    self.inner
                        .arm_rx_after_local_tx()
                        .map_err(EspRmtTxBusError::Inner)?;
                    self.rx_needs_flush = false;
                    self.rx_armed_after_tx = true;
                }
                self.pending_rx_mode = None;
            } else {
                self.pending_rx_mode = Some(mode);
            }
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
        R: ArmRxAfterLocalTx + Flush + MonotonicClock + PrepareLocalTx + ReleaseLine + SetFrameMode,
    {
        fn release_line(&mut self) -> Result<(), Self::Error> {
            self.finish_local_tx()?;
            self.inner.release_line().map_err(EspRmtTxBusError::Inner)
        }
    }

    impl<R, const SYMBOLS: usize> Delay for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx + Delay + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
    {
        fn delay(&mut self, mut duration: Duration) -> Result<(), Self::Error> {
            if self.pending_drive == Some(LineState::Marking)
                && duration == sdi12_bus::MARK_BEFORE_RESPONSE
            {
                if let Some(adjusted) = self.inner.take_response_mark_delay_override() {
                    duration = adjusted.min(duration);
                }
                return self.defer_response_mark(duration);
            }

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
        R: ArmRxAfterLocalTx + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
    {
        fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
            self.append_byte_or_flush(byte)
        }
    }

    impl<R, const SYMBOLS: usize> ReadByte for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx + PrepareLocalTx + ReadByte + Flush + MonotonicClock + SetFrameMode,
    {
        fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
            let elapsed = self.prepare_rx_after_local_tx()?;
            self.rx_armed_after_tx = false;
            self.inner
                .read_byte(timeout.saturating_sub(elapsed))
                .map_err(EspRmtTxBusError::Inner)
        }

        fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            let elapsed = self.prepare_rx_after_local_tx()?;
            self.rx_armed_after_tx = false;
            self.inner
                .read_event(timeout.saturating_sub(elapsed))
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    impl<R, const SYMBOLS: usize> Flush for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
    {
        fn flush(&mut self) -> Result<(), Self::Error> {
            self.materialize_deferred_response_mark()?;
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
        R: ArmRxAfterLocalTx + DetectBreak + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
    {
        fn wait_for_break(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
            let elapsed = self.prepare_rx_after_local_tx()?;
            self.inner
                .wait_for_break(timeout.saturating_sub(elapsed))
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    impl<R, const SYMBOLS: usize> DetectIdle for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx + DetectIdle + Flush + MonotonicClock + PrepareLocalTx + SetFrameMode,
    {
        fn wait_for_idle(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
            let elapsed = self.prepare_rx_after_local_tx()?;
            self.inner
                .wait_for_idle(timeout.saturating_sub(elapsed))
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    impl<R, const SYMBOLS: usize> WaitForEvent for EspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx
            + WaitForEvent
            + Flush
            + MonotonicClock
            + PrepareLocalTx
            + SetFrameMode,
    {
        fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            let elapsed = self.prepare_rx_after_local_tx()?;
            self.inner
                .wait_for_event(timeout.saturating_sub(elapsed))
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    #[cfg(feature = "async")]
    pub struct AsyncEspRmtTxBus<'d, R, const SYMBOLS: usize> {
        tx: Channel<'d, Async, Tx>,
        inner: R,
        levels: RmtLineLevels,
        mode: FrameMode,
        symbols: [RmtSymbol; SYMBOLS],
        pulse_codes: [PulseCode; SYMBOLS],
        expected_echo: ExpectedRmtEcho<SYMBOLS>,
        half_pulses: usize,
        pending_drive: Option<LineState>,
        pending_rx_mode: Option<FrameMode>,
        deferred_response_mark: Option<DeferredResponseMark>,
        rx_needs_flush: bool,
        rx_armed_after_tx: bool,
    }

    #[cfg(feature = "async")]
    impl<'d, R, const SYMBOLS: usize> AsyncEspRmtTxBus<'d, R, SYMBOLS> {
        pub fn new_unprimed(tx: Channel<'d, Async, Tx>, inner: R, levels: RmtLineLevels) -> Self {
            Self {
                tx,
                inner,
                levels,
                mode: FrameMode::Ascii7E1,
                symbols: [RmtSymbol::END; SYMBOLS],
                pulse_codes: [PulseCode::end_marker(); SYMBOLS],
                expected_echo: ExpectedRmtEcho::new(),
                half_pulses: 0,
                pending_drive: None,
                pending_rx_mode: Some(FrameMode::Ascii7E1),
                deferred_response_mark: None,
                rx_needs_flush: false,
                rx_armed_after_tx: false,
            }
        }

        pub async fn try_new_released(
            tx: Channel<'d, Async, Tx>,
            inner: R,
            levels: RmtLineLevels,
        ) -> Result<Self, EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx
                + AsyncFlush
                + AsyncMonotonicClock
                + AsyncSetFrameMode
                + ErrorType
                + PrepareLocalTx,
        {
            let mut bus = Self::new_unprimed(tx, inner, levels);
            bus.prime_released().await?;
            Ok(bus)
        }

        pub fn into_parts(self) -> (Channel<'d, Async, Tx>, R) {
            (self.tx, self.inner)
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

        pub async fn prime_released(&mut self) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx
                + AsyncFlush
                + AsyncMonotonicClock
                + AsyncSetFrameMode
                + ErrorType
                + PrepareLocalTx,
        {
            // DATA+DIR support for async RMT TX belongs at this turnaround
            // seam, mirroring the blocking path.
            self.flush().await?;
            if SYMBOLS < 2 {
                return Err(EspRmtTxBusError::Encode(RmtEncodeError::BufferTooSmall));
            }
            let marking = level_from_rmt(self.levels.level_for_state(LineState::Marking));
            self.pulse_codes[0] = PulseCode::new(marking, 1, marking, 1);
            self.pulse_codes[1] = PulseCode::end_marker();
            self.transmit_pulse_codes(2).await?;
            self.reset_tx_buffer();
            self.expected_echo.clear();
            Ok(())
        }

        pub async fn finish_local_tx(&mut self) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx
                + AsyncFlush
                + AsyncMonotonicClock
                + AsyncSetFrameMode
                + ErrorType
                + PrepareLocalTx,
        {
            // Symmetric DATA+DIR seam for async RMT TX: complete pending
            // symbols before release/receive handoff.
            self.materialize_deferred_response_mark().await?;
            if self.half_pulses > 0 {
                self.flush().await?;
            }
            Ok(())
        }

        pub async fn prepare_rx_after_local_tx(
            &mut self,
        ) -> Result<Duration, EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx
                + AsyncFlush
                + AsyncMonotonicClock
                + AsyncSetFrameMode
                + ErrorType
                + PrepareLocalTx,
        {
            self.finish_local_tx().await?;
            if let Some(mode) = self.pending_rx_mode.take() {
                self.inner
                    .set_frame_mode(mode)
                    .await
                    .map_err(EspRmtTxBusError::Inner)?;
            }
            if self.rx_needs_flush {
                self.inner.flush().await.map_err(EspRmtTxBusError::Inner)?;
                self.inner
                    .arm_rx_after_local_tx()
                    .map_err(EspRmtTxBusError::Inner)?;
                self.rx_needs_flush = false;
            }
            Ok(Duration::zero())
        }

        fn begin_local_tx_if_prepared(&mut self) {
            if self.half_pulses == 0
                && self.deferred_response_mark.is_none()
                && !self.rx_needs_flush
            {
                self.expected_echo.clear();
            }
        }

        async fn defer_response_mark(
            &mut self,
            duration: Duration,
        ) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: AsyncMonotonicClock + ErrorType,
        {
            self.begin_local_tx_if_prepared();
            self.deferred_response_mark = Some(DeferredResponseMark {
                started_at: self.inner.now().await.map_err(EspRmtTxBusError::Inner)?,
                duration,
            });
            Ok(())
        }

        async fn materialize_deferred_response_mark(
            &mut self,
        ) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: AsyncMonotonicClock + ErrorType,
        {
            let Some(mark) = self.deferred_response_mark.take() else {
                return Ok(());
            };
            let now = self.inner.now().await.map_err(EspRmtTxBusError::Inner)?;
            let elapsed = now.saturating_sub(mark.started_at);
            let remaining = mark.duration.saturating_sub(elapsed);
            if remaining.as_micros() == 0 {
                return Ok(());
            }

            self.pending_drive = Some(LineState::Marking);
            self.append_pending_state(remaining)?;
            Ok(())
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

        async fn append_pending_state_chunked(
            &mut self,
            duration: Duration,
        ) -> Result<bool, EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx
                + AsyncFlush
                + AsyncMonotonicClock
                + AsyncSetFrameMode
                + ErrorType
                + PrepareLocalTx,
        {
            self.materialize_deferred_response_mark().await?;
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
                            self.flush().await?;
                        }
                    }
                    Err(EspRmtTxBusError::Encode(RmtEncodeError::BufferTooSmall))
                        if self.half_pulses > 0 =>
                    {
                        self.flush().await?;
                    }
                    Err(error) => return Err(error),
                    Ok(false) => return Ok(false),
                }
            }
            Ok(true)
        }

        async fn append_byte(&mut self, byte: u8) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: AsyncMonotonicClock + ErrorType,
        {
            self.materialize_deferred_response_mark().await?;
            self.begin_local_tx_if_prepared();
            self.pending_drive = None;
            let mut encoder =
                RmtSymbolEncoder::resume(self.levels, &mut self.symbols, self.half_pulses);
            encoder.append_byte(self.mode, byte)?;
            ensure_finishable::<R::Error, SYMBOLS>(encoder.half_pulses())?;
            self.half_pulses = encoder.half_pulses();
            Ok(())
        }

        async fn append_byte_or_flush(&mut self, byte: u8) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx
                + AsyncFlush
                + AsyncMonotonicClock
                + AsyncSetFrameMode
                + ErrorType
                + PrepareLocalTx,
        {
            match self.append_byte(byte).await {
                Err(EspRmtTxBusError::Encode(RmtEncodeError::BufferTooSmall))
                    if self.half_pulses > 0 =>
                {
                    self.flush().await?;
                    self.append_byte(byte).await
                }
                result => result,
            }
        }

        fn reset_tx_buffer(&mut self) {
            self.half_pulses = 0;
            self.pending_drive = None;
            self.deferred_response_mark = None;
            for symbol in self.symbols.iter_mut() {
                *symbol = RmtSymbol::END;
            }
            for pulse_code in self.pulse_codes.iter_mut() {
                *pulse_code = PulseCode::end_marker();
            }
        }

        async fn transmit_pulse_codes(
            &mut self,
            symbol_count: usize,
        ) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx + AsyncSetFrameMode + ErrorType + PrepareLocalTx,
        {
            self.inner
                .prepare_for_local_tx()
                .map_err(EspRmtTxBusError::Inner)?;
            self.rx_armed_after_tx = false;
            let result =
                wait_tx_future_blocking(self.tx.transmit(&self.pulse_codes[..symbol_count]));
            match result {
                Ok(()) => {
                    self.rx_needs_flush = true;
                    let arm_result = self.arm_inner_after_completed_tx().await;
                    self.expected_echo
                        .record_symbols(self.levels, &self.symbols[..symbol_count]);
                    arm_result?;
                    Ok(())
                }
                Err(error) => Err(EspRmtTxBusError::Rmt(error)),
            }
        }

        async fn arm_inner_after_completed_tx(&mut self) -> Result<(), EspRmtTxBusError<R::Error>>
        where
            R: ArmRxAfterLocalTx + AsyncSetFrameMode + ErrorType,
        {
            if let Some(mode) = self.pending_rx_mode.take() {
                self.inner
                    .set_frame_mode(mode)
                    .await
                    .map_err(EspRmtTxBusError::Inner)?;
            }
            self.inner
                .arm_rx_after_local_tx()
                .map_err(EspRmtTxBusError::Inner)?;
            self.rx_needs_flush = false;
            self.rx_armed_after_tx = true;
            Ok(())
        }
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> ErrorType for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ErrorType,
    {
        type Error = EspRmtTxBusError<R::Error>;
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> AsyncSetFrameMode for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx + AsyncSetFrameMode + ErrorType,
    {
        async fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
            let changed = self.mode != mode;
            self.mode = mode;
            if self.half_pulses == 0 {
                if changed {
                    self.inner
                        .set_frame_mode(mode)
                        .await
                        .map_err(EspRmtTxBusError::Inner)?;
                    self.inner
                        .arm_rx_after_local_tx()
                        .map_err(EspRmtTxBusError::Inner)?;
                    self.rx_needs_flush = false;
                    self.rx_armed_after_tx = true;
                }
                self.pending_rx_mode = None;
            } else {
                self.pending_rx_mode = Some(mode);
            }
            Ok(())
        }
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> AsyncDriveLine for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ErrorType,
    {
        async fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
            self.pending_drive = Some(state);
            Ok(())
        }
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> AsyncReleaseLine for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx
            + AsyncFlush
            + AsyncMonotonicClock
            + AsyncReleaseLine
            + AsyncSetFrameMode
            + ErrorType
            + PrepareLocalTx,
    {
        async fn release_line(&mut self) -> Result<(), Self::Error> {
            self.finish_local_tx().await?;
            self.inner
                .release_line()
                .await
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> AsyncDelay for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx
            + AsyncDelay
            + AsyncFlush
            + AsyncMonotonicClock
            + AsyncSetFrameMode
            + ErrorType
            + PrepareLocalTx,
    {
        async fn delay(&mut self, mut duration: Duration) -> Result<(), Self::Error> {
            if self.pending_drive == Some(LineState::Marking)
                && duration == sdi12_bus::MARK_BEFORE_RESPONSE
            {
                if let Some(adjusted) = self.inner.take_response_mark_delay_override() {
                    duration = adjusted.min(duration);
                }
                return self.defer_response_mark(duration).await;
            }

            match self.append_pending_state_chunked(duration).await {
                Ok(true) => Ok(()),
                Err(error) => Err(error),
                Ok(false) => self
                    .inner
                    .delay(duration)
                    .await
                    .map_err(EspRmtTxBusError::Inner),
            }
        }
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> AsyncMonotonicClock for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: AsyncMonotonicClock + ErrorType,
    {
        async fn now(&mut self) -> Result<Duration, Self::Error> {
            self.inner.now().await.map_err(EspRmtTxBusError::Inner)
        }
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> AsyncWriteByte for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx
            + AsyncFlush
            + AsyncMonotonicClock
            + AsyncSetFrameMode
            + ErrorType
            + PrepareLocalTx,
    {
        async fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
            self.append_byte_or_flush(byte).await
        }
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> AsyncReadByte for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx
            + AsyncFlush
            + AsyncMonotonicClock
            + AsyncReadByte
            + AsyncSetFrameMode
            + ErrorType
            + PrepareLocalTx,
    {
        async fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
            let elapsed = self.prepare_rx_after_local_tx().await?;
            self.rx_armed_after_tx = false;
            self.inner
                .read_byte(timeout.saturating_sub(elapsed))
                .await
                .map_err(EspRmtTxBusError::Inner)
        }

        async fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            let elapsed = self.prepare_rx_after_local_tx().await?;
            self.rx_armed_after_tx = false;
            self.inner
                .read_event(timeout.saturating_sub(elapsed))
                .await
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> AsyncFlush for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx
            + AsyncFlush
            + AsyncMonotonicClock
            + AsyncSetFrameMode
            + ErrorType
            + PrepareLocalTx,
    {
        async fn flush(&mut self) -> Result<(), Self::Error> {
            self.materialize_deferred_response_mark().await?;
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
                    Ok(symbol_count)
                })();
                let result = match result {
                    Ok(symbol_count) => self.transmit_pulse_codes(symbol_count).await,
                    Err(error) => Err(error),
                };
                self.reset_tx_buffer();
                result
            }
        }
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> AsyncDetectBreak for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx
            + AsyncDetectBreak
            + AsyncFlush
            + AsyncMonotonicClock
            + AsyncSetFrameMode
            + ErrorType
            + PrepareLocalTx,
    {
        async fn wait_for_break(
            &mut self,
            timeout: Duration,
        ) -> Result<Option<Duration>, Self::Error> {
            let elapsed = self.prepare_rx_after_local_tx().await?;
            self.inner
                .wait_for_break(timeout.saturating_sub(elapsed))
                .await
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> AsyncDetectIdle for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx
            + AsyncDetectIdle
            + AsyncFlush
            + AsyncMonotonicClock
            + AsyncSetFrameMode
            + ErrorType
            + PrepareLocalTx,
    {
        async fn wait_for_idle(
            &mut self,
            timeout: Duration,
        ) -> Result<Option<Duration>, Self::Error> {
            let elapsed = self.prepare_rx_after_local_tx().await?;
            self.inner
                .wait_for_idle(timeout.saturating_sub(elapsed))
                .await
                .map_err(EspRmtTxBusError::Inner)
        }
    }

    #[cfg(feature = "async")]
    impl<R, const SYMBOLS: usize> AsyncWaitForEvent for AsyncEspRmtTxBus<'_, R, SYMBOLS>
    where
        R: ArmRxAfterLocalTx
            + AsyncFlush
            + AsyncMonotonicClock
            + AsyncSetFrameMode
            + AsyncWaitForEvent
            + ErrorType
            + PrepareLocalTx,
    {
        async fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            let elapsed = self.prepare_rx_after_local_tx().await?;
            self.inner
                .wait_for_event(timeout.saturating_sub(elapsed))
                .await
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

    fn duration_min(a: Duration, b: Duration) -> Duration {
        if a <= b { a } else { b }
    }

    fn duration_max(a: Duration, b: Duration) -> Duration {
        if a >= b { a } else { b }
    }

    #[cfg(feature = "async")]
    fn wait_tx_future_blocking(
        future: impl Future<Output = Result<(), HalRmtError>>,
    ) -> Result<(), HalRmtError> {
        // SDI-12 turnaround is tight enough that yielding between RMT TX
        // completion and RX re-arm can miss fast responder traffic. RMT still
        // owns the waveform timing; this only polls TX completion synchronously.
        let mut future = core::pin::pin!(future);
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(result) => return result,
                Poll::Pending => core::hint::spin_loop(),
            }
        }
    }

    #[cfg(feature = "async")]
    const fn to_embassy_duration(duration: Duration) -> embassy_time::Duration {
        embassy_time::Duration::from_micros(duration.as_micros())
    }

    fn post_tx_initial_mark_qualifier() -> Duration {
        // This guard is an adapter deglitch window, not a protocol assertion
        // that the recorder observed the sensor's entire mark-before-response
        // interval. On a real MCU the RX path may arm after local TX has
        // completed but after part of that marking interval has already
        // elapsed. Requiring a stable multi-bit mark avoids decoding local
        // turnaround chatter without discarding an otherwise valid response.
        Duration::from_micros(5_000)
    }

    fn rmt_half_from_hal(level: Level, ticks: u16) -> super::RmtHalfPulse {
        super::RmtHalfPulse::new(rmt_level_from_hal(level), ticks)
    }

    fn rmt_level_from_hal(level: Level) -> RmtLevel {
        match level {
            Level::Low => RmtLevel::Low,
            Level::High => RmtLevel::High,
        }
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
            .with_memsize(RMT_TX_STREAMING_MEMORY_BLOCKS)
            .with_idle_output(false)
            .with_carrier_modulation(false)
    }

    pub fn tx_open_drain_channel_config() -> TxChannelConfig {
        TxChannelConfig::default()
            .with_clk_divider(1)
            .with_memsize(RMT_TX_STREAMING_MEMORY_BLOCKS)
            .with_idle_output_level(Level::High)
            .with_idle_output(true)
            .with_carrier_modulation(false)
    }

    pub fn rx_break_detector_config() -> RxChannelConfig {
        RxChannelConfig::default()
            .with_clk_divider(1)
            .with_idle_threshold(ESP_RMT_BREAK_RECOGNIZE_ALWAYS_TICKS)
    }

    pub fn rx_streaming_channel_config(
        idle_threshold_ticks: u16,
        rx_threshold_codes: u16,
    ) -> RxChannelConfig {
        RxChannelConfig::default()
            .with_clk_divider(RMT_RX_TICK_US as u8)
            .with_filter_threshold(RMT_RX_FILTER_THRESHOLD_TICKS)
            .with_idle_threshold(idle_threshold_ticks)
            .with_memsize(RMT_RX_STREAMING_MEMORY_BLOCKS)
            .with_rx_threshold(rx_threshold_codes)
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
            EspBackend::TimerGpioBitbang { .. } => sdi12_bitbang::GPIO_INPUT_RELEASE_PROVENANCE,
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
            sdi12_bitbang::GPIO_INPUT_RELEASE_PROVENANCE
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
        assert_eq!(ESP_RMT_SENSOR_RESPONSE_MARK_TICKS, 8_330);
        assert_eq!(ESP_RMT_BREAK_RECOGNIZE_ALWAYS_TICKS, 12_000);

        let ascii_terminal_us =
            u64::from(ESP_RMT_RX_TERMINAL_IDLE_THRESHOLD_TICKS) * u64::from(ESP_RMT_RX_TICK_US);
        assert!(ascii_terminal_us > 6 * sdi12_bus::BIT_TIME_US);
        assert!(
            ascii_terminal_us + u64::from(ESP_RMT_SENSOR_RESPONSE_MARK_TICKS)
                < sdi12_bus::RESPONSE_START_MAX.as_micros()
        );

        let response_start_us = u64::from(ESP_RMT_RX_RESPONSE_START_IDLE_THRESHOLD_TICKS)
            * u64::from(ESP_RMT_RX_TICK_US);
        assert!(response_start_us >= sdi12_bus::RESPONSE_START_RECEIVE_MAX.as_micros());
        assert!(
            response_start_us
                <= sdi12_bus::RESPONSE_START_RECEIVE_MAX
                    .as_micros()
                    .saturating_add(u64::from(ESP_RMT_RX_TICK_US) * 100)
        );

        let binary_terminal_us = u64::from(ESP_RMT_RX_BINARY_TERMINAL_IDLE_THRESHOLD_TICKS)
            * u64::from(ESP_RMT_RX_TICK_US);
        assert!(binary_terminal_us > 9 * sdi12_bus::BIT_TIME_US);
    }

    #[test]
    fn response_mark_delay_credits_observed_post_stop_marking() {
        let terminal_marking = sdi12_bus::Duration::from_micros(
            u64::from(ESP_RMT_RX_TERMINAL_IDLE_THRESHOLD_TICKS) * u64::from(ESP_RMT_RX_TICK_US),
        );

        let delay = response_mark_delay_after_terminal_marking(terminal_marking);

        assert_eq!(
            delay,
            sdi12_bus::MARK_BEFORE_RESPONSE.saturating_sub(
                terminal_marking
                    .saturating_sub(sdi12_bus::Duration::from_micros(sdi12_bus::BIT_TIME_US))
            )
        );
        assert!(delay < sdi12_bus::MARK_BEFORE_RESPONSE);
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
