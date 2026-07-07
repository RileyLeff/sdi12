//! Raspberry Pi RP2040/RP2350 SDI-12 adapter bring-up crate.
//!
//! RP PIO is the intended strict-timing engine for Pico-family recorder and
//! responder support. This crate is the opt-in family boundary for that work:
//! it re-exports the generic semantic GPIO bus for early firmware structure,
//! records compile-checked target profiles, and keeps the hardware validation
//! checklist next to the API.
//!
//! With `pio-programs`, this crate also exposes compile-time assembled PIO
//! building blocks and SDI-12 negative-logic data-bit helpers for serial
//! traffic, line control, and break/idle run detection. These programs are
//! source-ready for the board adapter, but they are not timing-validated until
//! waveforms have been captured on RP2040/RP2350 hardware. With
//! `async` plus `embassy-rp2040` or `embassy-rp235x`, the crate also exposes a
//! target-checked async recorder and first responder buses over Embassy RP PIO.
//! The responder bus reconfigures one detector state machine between break and
//! marking-idle detection so TX, RX, line control, and detectors fit in one PIO
//! block. Hardware timing and detector margins still need measurement.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

#[cfg(all(
    target_arch = "arm",
    feature = "embassy-rp2040",
    feature = "embassy-rp235x"
))]
compile_error!("select either embassy-rp2040 or embassy-rp235x for an RP target, not both");

pub use sdi12_bitbang::GpioBus;
pub use sdi12_bus::line::{LevelMapping, SemanticLine, Timer};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RpBoard {
    Pico,
    PicoW,
    Pico2,
    Pico2W,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum PioInstance {
    Pio0,
    Pio1,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Role {
    Recorder,
    Sensor,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RpPioProfile {
    pub board: RpBoard,
    pub pio: PioInstance,
    pub data_pin: u8,
    pub role: Role,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RpGpioProfile {
    pub board: RpBoard,
    pub data_pin: u8,
    pub timer: &'static str,
    pub role: Role,
}

pub type RpBringupBus<L, T> = GpioBus<L, T>;

impl RpPioProfile {
    pub const fn new(board: RpBoard, pio: PioInstance, data_pin: u8, role: Role) -> Self {
        Self {
            board,
            pio,
            data_pin,
            role,
        }
    }

    pub const fn recorder(board: RpBoard, data_pin: u8) -> Self {
        Self::new(board, PioInstance::Pio0, data_pin, Role::Recorder)
    }

    pub const fn sensor(board: RpBoard, data_pin: u8) -> Self {
        Self::new(board, PioInstance::Pio0, data_pin, Role::Sensor)
    }
}

impl RpGpioProfile {
    pub const fn new(board: RpBoard, data_pin: u8, timer: &'static str, role: Role) -> Self {
        Self {
            board,
            data_pin,
            timer,
            role,
        }
    }

    pub const fn recorder(board: RpBoard, data_pin: u8, timer: &'static str) -> Self {
        Self::new(board, data_pin, timer, Role::Recorder)
    }

    pub const fn sensor(board: RpBoard, data_pin: u8, timer: &'static str) -> Self {
        Self::new(board, data_pin, timer, Role::Sensor)
    }
}

#[cfg(feature = "evidence")]
impl RpPioProfile {
    pub const fn evidence_board(self) -> sdi12_bringup::evidence::BoardFamily<'static> {
        match self.board {
            RpBoard::Pico => sdi12_bringup::evidence::BoardFamily::RpPico,
            RpBoard::PicoW => sdi12_bringup::evidence::BoardFamily::RpPicoW,
            RpBoard::Pico2 => sdi12_bringup::evidence::BoardFamily::RpPico2,
            RpBoard::Pico2W => sdi12_bringup::evidence::BoardFamily::RpPico2W,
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
            RpBoard::Pico | RpBoard::PicoW => "thumbv6m-none-eabi",
            RpBoard::Pico2 | RpBoard::Pico2W => "thumbv8m.main-none-eabihf",
        }
    }

    pub const fn evidence_backend(self) -> &'static str {
        match self.pio {
            PioInstance::Pio0 => "PIO0",
            PioInstance::Pio1 => "PIO1",
        }
    }

    pub const fn evidence_data_pin(self) -> Option<&'static str> {
        rp_data_pin_label(self.data_pin)
    }

    pub const fn evidence_capabilities(self) -> sdi12_bus::BusProvenance {
        let (break_detection, idle_detection) = match self.role {
            Role::Recorder => (
                sdi12_bus::DetectionProvenance::NotSupported,
                sdi12_bus::DetectionProvenance::NotSupported,
            ),
            Role::Sensor => (
                sdi12_bus::DetectionProvenance::HardwareThreshold,
                sdi12_bus::DetectionProvenance::HardwareThreshold,
            ),
        };
        sdi12_bus::BusProvenance::new(
            sdi12_bus::TxTimingProvenance::HardwareWaveform,
            sdi12_bus::RxTimingProvenance::PeripheralByte,
            break_detection,
            idle_detection,
            sdi12_bus::ReleaseProvenance::HighImpedance,
            sdi12_bus::EchoProvenance::Suppressed,
        )
    }

    pub const fn evidence_profile(
        self,
        label: &'static str,
        interface_circuit: &'static str,
        counterpart: sdi12_bringup::evidence::Counterpart<'static>,
    ) -> sdi12_bringup::evidence::HardwareProfile<'static> {
        let profile = sdi12_bringup::evidence::HardwareProfile::new(
            label,
            self.evidence_board(),
            self.evidence_role(),
            "sdi12-adapter-embassy-rp",
        )
        .with_backend(self.evidence_backend())
        .with_backend_detail(sdi12_bringup::evidence::BackendDetail::RpPio {
            pio: self.evidence_backend(),
        })
        .with_target_triple(self.evidence_target_triple())
        .with_interface_circuit(interface_circuit)
        .with_counterpart(counterpart)
        .with_capabilities(self.evidence_capabilities());

        match self.evidence_data_pin() {
            Some(data_pin) => profile.with_data_pin(data_pin),
            None => profile,
        }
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

#[cfg(feature = "evidence")]
impl RpGpioProfile {
    pub const fn evidence_board(self) -> sdi12_bringup::evidence::BoardFamily<'static> {
        match self.board {
            RpBoard::Pico => sdi12_bringup::evidence::BoardFamily::RpPico,
            RpBoard::PicoW => sdi12_bringup::evidence::BoardFamily::RpPicoW,
            RpBoard::Pico2 => sdi12_bringup::evidence::BoardFamily::RpPico2,
            RpBoard::Pico2W => sdi12_bringup::evidence::BoardFamily::RpPico2W,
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
            RpBoard::Pico | RpBoard::PicoW => "thumbv6m-none-eabi",
            RpBoard::Pico2 | RpBoard::Pico2W => "thumbv8m.main-none-eabihf",
        }
    }

    pub const fn evidence_backend(self) -> &'static str {
        "timer/GPIO bitbang"
    }

    pub const fn evidence_data_pin(self) -> Option<&'static str> {
        rp_data_pin_label(self.data_pin)
    }

    pub const fn evidence_capabilities(self) -> sdi12_bus::BusProvenance {
        sdi12_bitbang::GPIO_INPUT_RELEASE_PROVENANCE
    }

    pub const fn evidence_profile(
        self,
        label: &'static str,
        interface_circuit: &'static str,
        counterpart: sdi12_bringup::evidence::Counterpart<'static>,
    ) -> sdi12_bringup::evidence::HardwareProfile<'static> {
        let profile = sdi12_bringup::evidence::HardwareProfile::new(
            label,
            self.evidence_board(),
            self.evidence_role(),
            "sdi12-adapter-embassy-rp",
        )
        .with_backend(self.evidence_backend())
        .with_backend_detail(sdi12_bringup::evidence::BackendDetail::RpTimerGpioBitbang {
            timer: self.timer,
        })
        .with_target_triple(self.evidence_target_triple())
        .with_interface_circuit(interface_circuit)
        .with_counterpart(counterpart)
        .with_capabilities(self.evidence_capabilities());

        match self.evidence_data_pin() {
            Some(data_pin) => profile.with_data_pin(data_pin),
            None => profile,
        }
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

#[cfg(feature = "evidence")]
const fn rp_data_pin_label(data_pin: u8) -> Option<&'static str> {
    match data_pin {
        0 => Some("GP0"),
        1 => Some("GP1"),
        2 => Some("GP2"),
        3 => Some("GP3"),
        4 => Some("GP4"),
        5 => Some("GP5"),
        6 => Some("GP6"),
        7 => Some("GP7"),
        8 => Some("GP8"),
        9 => Some("GP9"),
        10 => Some("GP10"),
        11 => Some("GP11"),
        12 => Some("GP12"),
        13 => Some("GP13"),
        14 => Some("GP14"),
        15 => Some("GP15"),
        16 => Some("GP16"),
        17 => Some("GP17"),
        18 => Some("GP18"),
        19 => Some("GP19"),
        20 => Some("GP20"),
        21 => Some("GP21"),
        22 => Some("GP22"),
        23 => Some("GP23"),
        24 => Some("GP24"),
        25 => Some("GP25"),
        26 => Some("GP26"),
        27 => Some("GP27"),
        28 => Some("GP28"),
        29 => Some("GP29"),
        _ => None,
    }
}

pub const VALIDATION_STEPS: &[&str] = &[
    "capture recorder break duration and release timing",
    "capture 1200-baud ASCII 7E1 bit timing",
    "capture high-volume binary 8N1 frame timing",
    "verify break detection thresholds for responder mode",
    "verify idle detection and first response byte latency",
    "verify line release through the external SDI-12 interface circuit",
];

/// The compact RP PIO responder detectors report the configured recognition
/// threshold, not an independently measured elapsed break or idle duration.
///
/// Use these values to drive protocol state machines. For
/// `sdi12_bringup::evidence::TimingEvidence`, populate detected break/idle
/// fields from external captures or a backend that truly timestamps the run.
#[cfg(feature = "pio-programs")]
pub const RP_PIO_DETECTOR_REPORTS_RECOGNITION_THRESHOLD_ONLY: bool = true;

#[cfg(all(target_arch = "arm", feature = "embassy-rp-gpio"))]
pub mod embassy_gpio {
    use core::convert::Infallible;

    use embassy_rp::{
        Peri,
        gpio::{Flex, Level, Output, Pin, Pull},
    };
    use embassy_time::{Instant, block_for};
    use sdi12_bitbang::GpioBus;
    use sdi12_bus::{
        Duration, LineState, ReleaseProvenance,
        line::{
            DataDirError, DataDirLine, DirectionPin, GpioLevel, LevelMapping, SemanticLine, Timer,
        },
    };

    #[derive(Debug, Clone, Copy, Eq, PartialEq)]
    pub enum ReleaseMode {
        Input { pull: Pull },
        DriveMarking,
    }

    impl ReleaseMode {
        pub const fn input_floating() -> Self {
            Self::Input { pull: Pull::None }
        }
    }

    pub struct EmbassyRpLine<'d> {
        pin: Flex<'d>,
        mapping: LevelMapping,
        active_level: Level,
        release_mode: ReleaseMode,
    }

    impl<'d> EmbassyRpLine<'d> {
        pub fn new(
            pin: Peri<'d, impl Pin>,
            mapping: LevelMapping,
            active_level: Level,
            release_mode: ReleaseMode,
        ) -> Self {
            let mut line = Self {
                pin: Flex::new(pin),
                mapping,
                active_level,
                release_mode,
            };
            let _ = line.release();
            line
        }

        pub fn input_release_active_high(pin: Peri<'d, impl Pin>, mapping: LevelMapping) -> Self {
            Self::new(pin, mapping, Level::High, ReleaseMode::input_floating())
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

    impl SemanticLine for EmbassyRpLine<'_> {
        type Error = Infallible;

        fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
            let level = self.output_level(self.mapping.level_for_state(state));
            self.pin.set_level(level);
            self.pin.set_as_output();
            Ok(())
        }

        fn release(&mut self) -> Result<(), Self::Error> {
            match self.release_mode {
                ReleaseMode::Input { pull } => {
                    self.pin.set_pull(pull);
                    self.pin.set_as_input();
                }
                ReleaseMode::DriveMarking => {
                    let level = self.output_level(self.mapping.level_for_state(LineState::Marking));
                    self.pin.set_level(level);
                    self.pin.set_as_output();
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

    #[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
    pub struct EmbassyTimeTimer;

    impl Timer for EmbassyTimeTimer {
        fn delay(&mut self, duration: Duration) {
            block_for(embassy_duration(duration));
        }

        fn now(&mut self) -> Duration {
            Duration::from_micros(Instant::now().as_micros())
        }
    }

    pub type EmbassyRpGpioBus<'d> = GpioBus<EmbassyRpLine<'d>, EmbassyTimeTimer>;

    pub struct EmbassyRpActiveHighDir<'d> {
        pin: Output<'d>,
    }

    impl<'d> EmbassyRpActiveHighDir<'d> {
        pub fn new(pin: Peri<'d, impl Pin>) -> Self {
            Self {
                pin: Output::new(pin, Level::Low),
            }
        }

        pub fn into_inner(self) -> Output<'d> {
            self.pin
        }
    }

    impl DirectionPin for EmbassyRpActiveHighDir<'_> {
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

    pub type EmbassyRpDataDirLine<'d> = DataDirLine<EmbassyRpLine<'d>, EmbassyRpActiveHighDir<'d>>;
    pub type EmbassyRpPhyGpioBus<'d> = GpioBus<EmbassyRpDataDirLine<'d>, EmbassyTimeTimer>;

    pub fn gpio_bitbang_bus<'d>(
        pin: Peri<'d, impl Pin>,
        mapping: LevelMapping,
        active_level: Level,
        release_mode: ReleaseMode,
    ) -> EmbassyRpGpioBus<'d> {
        GpioBus::with_timer(
            EmbassyRpLine::new(pin, mapping, active_level, release_mode),
            EmbassyTimeTimer,
        )
    }

    pub fn phy_data_dir_bus<'d>(
        data_pin: Peri<'d, impl Pin>,
        dir_pin: Peri<'d, impl Pin>,
    ) -> Result<EmbassyRpPhyGpioBus<'d>, DataDirError<Infallible, Infallible>> {
        let data =
            EmbassyRpLine::input_release_active_high(data_pin, LevelMapping::ACTIVE_HIGH_SPACING);
        let dir = EmbassyRpActiveHighDir::new(dir_pin);
        let line = DataDirLine::new(data, dir)?;
        Ok(GpioBus::with_timer(line, EmbassyTimeTimer))
    }

    fn embassy_duration(duration: Duration) -> embassy_time::Duration {
        embassy_time::Duration::from_micros(duration.as_micros())
    }
}

#[cfg(feature = "pio-programs")]
pub mod pio_programs {
    //! Compile-time assembled RP PIO building blocks for SDI-12 bring-up.
    //!
    //! These programs assume the PIO pin observes physical SDI-12 polarity:
    //! marking is low (`0`) and spacing is high (`1`). The data helpers invert
    //! normal SDI-12 byte bits before they are pushed to or after they are read
    //! from PIO FIFOs.

    use sdi12_bus::{BAUD_RATE, Duration};
    use sdi12_core::{pack_7e1_as_8n1, unpack_7e1_from_8n1};

    pub const CYCLES_PER_BIT: u32 = 8;
    pub const MARK_PIN_LEVEL: u8 = 0;
    pub const SPACE_PIN_LEVEL: u8 = 1;
    pub const SERIAL_PROGRAM_HZ: u32 = BAUD_RATE * CYCLES_PER_BIT;
    pub const RUN_DETECTOR_CYCLES_PER_LOOP: u32 = 2;
    pub const TX_SERIAL_PROGRAM_WORDS: usize = 4;
    pub const RX_SERIAL_PROGRAM_WORDS: usize = 6;
    pub const RX_SERIAL_WITH_STOP_PROGRAM_WORDS: usize = 7;
    pub const LINE_CONTROL_PROGRAM_WORDS: usize = 6;
    pub const SPACING_RUN_DETECTOR_PROGRAM_WORDS: usize = 8;
    pub const MARKING_RUN_DETECTOR_PROGRAM_WORDS: usize = 8;
    pub const COMPACT_SPACING_RUN_DETECTOR_PROGRAM_WORDS: usize = 7;
    pub const COMPACT_MARKING_RUN_DETECTOR_PROGRAM_WORDS: usize = 6;
    /// PIO IRQ flag raised by [`line_control_program`] after the timed pulse.
    ///
    /// PIO IRQ flags are shared across a PIO block, so firmware that co-loads
    /// multiple programs must allocate state machines and IRQ handlers with
    /// these flag numbers in mind.
    pub const LINE_CONTROL_DONE_IRQ: u8 = 0;
    /// PIO IRQ flag raised by the run-detector programs when the threshold is reached.
    ///
    /// This intentionally matches [`LINE_CONTROL_DONE_IRQ`]; use separate
    /// PIO blocks or explicit IRQ demultiplexing if both events are active.
    pub const RUN_DETECTED_IRQ: u8 = 0;
    /// PIO IRQ flag raised by the run-detector programs when a run aborts early.
    ///
    /// This is mainly a diagnostic bring-up signal. Normal SDI-12 data traffic
    /// can produce many early-abort events, so production firmware should not
    /// route this flag to a CPU interrupt unless it also filters or masks it.
    pub const RUN_ABORTED_IRQ: u8 = 1;

    #[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
    pub struct PioProgramAllocation {
        pub tx_serial: bool,
        pub rx_serial: bool,
        pub rx_serial_with_stop: bool,
        pub line_control: bool,
        pub spacing_run_detector: bool,
        pub marking_run_detector: bool,
        pub compact_spacing_run_detector: bool,
        pub compact_marking_run_detector: bool,
    }

    impl PioProgramAllocation {
        pub const fn recorder_smoke() -> Self {
            Self {
                tx_serial: true,
                rx_serial: false,
                rx_serial_with_stop: true,
                line_control: true,
                spacing_run_detector: false,
                marking_run_detector: false,
                compact_spacing_run_detector: false,
                compact_marking_run_detector: false,
            }
        }

        pub const fn responder_detector() -> Self {
            Self {
                tx_serial: false,
                rx_serial: false,
                rx_serial_with_stop: true,
                line_control: false,
                spacing_run_detector: true,
                marking_run_detector: true,
                compact_spacing_run_detector: false,
                compact_marking_run_detector: false,
            }
        }

        pub const fn responder_full() -> Self {
            Self {
                tx_serial: true,
                rx_serial: false,
                rx_serial_with_stop: true,
                line_control: true,
                spacing_run_detector: true,
                marking_run_detector: true,
                compact_spacing_run_detector: false,
                compact_marking_run_detector: false,
            }
        }

        pub const fn responder_full_compact() -> Self {
            Self {
                tx_serial: true,
                rx_serial: false,
                rx_serial_with_stop: true,
                line_control: true,
                spacing_run_detector: false,
                marking_run_detector: false,
                compact_spacing_run_detector: true,
                compact_marking_run_detector: true,
            }
        }

        pub const fn instruction_words(self) -> usize {
            let mut words = 0;
            if self.tx_serial {
                words += TX_SERIAL_PROGRAM_WORDS;
            }
            if self.rx_serial {
                words += RX_SERIAL_PROGRAM_WORDS;
            }
            if self.rx_serial_with_stop {
                words += RX_SERIAL_WITH_STOP_PROGRAM_WORDS;
            }
            if self.line_control {
                words += LINE_CONTROL_PROGRAM_WORDS;
            }
            if self.spacing_run_detector {
                words += SPACING_RUN_DETECTOR_PROGRAM_WORDS;
            }
            if self.marking_run_detector {
                words += MARKING_RUN_DETECTOR_PROGRAM_WORDS;
            }
            if self.compact_spacing_run_detector {
                words += COMPACT_SPACING_RUN_DETECTOR_PROGRAM_WORDS;
            }
            if self.compact_marking_run_detector {
                words += COMPACT_MARKING_RUN_DETECTOR_PROGRAM_WORDS;
            }
            words
        }

        pub const fn fits_in_one_pio_block(self) -> bool {
            self.instruction_words() <= pio::RP2040_MAX_PROGRAM_SIZE
        }
    }

    #[derive(Debug, Clone, Copy, Eq, PartialEq)]
    pub struct PioTimingPlan {
        pub system_clock_hz: u32,
        pub clock_divider_integer: u16,
        pub clock_divider_fractional: u8,
        pub recorder_break_loop_count: u32,
        pub break_detector_loop_count: u32,
        pub mark_detector_loop_count: u32,
    }

    impl PioTimingPlan {
        pub const fn new(system_clock_hz: u32) -> Self {
            let (clock_divider_integer, clock_divider_fractional) =
                clock_divider_16_8(system_clock_hz);
            Self {
                system_clock_hz,
                clock_divider_integer,
                clock_divider_fractional,
                recorder_break_loop_count: line_control_loop_count(
                    sdi12_bus::RECORDER_FLOWCHART_BREAK,
                ),
                break_detector_loop_count: line_run_detector_loop_count(
                    sdi12_bus::BREAK_RECOGNIZE_MIN,
                ),
                mark_detector_loop_count: line_run_detector_loop_count(
                    sdi12_bus::MARK_RECOGNIZE_MIN,
                ),
            }
        }

        pub const fn clock_divider_16_8(self) -> (u16, u8) {
            (self.clock_divider_integer, self.clock_divider_fractional)
        }
    }

    #[cfg(all(
        target_arch = "arm",
        any(feature = "embassy-rp2040", feature = "embassy-rp235x")
    ))]
    pub mod embassy {
        //! Embassy-RP PIO configuration helpers.
        //!
        //! These helpers intentionally stop at `embassy_rp::pio::Config`.
        //! Board firmware still owns HAL initialization, PIO program loading,
        //! state-machine selection, pin ownership, interrupts, logging, and the
        //! measured timing/electrical validation record.

        use embassy_rp::gpio::Level;
        use embassy_rp::pio::{
            Common, Config, Direction as PioDirection, FifoJoin, Instance, Irq, IrqFlags,
            LoadedProgram, Pin, ShiftDirection, StateMachine,
        };
        use fixed::{FixedU32, types::extra::U8};

        use super::{
            LINE_CONTROL_DONE_IRQ, PioTimingPlan, RUN_DETECTED_IRQ, SERIAL_PROGRAM_HZ,
            compact_marking_run_detector_program, compact_spacing_run_detector_program,
            complete_frame_timeout, decode_ascii_frame_bits, decode_binary_frame_bits,
            encode_ascii_data_bits, encode_binary_data_bits, line_control_loop_count,
            line_control_program, line_run_detector_loop_count, rx_serial_with_stop_program,
            tx_serial_program,
        };

        pub type EmbassyClockDivider = FixedU32<U8>;

        #[derive(Debug, Clone, Copy, Eq, PartialEq)]
        pub enum Error {
            Protocol(sdi12_core::Error),
        }

        impl From<sdi12_core::Error> for Error {
            fn from(value: sdi12_core::Error) -> Self {
                Self::Protocol(value)
            }
        }

        pub struct RpPioRecorderPrograms<'d, PIO: Instance> {
            pub tx_serial: LoadedProgram<'d, PIO>,
            pub rx_serial_with_stop: LoadedProgram<'d, PIO>,
            pub line_control: LoadedProgram<'d, PIO>,
        }

        pub struct RpPioResponderPrograms<'d, PIO: Instance> {
            pub tx_serial: LoadedProgram<'d, PIO>,
            pub rx_serial_with_stop: LoadedProgram<'d, PIO>,
            pub line_control: LoadedProgram<'d, PIO>,
            pub compact_spacing_run_detector: LoadedProgram<'d, PIO>,
            pub compact_marking_run_detector: LoadedProgram<'d, PIO>,
        }

        pub fn load_recorder_programs<'d, PIO: Instance>(
            common: &mut Common<'d, PIO>,
        ) -> RpPioRecorderPrograms<'d, PIO> {
            RpPioRecorderPrograms {
                tx_serial: common.load_program(&tx_serial_program()),
                rx_serial_with_stop: common.load_program(&rx_serial_with_stop_program()),
                line_control: common.load_program(&line_control_program()),
            }
        }

        pub fn load_compact_responder_programs<'d, PIO: Instance>(
            common: &mut Common<'d, PIO>,
        ) -> RpPioResponderPrograms<'d, PIO> {
            RpPioResponderPrograms {
                tx_serial: common.load_program(&tx_serial_program()),
                rx_serial_with_stop: common.load_program(&rx_serial_with_stop_program()),
                line_control: common.load_program(&line_control_program()),
                compact_spacing_run_detector: common
                    .load_program(&compact_spacing_run_detector_program()),
                compact_marking_run_detector: common
                    .load_program(&compact_marking_run_detector_program()),
            }
        }

        fn decode_word_for_mode(
            mode: sdi12_bus::FrameMode,
            word: u16,
        ) -> Result<u8, sdi12_core::Error> {
            match mode {
                sdi12_bus::FrameMode::Ascii7E1 | sdi12_bus::FrameMode::PackedAscii7E1Over8N1 => {
                    decode_ascii_frame_bits(word).map_err(|error| match error {
                        sdi12_core::Error::InvalidValue => sdi12_core::Error::ParityError,
                        error => error,
                    })
                }
                sdi12_bus::FrameMode::Binary8N1 => decode_binary_frame_bits(word),
            }
        }

        fn encode_byte_for_mode(
            mode: sdi12_bus::FrameMode,
            byte: u8,
        ) -> Result<u8, sdi12_core::Error> {
            match mode {
                sdi12_bus::FrameMode::Ascii7E1 | sdi12_bus::FrameMode::PackedAscii7E1Over8N1 => {
                    encode_ascii_data_bits(byte)
                }
                sdi12_bus::FrameMode::Binary8N1 => Ok(encode_binary_data_bits(byte)),
            }
        }

        pub struct AsyncRpPioRecorderBus<
            'd,
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
        > {
            tx: StateMachine<'d, PIO, TX_SM>,
            rx: StateMachine<'d, PIO, RX_SM>,
            line: StateMachine<'d, PIO, LINE_SM>,
            data_pin: Pin<'d, PIO>,
            tx_config: Config<'d, PIO>,
            rx_config: Config<'d, PIO>,
            line_config: Config<'d, PIO>,
            irq_flags: IrqFlags<'d, PIO>,
            line_control_done_irq: Irq<'d, PIO, { LINE_CONTROL_DONE_IRQ as usize }>,
            mode: sdi12_bus::FrameMode,
            driven_state: Option<sdi12_bus::LineState>,
            serial_tx_enabled: bool,
        }

        impl<'d, PIO: Instance, const TX_SM: usize, const RX_SM: usize, const LINE_SM: usize>
            AsyncRpPioRecorderBus<'d, PIO, TX_SM, RX_SM, LINE_SM>
        {
            pub fn new(
                mut tx: StateMachine<'d, PIO, TX_SM>,
                mut rx: StateMachine<'d, PIO, RX_SM>,
                mut line: StateMachine<'d, PIO, LINE_SM>,
                data_pin: Pin<'d, PIO>,
                irq_flags: IrqFlags<'d, PIO>,
                line_control_done_irq: Irq<'d, PIO, { LINE_CONTROL_DONE_IRQ as usize }>,
                programs: &RpPioRecorderPrograms<'d, PIO>,
                timing: PioTimingPlan,
            ) -> Self {
                let tx_config = tx_serial_config(&programs.tx_serial, &data_pin, timing);
                let rx_config =
                    rx_serial_with_stop_config(&programs.rx_serial_with_stop, &data_pin, timing);
                let line_config = line_control_config(&programs.line_control, &data_pin, timing);

                tx.set_config(&tx_config);
                rx.set_config(&rx_config);
                line.set_config(&line_config);

                tx.clear_fifos();
                rx.clear_fifos();
                line.clear_fifos();
                tx.set_pins(Level::Low, &[&data_pin]);
                tx.set_pin_dirs(PioDirection::In, &[&data_pin]);
                rx.set_pin_dirs(PioDirection::In, &[&data_pin]);
                line.set_pins(Level::Low, &[&data_pin]);
                line.set_pin_dirs(PioDirection::In, &[&data_pin]);

                tx.set_enable(false);
                rx.set_enable(true);
                line.set_enable(false);

                Self {
                    tx,
                    rx,
                    line,
                    data_pin,
                    tx_config,
                    rx_config,
                    line_config,
                    irq_flags,
                    line_control_done_irq,
                    mode: sdi12_bus::FrameMode::Ascii7E1,
                    driven_state: None,
                    serial_tx_enabled: false,
                }
            }

            pub fn into_parts(
                self,
            ) -> (
                StateMachine<'d, PIO, TX_SM>,
                StateMachine<'d, PIO, RX_SM>,
                StateMachine<'d, PIO, LINE_SM>,
                Pin<'d, PIO>,
                IrqFlags<'d, PIO>,
                Irq<'d, PIO, { LINE_CONTROL_DONE_IRQ as usize }>,
            ) {
                (
                    self.tx,
                    self.rx,
                    self.line,
                    self.data_pin,
                    self.irq_flags,
                    self.line_control_done_irq,
                )
            }

            pub const fn frame_mode(&self) -> sdi12_bus::FrameMode {
                self.mode
            }

            fn decode_word_for_mode(
                mode: sdi12_bus::FrameMode,
                word: u16,
            ) -> Result<u8, sdi12_core::Error> {
                decode_word_for_mode(mode, word)
            }

            fn encode_byte_for_mode(
                mode: sdi12_bus::FrameMode,
                byte: u8,
            ) -> Result<u8, sdi12_core::Error> {
                encode_byte_for_mode(mode, byte)
            }

            async fn read_frame_word(&mut self, timeout: sdi12_bus::Duration) -> Option<u16> {
                let timeout = to_embassy_duration(complete_frame_timeout(timeout));
                let raw_word = embassy_time::with_timeout(timeout, self.rx.rx().wait_pull())
                    .await
                    .ok();
                raw_word.map(|word| word as u16)
            }

            fn reset_rx_capture(&mut self) {
                self.rx.set_enable(false);
                self.rx.set_config(&self.rx_config);
                self.rx.clear_fifos();
                self.rx.restart();
                self.rx.clkdiv_restart();
                self.rx.set_pin_dirs(PioDirection::In, &[&self.data_pin]);
                self.rx.set_enable(true);
            }

            fn enable_serial_tx(&mut self) {
                if self.serial_tx_enabled {
                    return;
                }
                self.rx.set_enable(false);
                self.rx.clear_fifos();
                self.rx.restart();
                self.tx.set_config(&self.tx_config);
                self.line.set_enable(false);
                self.line.set_pin_dirs(PioDirection::In, &[&self.data_pin]);
                self.tx.set_enable(false);
                self.tx.clear_fifos();
                self.tx.restart();
                self.tx.clkdiv_restart();
                self.tx.set_pins(Level::Low, &[&self.data_pin]);
                self.tx.set_pin_dirs(PioDirection::Out, &[&self.data_pin]);
                self.tx.set_enable(true);
                self.driven_state = None;
                self.serial_tx_enabled = true;
            }

            fn disable_serial_tx(&mut self) {
                self.tx.set_enable(false);
                self.tx.set_pin_dirs(PioDirection::In, &[&self.data_pin]);
                self.serial_tx_enabled = false;
            }

            async fn pio_spacing_delay(&mut self, duration: sdi12_bus::Duration) {
                self.irq_flags.clear(LINE_CONTROL_DONE_IRQ as usize);
                self.line.set_enable(false);
                self.line.set_config(&self.line_config);
                self.line.clear_fifos();
                self.line.restart();
                self.line.clkdiv_restart();
                self.line
                    .tx()
                    .wait_push(line_control_loop_count(duration))
                    .await;
                self.line.set_enable(true);
                self.line_control_done_irq.wait().await;
                self.driven_state = Some(sdi12_bus::LineState::Marking);
            }

            async fn byte_time_delay(&mut self) {
                embassy_time::Timer::after_micros(sdi12_bus::BYTE_TIME_7E1_US).await;
            }
        }

        pub struct AsyncRpPioResponderBus<
            'd,
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > {
            tx: StateMachine<'d, PIO, TX_SM>,
            rx: StateMachine<'d, PIO, RX_SM>,
            line: StateMachine<'d, PIO, LINE_SM>,
            detector: StateMachine<'d, PIO, DETECT_SM>,
            data_pin: Pin<'d, PIO>,
            tx_config: Config<'d, PIO>,
            rx_config: Config<'d, PIO>,
            line_config: Config<'d, PIO>,
            irq_flags: IrqFlags<'d, PIO>,
            event_irq: Irq<'d, PIO, { LINE_CONTROL_DONE_IRQ as usize }>,
            programs: RpPioResponderPrograms<'d, PIO>,
            timing: PioTimingPlan,
            mode: sdi12_bus::FrameMode,
            driven_state: Option<sdi12_bus::LineState>,
            serial_tx_enabled: bool,
        }

        impl<
            'd,
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > AsyncRpPioResponderBus<'d, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            pub fn new(
                mut tx: StateMachine<'d, PIO, TX_SM>,
                mut rx: StateMachine<'d, PIO, RX_SM>,
                mut line: StateMachine<'d, PIO, LINE_SM>,
                mut detector: StateMachine<'d, PIO, DETECT_SM>,
                data_pin: Pin<'d, PIO>,
                irq_flags: IrqFlags<'d, PIO>,
                event_irq: Irq<'d, PIO, { LINE_CONTROL_DONE_IRQ as usize }>,
                programs: RpPioResponderPrograms<'d, PIO>,
                timing: PioTimingPlan,
            ) -> Self {
                let tx_config = tx_serial_config(&programs.tx_serial, &data_pin, timing);
                let rx_config =
                    rx_serial_with_stop_config(&programs.rx_serial_with_stop, &data_pin, timing);
                let line_config = line_control_config(&programs.line_control, &data_pin, timing);
                let detector_config =
                    run_detector_config(&programs.compact_spacing_run_detector, &data_pin, timing);

                tx.set_config(&tx_config);
                rx.set_config(&rx_config);
                line.set_config(&line_config);
                detector.set_config(&detector_config);

                tx.clear_fifos();
                rx.clear_fifos();
                line.clear_fifos();
                detector.clear_fifos();
                tx.set_pins(Level::Low, &[&data_pin]);
                tx.set_pin_dirs(PioDirection::In, &[&data_pin]);
                rx.set_pin_dirs(PioDirection::In, &[&data_pin]);
                line.set_pins(Level::Low, &[&data_pin]);
                line.set_pin_dirs(PioDirection::In, &[&data_pin]);
                detector.set_pin_dirs(PioDirection::In, &[&data_pin]);

                tx.set_enable(false);
                rx.set_enable(true);
                line.set_enable(false);
                detector.set_enable(false);

                Self {
                    tx,
                    rx,
                    line,
                    detector,
                    data_pin,
                    tx_config,
                    rx_config,
                    line_config,
                    irq_flags,
                    event_irq,
                    programs,
                    timing,
                    mode: sdi12_bus::FrameMode::Ascii7E1,
                    driven_state: None,
                    serial_tx_enabled: false,
                }
            }

            pub fn into_parts(
                self,
            ) -> (
                StateMachine<'d, PIO, TX_SM>,
                StateMachine<'d, PIO, RX_SM>,
                StateMachine<'d, PIO, LINE_SM>,
                StateMachine<'d, PIO, DETECT_SM>,
                Pin<'d, PIO>,
                IrqFlags<'d, PIO>,
                Irq<'d, PIO, { LINE_CONTROL_DONE_IRQ as usize }>,
                RpPioResponderPrograms<'d, PIO>,
            ) {
                (
                    self.tx,
                    self.rx,
                    self.line,
                    self.detector,
                    self.data_pin,
                    self.irq_flags,
                    self.event_irq,
                    self.programs,
                )
            }

            pub const fn frame_mode(&self) -> sdi12_bus::FrameMode {
                self.mode
            }

            async fn read_frame_word(&mut self, timeout: sdi12_bus::Duration) -> Option<u16> {
                let timeout = to_embassy_duration(complete_frame_timeout(timeout));
                let raw_word = embassy_time::with_timeout(timeout, self.rx.rx().wait_pull())
                    .await
                    .ok();
                raw_word.map(|word| word as u16)
            }

            fn reset_rx_capture(&mut self) {
                self.rx.set_enable(false);
                self.rx.set_config(&self.rx_config);
                self.rx.clear_fifos();
                self.rx.restart();
                self.rx.clkdiv_restart();
                self.rx.set_pin_dirs(PioDirection::In, &[&self.data_pin]);
                self.rx.set_enable(true);
            }

            fn enable_serial_tx(&mut self) {
                if self.serial_tx_enabled {
                    return;
                }
                self.rx.set_enable(false);
                self.rx.clear_fifos();
                self.rx.restart();
                self.tx.set_config(&self.tx_config);
                self.line.set_enable(false);
                self.line.set_pin_dirs(PioDirection::In, &[&self.data_pin]);
                self.tx.set_enable(false);
                self.tx.clear_fifos();
                self.tx.restart();
                self.tx.clkdiv_restart();
                self.tx.set_pins(Level::Low, &[&self.data_pin]);
                self.tx.set_pin_dirs(PioDirection::Out, &[&self.data_pin]);
                self.tx.set_enable(true);
                self.driven_state = None;
                self.serial_tx_enabled = true;
            }

            fn disable_serial_tx(&mut self) {
                self.tx.set_enable(false);
                self.tx.set_pin_dirs(PioDirection::In, &[&self.data_pin]);
                self.serial_tx_enabled = false;
            }

            async fn pio_spacing_delay(&mut self, duration: sdi12_bus::Duration) {
                self.irq_flags.clear(LINE_CONTROL_DONE_IRQ as usize);
                self.line.set_enable(false);
                self.line.set_config(&self.line_config);
                self.line.clear_fifos();
                self.line.restart();
                self.line.clkdiv_restart();
                self.line
                    .tx()
                    .wait_push(line_control_loop_count(duration))
                    .await;
                self.line.set_enable(true);
                self.event_irq.wait().await;
                self.driven_state = Some(sdi12_bus::LineState::Marking);
            }

            async fn byte_time_delay(&mut self) {
                embassy_time::Timer::after_micros(sdi12_bus::BYTE_TIME_7E1_US).await;
            }

            fn configure_spacing_detector(&mut self) {
                let config = run_detector_config(
                    &self.programs.compact_spacing_run_detector,
                    &self.data_pin,
                    self.timing,
                );
                self.detector.set_enable(false);
                self.detector.set_config(&config);
            }

            fn configure_marking_detector(&mut self) {
                let config = run_detector_config(
                    &self.programs.compact_marking_run_detector,
                    &self.data_pin,
                    self.timing,
                );
                self.detector.set_enable(false);
                self.detector.set_config(&config);
            }

            async fn wait_for_spacing_run(
                &mut self,
                timeout: sdi12_bus::Duration,
            ) -> Option<sdi12_bus::Duration> {
                self.configure_spacing_detector();
                let threshold = sdi12_bus::BREAK_RECOGNIZE_MIN;
                self.wait_for_configured_run(
                    self.timing.break_detector_loop_count,
                    threshold,
                    timeout.saturating_add(threshold),
                )
                .await
            }

            async fn wait_for_marking_run(
                &mut self,
                threshold: sdi12_bus::Duration,
            ) -> Option<sdi12_bus::Duration> {
                self.configure_marking_detector();
                let recognition_threshold = threshold.saturating_sub(
                    sdi12_bus::Duration::from_micros(sdi12_bus::TIMING_TOLERANCE_US),
                );
                let rx_arm_threshold = core::cmp::min(
                    recognition_threshold,
                    sdi12_bus::Duration::from_micros(sdi12_bus::BIT_TIME_US),
                );
                self.wait_for_configured_run(
                    line_run_detector_loop_count(rx_arm_threshold),
                    rx_arm_threshold,
                    // Break recognition is intentionally biased early so a
                    // spec-minimum break is not missed by detector
                    // quantization. After recognizing that break, the line may
                    // still legally remain spacing before the post-break mark
                    // begins, so the RX-arm stage must allow the full mark
                    // threshold window rather than only one bit time.
                    threshold
                        .saturating_add(sdi12_bus::Duration::from_micros(sdi12_bus::BIT_TIME_US)),
                )
                .await?;

                self.reset_rx_capture();

                let remaining = recognition_threshold.saturating_sub(rx_arm_threshold);
                if remaining == sdi12_bus::Duration::zero() {
                    return Some(threshold);
                }

                self.configure_marking_detector();
                self.wait_for_configured_run(
                    line_run_detector_loop_count(remaining),
                    threshold,
                    remaining
                        .saturating_add(sdi12_bus::Duration::from_micros(sdi12_bus::BIT_TIME_US)),
                )
                .await
            }

            async fn wait_for_configured_run(
                &mut self,
                loop_count: u32,
                reported_threshold_duration: sdi12_bus::Duration,
                timeout: sdi12_bus::Duration,
            ) -> Option<sdi12_bus::Duration> {
                self.irq_flags.clear(RUN_DETECTED_IRQ as usize);
                self.detector.clear_fifos();
                self.detector.restart();
                self.detector.clkdiv_restart();
                self.detector
                    .set_pin_dirs(PioDirection::In, &[&self.data_pin]);
                self.detector.tx().wait_push(loop_count).await;
                self.detector.set_enable(true);

                let detected =
                    embassy_time::with_timeout(to_embassy_duration(timeout), self.event_irq.wait())
                        .await
                        .is_ok();

                self.detector.set_enable(false);
                self.irq_flags.clear(RUN_DETECTED_IRQ as usize);
                detected.then_some(reported_threshold_duration)
            }
        }

        impl<PIO: Instance, const TX_SM: usize, const RX_SM: usize, const LINE_SM: usize>
            sdi12_bus::ErrorType for AsyncRpPioRecorderBus<'_, PIO, TX_SM, RX_SM, LINE_SM>
        {
            type Error = Error;
        }

        impl<PIO: Instance, const TX_SM: usize, const RX_SM: usize, const LINE_SM: usize>
            sdi12_bus::AsyncSetFrameMode for AsyncRpPioRecorderBus<'_, PIO, TX_SM, RX_SM, LINE_SM>
        {
            async fn set_frame_mode(
                &mut self,
                mode: sdi12_bus::FrameMode,
            ) -> Result<(), Self::Error> {
                self.mode = mode;
                Ok(())
            }
        }

        impl<PIO: Instance, const TX_SM: usize, const RX_SM: usize, const LINE_SM: usize>
            sdi12_bus::AsyncDriveLine for AsyncRpPioRecorderBus<'_, PIO, TX_SM, RX_SM, LINE_SM>
        {
            async fn drive_line(&mut self, state: sdi12_bus::LineState) -> Result<(), Self::Error> {
                let level = match state {
                    sdi12_bus::LineState::Marking => Level::Low,
                    sdi12_bus::LineState::Spacing => Level::High,
                };
                self.disable_serial_tx();
                self.line.set_pins(level, &[&self.data_pin]);
                self.line.set_pin_dirs(PioDirection::Out, &[&self.data_pin]);
                self.driven_state = Some(state);
                Ok(())
            }
        }

        impl<PIO: Instance, const TX_SM: usize, const RX_SM: usize, const LINE_SM: usize>
            sdi12_bus::AsyncReleaseLine for AsyncRpPioRecorderBus<'_, PIO, TX_SM, RX_SM, LINE_SM>
        {
            async fn release_line(&mut self) -> Result<(), Self::Error> {
                self.line.set_pin_dirs(PioDirection::In, &[&self.data_pin]);
                self.disable_serial_tx();
                self.reset_rx_capture();
                self.driven_state = None;
                Ok(())
            }
        }

        impl<PIO: Instance, const TX_SM: usize, const RX_SM: usize, const LINE_SM: usize>
            sdi12_bus::AsyncDelay for AsyncRpPioRecorderBus<'_, PIO, TX_SM, RX_SM, LINE_SM>
        {
            async fn delay(&mut self, duration: sdi12_bus::Duration) -> Result<(), Self::Error> {
                if matches!(self.driven_state, Some(sdi12_bus::LineState::Spacing)) {
                    self.pio_spacing_delay(duration).await;
                } else {
                    embassy_time::Timer::after(to_embassy_duration(duration)).await;
                }
                Ok(())
            }
        }

        impl<PIO: Instance, const TX_SM: usize, const RX_SM: usize, const LINE_SM: usize>
            sdi12_bus::AsyncWriteByte for AsyncRpPioRecorderBus<'_, PIO, TX_SM, RX_SM, LINE_SM>
        {
            async fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
                let encoded = Self::encode_byte_for_mode(self.mode, byte)?;
                self.enable_serial_tx();
                self.tx.tx().wait_push(u32::from(encoded)).await;
                Ok(())
            }
        }

        impl<PIO: Instance, const TX_SM: usize, const RX_SM: usize, const LINE_SM: usize>
            sdi12_bus::AsyncFlush for AsyncRpPioRecorderBus<'_, PIO, TX_SM, RX_SM, LINE_SM>
        {
            async fn flush(&mut self) -> Result<(), Self::Error> {
                while !self.tx.tx().empty() {
                    embassy_time::Timer::after_micros(sdi12_bus::BIT_TIME_US).await;
                }
                // FIFO-empty does not prove the last stop bit has fully left
                // the shifter. Hold active TX through a byte plus one bit; then
                // release to the external marking bias expected by SDI-12.
                self.byte_time_delay().await;
                embassy_time::Timer::after_micros(sdi12_bus::BIT_TIME_US).await;
                self.disable_serial_tx();
                Ok(())
            }
        }

        impl<PIO: Instance, const TX_SM: usize, const RX_SM: usize, const LINE_SM: usize>
            sdi12_bus::AsyncReadByte for AsyncRpPioRecorderBus<'_, PIO, TX_SM, RX_SM, LINE_SM>
        {
            async fn read_byte(
                &mut self,
                timeout: sdi12_bus::Duration,
            ) -> Result<Option<u8>, Self::Error> {
                let Some(word) = self.read_frame_word(timeout).await else {
                    return Ok(None);
                };
                Ok(Some(Self::decode_word_for_mode(self.mode, word)?))
            }

            async fn read_event(
                &mut self,
                timeout: sdi12_bus::Duration,
            ) -> Result<sdi12_bus::BusEvent, Self::Error> {
                let Some(word) = self.read_frame_word(timeout).await else {
                    return Ok(sdi12_bus::BusEvent::Timeout);
                };
                Ok(match Self::decode_word_for_mode(self.mode, word) {
                    Ok(byte) => sdi12_bus::BusEvent::Byte(byte),
                    Err(sdi12_core::Error::ParityError) => sdi12_bus::BusEvent::ParityError,
                    Err(sdi12_core::Error::FramingError) => sdi12_bus::BusEvent::FramingError,
                    Err(sdi12_core::Error::BusContention) => sdi12_bus::BusEvent::BusContention,
                    Err(error) => return Err(Error::Protocol(error)),
                })
            }
        }

        impl<PIO: Instance, const TX_SM: usize, const RX_SM: usize, const LINE_SM: usize>
            sdi12_bus::AsyncMonotonicClock
            for AsyncRpPioRecorderBus<'_, PIO, TX_SM, RX_SM, LINE_SM>
        {
            async fn now(&mut self) -> Result<sdi12_bus::Duration, Self::Error> {
                Ok(sdi12_bus::Duration::from_micros(
                    embassy_time::Instant::now().as_micros(),
                ))
            }
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::ErrorType
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            type Error = Error;
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::AsyncSetFrameMode
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            async fn set_frame_mode(
                &mut self,
                mode: sdi12_bus::FrameMode,
            ) -> Result<(), Self::Error> {
                self.mode = mode;
                Ok(())
            }
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::AsyncDriveLine
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            async fn drive_line(&mut self, state: sdi12_bus::LineState) -> Result<(), Self::Error> {
                let level = match state {
                    sdi12_bus::LineState::Marking => Level::Low,
                    sdi12_bus::LineState::Spacing => Level::High,
                };
                self.disable_serial_tx();
                self.line.set_pins(level, &[&self.data_pin]);
                self.line.set_pin_dirs(PioDirection::Out, &[&self.data_pin]);
                self.driven_state = Some(state);
                Ok(())
            }
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::AsyncReleaseLine
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            async fn release_line(&mut self) -> Result<(), Self::Error> {
                self.line.set_pin_dirs(PioDirection::In, &[&self.data_pin]);
                self.disable_serial_tx();
                self.reset_rx_capture();
                self.driven_state = None;
                Ok(())
            }
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::AsyncDelay
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            async fn delay(&mut self, duration: sdi12_bus::Duration) -> Result<(), Self::Error> {
                if matches!(self.driven_state, Some(sdi12_bus::LineState::Spacing)) {
                    self.pio_spacing_delay(duration).await;
                } else {
                    embassy_time::Timer::after(to_embassy_duration(duration)).await;
                }
                Ok(())
            }
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::AsyncWriteByte
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            async fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
                let encoded = encode_byte_for_mode(self.mode, byte)?;
                self.enable_serial_tx();
                self.tx.tx().wait_push(u32::from(encoded)).await;
                Ok(())
            }
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::AsyncFlush
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            async fn flush(&mut self) -> Result<(), Self::Error> {
                while !self.tx.tx().empty() {
                    embassy_time::Timer::after_micros(sdi12_bus::BIT_TIME_US).await;
                }
                // FIFO-empty does not prove the last stop bit has fully left
                // the shifter. Hold active TX through a byte plus one bit; then
                // release to the external marking bias expected by SDI-12.
                self.byte_time_delay().await;
                embassy_time::Timer::after_micros(sdi12_bus::BIT_TIME_US).await;
                self.disable_serial_tx();
                Ok(())
            }
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::AsyncReadByte
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            async fn read_byte(
                &mut self,
                timeout: sdi12_bus::Duration,
            ) -> Result<Option<u8>, Self::Error> {
                let Some(word) = self.read_frame_word(timeout).await else {
                    return Ok(None);
                };
                Ok(Some(decode_word_for_mode(self.mode, word)?))
            }

            async fn read_event(
                &mut self,
                timeout: sdi12_bus::Duration,
            ) -> Result<sdi12_bus::BusEvent, Self::Error> {
                let Some(word) = self.read_frame_word(timeout).await else {
                    return Ok(sdi12_bus::BusEvent::Timeout);
                };
                Ok(match decode_word_for_mode(self.mode, word) {
                    Ok(byte) => sdi12_bus::BusEvent::Byte(byte),
                    Err(sdi12_core::Error::ParityError) => sdi12_bus::BusEvent::ParityError,
                    Err(sdi12_core::Error::FramingError) => sdi12_bus::BusEvent::FramingError,
                    Err(sdi12_core::Error::BusContention) => sdi12_bus::BusEvent::BusContention,
                    Err(error) => return Err(Error::Protocol(error)),
                })
            }
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::AsyncWaitForEvent
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            async fn wait_for_event(
                &mut self,
                timeout: sdi12_bus::Duration,
            ) -> Result<sdi12_bus::BusEvent, Self::Error> {
                sdi12_bus::AsyncReadByte::read_event(self, timeout).await
            }
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::AsyncDetectBreak
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            async fn wait_for_break(
                &mut self,
                timeout: sdi12_bus::Duration,
            ) -> Result<Option<sdi12_bus::Duration>, Self::Error> {
                Ok(self.wait_for_spacing_run(timeout).await)
            }
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::AsyncDetectIdle
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            async fn wait_for_idle(
                &mut self,
                timeout: sdi12_bus::Duration,
            ) -> Result<Option<sdi12_bus::Duration>, Self::Error> {
                Ok(self.wait_for_marking_run(timeout).await)
            }
        }

        impl<
            PIO: Instance,
            const TX_SM: usize,
            const RX_SM: usize,
            const LINE_SM: usize,
            const DETECT_SM: usize,
        > sdi12_bus::AsyncMonotonicClock
            for AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>
        {
            async fn now(&mut self) -> Result<sdi12_bus::Duration, Self::Error> {
                Ok(sdi12_bus::Duration::from_micros(
                    embassy_time::Instant::now().as_micros(),
                ))
            }
        }

        const fn to_embassy_duration(duration: sdi12_bus::Duration) -> embassy_time::Duration {
            embassy_time::Duration::from_micros(duration.as_micros())
        }

        pub const fn clock_divider(plan: PioTimingPlan) -> EmbassyClockDivider {
            FixedU32::from_bits(
                ((plan.clock_divider_integer as u32) << 8) | plan.clock_divider_fractional as u32,
            )
        }

        pub const fn serial_program_hz() -> u32 {
            SERIAL_PROGRAM_HZ
        }

        pub fn tx_serial_config<'d, PIO: Instance>(
            program: &LoadedProgram<'d, PIO>,
            data_pin: &Pin<'d, PIO>,
            timing: PioTimingPlan,
        ) -> Config<'d, PIO> {
            let mut config = Config::default();
            config.use_program(program, &[data_pin]);
            config.clock_divider = clock_divider(timing);
            config.set_set_pins(&[data_pin]);
            config.set_out_pins(&[data_pin]);
            config.shift_out.direction = ShiftDirection::Right;
            config.shift_out.auto_fill = false;
            config.fifo_join = FifoJoin::TxOnly;
            config
        }

        pub fn rx_serial_with_stop_config<'d, PIO: Instance>(
            program: &LoadedProgram<'d, PIO>,
            data_pin: &Pin<'d, PIO>,
            timing: PioTimingPlan,
        ) -> Config<'d, PIO> {
            let mut config = base_config(program, timing);
            config.set_in_pins(&[data_pin]);
            config.set_jmp_pin(data_pin);
            config.shift_in.direction = ShiftDirection::Right;
            config.shift_in.auto_fill = false;
            config.fifo_join = FifoJoin::RxOnly;
            config
        }

        pub fn line_control_config<'d, PIO: Instance>(
            program: &LoadedProgram<'d, PIO>,
            data_pin: &Pin<'d, PIO>,
            timing: PioTimingPlan,
        ) -> Config<'d, PIO> {
            let mut config = base_config(program, timing);
            config.set_set_pins(&[data_pin]);
            config.fifo_join = FifoJoin::TxOnly;
            config
        }

        pub fn run_detector_config<'d, PIO: Instance>(
            program: &LoadedProgram<'d, PIO>,
            data_pin: &Pin<'d, PIO>,
            timing: PioTimingPlan,
        ) -> Config<'d, PIO> {
            let mut config = base_config(program, timing);
            config.set_in_pins(&[data_pin]);
            config.set_jmp_pin(data_pin);
            config.fifo_join = FifoJoin::TxOnly;
            config
        }

        fn base_config<'d, PIO: Instance>(
            program: &LoadedProgram<'d, PIO>,
            timing: PioTimingPlan,
        ) -> Config<'d, PIO> {
            let mut config = Config::default();
            config.use_program(program, &[]);
            config.clock_divider = clock_divider(timing);
            config
        }
    }

    /// Returns the RP PIO 16.8 fixed-point clock divider for 1200 baud.
    ///
    /// The PIO programs below use eight state-machine cycles per SDI-12 bit.
    /// The returned `(integer, fractional)` pair is rounded to the nearest
    /// 1/256 tick and is intended to be translated into the selected HAL's PIO
    /// clock-divider type by the board adapter.
    pub const fn clock_divider_16_8(system_clock_hz: u32) -> (u16, u8) {
        let denominator = SERIAL_PROGRAM_HZ as u64;
        let raw = ((system_clock_hz as u64 * 256) + (denominator / 2)) / denominator;
        ((raw / 256) as u16, (raw % 256) as u8)
    }

    /// Converts a duration to PIO state-machine cycles at the serial program
    /// clock.
    ///
    /// This rounds up so generated breaks and marking intervals are not shorter
    /// than requested before hardware-specific setup/turnaround cycles are
    /// accounted for.
    pub const fn duration_to_serial_cycles(duration: Duration) -> u32 {
        let numerator = duration
            .as_micros()
            .saturating_mul(SERIAL_PROGRAM_HZ as u64);
        numerator.div_ceil(1_000_000) as u32
    }

    /// Returns the loop counter value consumed by [`line_control_program`].
    pub const fn line_control_loop_count(duration: Duration) -> u32 {
        // `jmp x--` executes once with X = 0 before falling through, so the
        // FIFO value is one less than the requested loop-cycle count.
        duration_to_serial_cycles(duration).saturating_sub(1)
    }

    /// Returns the loop counter value consumed by the run-detector programs.
    ///
    /// The detector loops below spend two PIO cycles per sampled line-state
    /// iteration. This rounds down and then subtracts one for the `jmp x--`
    /// fall-through behavior. Recognition thresholds are biased early so
    /// quantization does not make a spec-minimum run unrecognizable; generation
    /// helpers round up instead. Board firmware should preload this value before
    /// starting the detector state machine and run the state machine at
    /// [`SERIAL_PROGRAM_HZ`]. The observed IRQ margin also depends on when the
    /// state machine is armed, the `wait` sample alignment, pin mapping, and
    /// hardware-specific IRQ latency.
    pub const fn line_run_detector_loop_count(duration: Duration) -> u32 {
        (duration_to_serial_cycles_floor(duration) / RUN_DETECTOR_CYCLES_PER_LOOP).saturating_sub(1)
    }

    const fn duration_to_serial_cycles_floor(duration: Duration) -> u32 {
        let numerator = duration
            .as_micros()
            .saturating_mul(SERIAL_PROGRAM_HZ as u64);
        (numerator / 1_000_000) as u32
    }

    /// Converts the bus trait's byte-start availability deadline into a
    /// complete-frame deadline for FIFO-backed receivers.
    ///
    /// SDI-12 read timeouts are expressed as the time allowed for the next byte
    /// to start. The PIO RX program pushes to the FIFO only after sampling the
    /// stop bit, so callers waiting on that FIFO need one full physical
    /// character time of extra allowance.
    pub const fn complete_frame_timeout(timeout: Duration) -> Duration {
        timeout.saturating_add(Duration::from_micros(sdi12_bus::BYTE_TIME_7E1_US))
    }

    /// Encodes an ASCII byte as the eight physical data/parity bits consumed by
    /// the TX PIO program.
    ///
    /// Start and stop bits are generated by the PIO program. The returned byte
    /// contains only the LSB-first 7E1 data/parity portion, inverted for the
    /// SDI-12 physical line convention where marking is low and spacing is high.
    pub fn encode_ascii_data_bits(byte: u8) -> Result<u8, sdi12_core::Error> {
        Ok(!pack_7e1_as_8n1(byte)?)
    }

    pub fn decode_ascii_data_bits(physical_bits: u8) -> Result<u8, sdi12_core::Error> {
        unpack_7e1_from_8n1(!physical_bits)
    }

    /// Decodes the low eight data/parity bits and verifies the captured stop bit.
    ///
    /// [`rx_serial_with_stop_program`] pushes the physical data/parity bits in
    /// the low byte and the physical stop-bit sample in bit 8. Because SDI-12
    /// physical marking is low, a valid stop bit is [`MARK_PIN_LEVEL`].
    pub fn decode_ascii_frame_bits(physical_bits_with_stop: u16) -> Result<u8, sdi12_core::Error> {
        if captured_stop_bit(physical_bits_with_stop) != MARK_PIN_LEVEL {
            return Err(sdi12_core::Error::FramingError);
        }
        decode_ascii_data_bits(captured_data_bits(physical_bits_with_stop))
    }

    pub const fn encode_binary_data_bits(byte: u8) -> u8 {
        !byte
    }

    pub const fn decode_binary_data_bits(physical_bits: u8) -> u8 {
        !physical_bits
    }

    pub const fn decode_binary_frame_bits(
        physical_bits_with_stop: u16,
    ) -> Result<u8, sdi12_core::Error> {
        if captured_stop_bit(physical_bits_with_stop) != MARK_PIN_LEVEL {
            return Err(sdi12_core::Error::FramingError);
        }
        Ok(decode_binary_data_bits(captured_data_bits(
            physical_bits_with_stop,
        )))
    }

    pub const fn captured_data_bits(physical_bits_with_stop: u16) -> u8 {
        physical_bits_with_stop as u8
    }

    pub const fn captured_stop_bit(physical_bits_with_stop: u16) -> u8 {
        ((physical_bits_with_stop >> 8) & 1) as u8
    }

    /// PIO program for one-pin SDI-12 serial transmit.
    ///
    /// Its side-set bit is part of the DATA waveform: start is spacing,
    /// stop/idle is marking. A future DATA+DIR PIO path should be a separately
    /// validated program or paired state-machine binding that adds hardware
    /// direction control at the same turnaround seams; do not repurpose this
    /// side-set bit as DIR without re-validating the DATA waveform.
    pub fn tx_serial_program() -> pio::Program<{ pio::RP2040_MAX_PROGRAM_SIZE }> {
        pio::pio_asm!(
            ".side_set 1 opt",
            ".wrap_target",
            "pull block side 0 [7]",
            "set x, 7 side 1 [7]",
            "bitloop:",
            "out pins, 1",
            "jmp x-- bitloop [6]",
            ".wrap",
            options(max_program_size = pio::RP2040_MAX_PROGRAM_SIZE)
        )
        .program
    }

    /// PIO program for capturing the eight physical data/parity bits of a byte.
    ///
    /// ASCII parity can be checked after [`decode_ascii_data_bits`]. Use
    /// [`rx_serial_with_stop_program`] when the board binding also wants a
    /// source-ready stop-bit sample for framing-error reporting.
    pub fn rx_serial_program() -> pio::Program<{ pio::RP2040_MAX_PROGRAM_SIZE }> {
        pio::pio_asm!(
            ".wrap_target",
            "wait 1 pin 0",
            // Wait cycle + set delay + first in cycle centers the first data-bit sample.
            "set x, 7 [10]",
            "bitloop:",
            "in pins, 1 [6]",
            "jmp x-- bitloop",
            "in null, 24",
            "push block",
            ".wrap",
            options(max_program_size = pio::RP2040_MAX_PROGRAM_SIZE)
        )
        .program
    }

    /// PIO program for capturing data/parity bits plus the physical stop bit.
    ///
    /// The pushed word has data/parity in the low eight bits and the stop-bit
    /// sample in bit 8. The stop bit is sampled outside the data/parity loop so
    /// the state machine can return to `wait 1 pin 0` before the next start bit
    /// in a back-to-back byte stream. Board firmware can pass that value to
    /// [`decode_ascii_frame_bits`] or [`decode_binary_frame_bits`]. The helper
    /// can classify a spacing stop bit as a framing error; the exact sample
    /// margin still needs a hardware timing capture for the selected state
    /// machine, pin mapping, clock divider, and interface circuit.
    pub fn rx_serial_with_stop_program() -> pio::Program<{ pio::RP2040_MAX_PROGRAM_SIZE }> {
        pio::pio_asm!(
            ".wrap_target",
            "wait 1 pin 0",
            // Wait cycle + set delay + first in cycle centers the first data-bit sample.
            "set x, 7 [10]",
            "bitloop:",
            "in pins, 1 [6]",
            "jmp x-- bitloop",
            "in pins, 1",
            "in null, 23",
            "push block",
            ".wrap",
            options(max_program_size = pio::RP2040_MAX_PROGRAM_SIZE)
        )
        .program
    }

    /// PIO program for timed spacing drive followed by active marking.
    ///
    /// Push [`line_control_loop_count`] into the TX FIFO before starting the
    /// state machine. The caller must configure the data pin as an output
    /// before pushing the loop count. The program drives the configured pin to
    /// spacing, waits for the requested loop count, drives marking, and raises
    /// [`LINE_CONTROL_DONE_IRQ`].
    /// The final hardware timing must still be measured with the selected
    /// state-machine configuration and external SDI-12 interface circuit.
    pub fn line_control_program() -> pio::Program<{ pio::RP2040_MAX_PROGRAM_SIZE }> {
        pio::pio_asm!(
            ".wrap_target",
            "pull block",
            "mov x, osr",
            "set pins, 1",
            "drive_loop:",
            "jmp x-- drive_loop",
            "set pins, 0",
            "irq 0",
            ".wrap",
            options(max_program_size = pio::RP2040_MAX_PROGRAM_SIZE)
        )
        .program
    }

    /// PIO program for detecting a continuous spacing run.
    ///
    /// This is intended for responder break detection. Push
    /// [`line_run_detector_loop_count`] for the target threshold before
    /// starting the state machine. The program waits for spacing, samples the
    /// pin while it remains spacing, raises [`RUN_DETECTED_IRQ`] once the
    /// threshold is reached, and raises [`RUN_ABORTED_IRQ`] when the line leaves
    /// spacing too early. Configure both the PIO input-pin base used by
    /// `wait ... pin 0` and the `jmp pin` selector to the SDI-12 data line.
    /// Arm the detector while the line is in the opposite state when you need
    /// transition-relative timing. The exact recognition margin must still be
    /// measured with the selected clock divider, pin mapping, IRQ handling, and
    /// external circuit.
    pub fn spacing_run_detector_program() -> pio::Program<{ pio::RP2040_MAX_PROGRAM_SIZE }> {
        pio::pio_asm!(
            "pull block",
            ".wrap_target",
            "start:",
            "wait 1 pin 0",
            "mov x, osr",
            "spacing_loop:",
            "jmp pin spacing_still_high",
            "irq 1",
            "jmp start",
            "spacing_still_high:",
            "jmp x-- spacing_loop",
            "irq 0",
            ".wrap",
            options(max_program_size = pio::RP2040_MAX_PROGRAM_SIZE)
        )
        .program
    }

    /// Compact PIO program for detecting a continuous spacing run.
    ///
    /// This variant omits the diagnostic abort IRQ so full responder bring-up
    /// can fit TX, RX with stop-bit capture, line control, spacing detection,
    /// and marking detection in one RP PIO block. It raises
    /// [`RUN_DETECTED_IRQ`] after the threshold is reached, then wraps back to
    /// wait for the next spacing run. If spacing ends early it silently re-arms.
    pub fn compact_spacing_run_detector_program() -> pio::Program<{ pio::RP2040_MAX_PROGRAM_SIZE }>
    {
        pio::pio_asm!(
            "pull block",
            ".wrap_target",
            "start:",
            "wait 1 pin 0",
            "mov x, osr",
            "spacing_loop:",
            "jmp pin spacing_still_high",
            "jmp start",
            "spacing_still_high:",
            "jmp x-- spacing_loop",
            "irq 0",
            ".wrap",
            options(max_program_size = pio::RP2040_MAX_PROGRAM_SIZE)
        )
        .program
    }

    /// PIO program for detecting a continuous marking run.
    ///
    /// This is intended for post-break marking-idle detection. Push
    /// [`line_run_detector_loop_count`] for the target threshold before
    /// starting the state machine. The program waits for marking, samples the
    /// pin while it remains marking, raises [`RUN_DETECTED_IRQ`] once the
    /// threshold is reached, and raises [`RUN_ABORTED_IRQ`] when spacing appears
    /// too early. Configure both the PIO input-pin base used by `wait ... pin 0`
    /// and the `jmp pin` selector to the SDI-12 data line. Arm the detector
    /// while the line is in the opposite state when you need transition-relative
    /// timing.
    pub fn marking_run_detector_program() -> pio::Program<{ pio::RP2040_MAX_PROGRAM_SIZE }> {
        pio::pio_asm!(
            "pull block",
            ".wrap_target",
            "start:",
            "wait 0 pin 0",
            "mov x, osr",
            "marking_loop:",
            "jmp pin marking_ended",
            "jmp x-- marking_loop",
            "irq 0",
            "jmp start",
            "marking_ended:",
            "irq 1",
            ".wrap",
            options(max_program_size = pio::RP2040_MAX_PROGRAM_SIZE)
        )
        .program
    }

    /// Compact PIO program for detecting a continuous marking run.
    ///
    /// This variant omits the diagnostic abort IRQ so it can share one PIO
    /// instruction memory with the compact spacing detector and recorder
    /// TX/RX/line-control programs. It raises [`RUN_DETECTED_IRQ`] after the
    /// threshold is reached, then wraps back to wait for the next marking run.
    /// If marking ends early it silently re-arms.
    pub fn compact_marking_run_detector_program() -> pio::Program<{ pio::RP2040_MAX_PROGRAM_SIZE }>
    {
        pio::pio_asm!(
            "pull block",
            ".wrap_target",
            "start:",
            "wait 0 pin 0",
            "mov x, osr",
            "marking_loop:",
            "jmp pin start",
            "jmp x-- marking_loop",
            "irq 0",
            ".wrap",
            options(max_program_size = pio::RP2040_MAX_PROGRAM_SIZE)
        )
        .program
    }
}

#[cfg(all(target_arch = "arm", feature = "usb-supervision"))]
pub mod usb_supervision {
    use core::fmt::{self, Write as _};

    use embassy_executor::Spawner;
    use embassy_rp::{Peri, peripherals};
    use embassy_sync::{
        blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal,
    };
    use embassy_usb::{
        Builder, Config, UsbDevice,
        class::cdc_acm::{CdcAcmClass, State},
    };
    use heapless::String;
    use static_cell::StaticCell;

    pub const TEXT_LINE_CAPACITY: usize = 128;
    pub const TEXT_QUEUE_CAPACITY: usize = 32;
    /// Bench-only USB identity for example firmware, not a product VID/PID.
    pub const DEFAULT_VENDOR_ID: u16 = 0xc0de;
    pub const DEFAULT_PRODUCT_ID: u16 = 0x0012;
    pub const DEFAULT_MANUFACTURER: &str = "sdi12-rs";

    type UsbDriver = embassy_rp::usb::Driver<'static, peripherals::USB>;
    type RpUsbDevice = UsbDevice<'static, UsbDriver>;
    type RpCdc = CdcAcmClass<'static, UsbDriver>;

    #[derive(Debug, Clone, Eq, PartialEq)]
    pub struct UsbSupervisorLine {
        text: String<TEXT_LINE_CAPACITY>,
    }

    impl UsbSupervisorLine {
        pub fn from_args(args: fmt::Arguments<'_>) -> Result<Self, fmt::Error> {
            let mut text = String::new();
            text.write_fmt(args)?;
            if !text.as_str().ends_with('\n') {
                text.push('\n').map_err(|_| fmt::Error)?;
            }
            Ok(Self { text })
        }

        pub fn as_bytes(&self) -> &[u8] {
            self.text.as_bytes()
        }
    }

    static USB_LOG_CHANNEL: Channel<
        CriticalSectionRawMutex,
        UsbSupervisorLine,
        TEXT_QUEUE_CAPACITY,
    > = Channel::new();
    static USB_HOST_CONNECTED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

    pub fn spawn_text_supervision(
        spawner: &Spawner,
        usb: Peri<'static, peripherals::USB>,
        product: &'static str,
        serial_number: &'static str,
        irq: impl embassy_rp::interrupt::typelevel::Binding<
            <peripherals::USB as embassy_rp::usb::Instance>::Interrupt,
            embassy_rp::usb::InterruptHandler<peripherals::USB>,
        > + 'static,
    ) -> bool {
        static CONFIG_DESCRIPTOR: StaticCell<[u8; 256]> = StaticCell::new();
        static BOS_DESCRIPTOR: StaticCell<[u8; 256]> = StaticCell::new();
        static MSOS_DESCRIPTOR: StaticCell<[u8; 256]> = StaticCell::new();
        static CONTROL_BUF: StaticCell<[u8; 64]> = StaticCell::new();
        static CDC_STATE: StaticCell<State<'static>> = StaticCell::new();

        let driver = embassy_rp::usb::Driver::new(usb, irq);
        let mut config = Config::new(DEFAULT_VENDOR_ID, DEFAULT_PRODUCT_ID);
        config.manufacturer = Some(DEFAULT_MANUFACTURER);
        config.product = Some(product);
        config.serial_number = Some(serial_number);

        let mut builder = Builder::new(
            driver,
            config,
            CONFIG_DESCRIPTOR.init([0; 256]),
            BOS_DESCRIPTOR.init([0; 256]),
            MSOS_DESCRIPTOR.init([0; 256]),
            CONTROL_BUF.init([0; 64]),
        );
        let cdc_state = CDC_STATE.init(State::new());
        let class = CdcAcmClass::new(&mut builder, cdc_state, 64);
        let usb = builder.build();

        let device_spawned = match usb_device_task(usb) {
            Ok(token) => {
                spawner.spawn(token);
                true
            }
            Err(_) => false,
        };
        let logger_spawned = match usb_log_task(class) {
            Ok(token) => {
                spawner.spawn(token);
                true
            }
            Err(_) => false,
        };
        device_spawned && logger_spawned
    }

    pub async fn wait_host() {
        USB_HOST_CONNECTED.wait().await;
    }

    pub fn try_log_line(args: fmt::Arguments<'_>) -> bool {
        match UsbSupervisorLine::from_args(args) {
            Ok(line) => USB_LOG_CHANNEL.try_send(line).is_ok(),
            Err(_) => false,
        }
    }

    #[embassy_executor::task]
    async fn usb_device_task(mut usb: RpUsbDevice) {
        usb.run().await;
    }

    #[embassy_executor::task]
    async fn usb_log_task(mut class: RpCdc) {
        loop {
            class.wait_connection().await;
            USB_HOST_CONNECTED.signal(());
            let _ = write_usb_line(&mut class, b"sdi12 USB supervision connected\r\n").await;
            loop {
                let line = USB_LOG_CHANNEL.receive().await;
                if write_usb_line(&mut class, line.as_bytes()).await.is_err() {
                    break;
                }
            }
        }
    }

    async fn write_usb_line(class: &mut RpCdc, bytes: &[u8]) -> Result<(), ()> {
        for chunk in bytes.chunks(64) {
            class.write_packet(chunk).await.map_err(|_| ())?;
        }
        if bytes.len() % 64 == 0 {
            class.write_packet(&[]).await.map_err(|_| ())?;
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "pio-programs"))]
mod tests {
    use super::pio_programs;

    #[test]
    fn pio_clock_divider_targets_1200_baud_with_eight_cycles_per_bit() {
        assert_eq!(pio_programs::clock_divider_16_8(125_000_000), (13_020, 213));
        assert_eq!(pio_programs::clock_divider_16_8(150_000_000), (15_625, 0));
        assert_eq!(pio_programs::SERIAL_PROGRAM_HZ, 9_600);
    }

    #[test]
    fn pio_line_control_counts_round_up_to_serial_program_cycles() {
        assert_eq!(
            pio_programs::duration_to_serial_cycles(sdi12_bus::RECORDER_FLOWCHART_BREAK),
            120
        );
        assert_eq!(
            pio_programs::line_control_loop_count(sdi12_bus::RECORDER_FLOWCHART_BREAK),
            119
        );
    }

    #[test]
    fn pio_run_detector_counts_round_down_to_two_cycle_loops() {
        assert_eq!(
            pio_programs::duration_to_serial_cycles(sdi12_bus::BREAK_RECOGNIZE_ALWAYS),
            116
        );
        assert_eq!(
            pio_programs::line_run_detector_loop_count(sdi12_bus::BREAK_RECOGNIZE_ALWAYS),
            56
        );
        assert_eq!(
            pio_programs::line_run_detector_loop_count(sdi12_bus::BREAK_RECOGNIZE_MIN),
            54
        );
        assert_eq!(
            pio_programs::line_run_detector_loop_count(sdi12_bus::MARK_BEFORE_COMMAND),
            38
        );
        assert_eq!(
            pio_programs::line_run_detector_loop_count(sdi12_bus::MARK_RECOGNIZE_MIN),
            37
        );
    }

    #[test]
    fn pio_complete_frame_timeout_adds_one_character_time() {
        assert_eq!(
            pio_programs::complete_frame_timeout(sdi12_bus::INTER_CHARACTER_MAX),
            sdi12_bus::Duration::from_micros(
                sdi12_bus::INTER_CHARACTER_MAX.as_micros() + sdi12_bus::BYTE_TIME_7E1_US
            )
        );
    }

    #[test]
    fn pio_data_bit_helpers_round_trip_ascii_and_binary() {
        let encoded = pio_programs::encode_ascii_data_bits(b'A').unwrap();
        assert_eq!(pio_programs::decode_ascii_data_bits(encoded), Ok(b'A'));
        let ascii_frame = encoded as u16 | ((pio_programs::MARK_PIN_LEVEL as u16) << 8);
        let bad_ascii_frame = encoded as u16 | ((pio_programs::SPACE_PIN_LEVEL as u16) << 8);
        assert_eq!(pio_programs::decode_ascii_frame_bits(ascii_frame), Ok(b'A'));
        assert_eq!(
            pio_programs::decode_ascii_frame_bits(bad_ascii_frame),
            Err(sdi12_core::Error::FramingError)
        );

        let binary = pio_programs::encode_binary_data_bits(0b1010_0101);
        assert_eq!(pio_programs::decode_binary_data_bits(binary), 0b1010_0101);
        let binary_frame = binary as u16 | ((pio_programs::MARK_PIN_LEVEL as u16) << 8);
        let bad_binary_frame = binary as u16 | ((pio_programs::SPACE_PIN_LEVEL as u16) << 8);
        assert_eq!(
            pio_programs::decode_binary_frame_bits(binary_frame),
            Ok(0b1010_0101)
        );
        assert_eq!(
            pio_programs::decode_binary_frame_bits(bad_binary_frame),
            Err(sdi12_core::Error::FramingError)
        );
    }

    #[test]
    fn pio_programs_assemble_with_expected_pin_levels() {
        let tx = pio_programs::tx_serial_program();
        let rx = pio_programs::rx_serial_program();
        let rx_with_stop = pio_programs::rx_serial_with_stop_program();
        let line_control = pio_programs::line_control_program();
        let spacing_detector = pio_programs::spacing_run_detector_program();
        let marking_detector = pio_programs::marking_run_detector_program();
        let compact_spacing_detector = pio_programs::compact_spacing_run_detector_program();
        let compact_marking_detector = pio_programs::compact_marking_run_detector_program();

        assert!(!tx.code.is_empty());
        assert!(!rx.code.is_empty());
        assert!(!rx_with_stop.code.is_empty());
        assert!(!line_control.code.is_empty());
        assert!(!spacing_detector.code.is_empty());
        assert!(!marking_detector.code.is_empty());
        assert!(!compact_spacing_detector.code.is_empty());
        assert!(!compact_marking_detector.code.is_empty());
        assert_eq!(tx.wrap.target, 0);
        assert_eq!(rx.wrap.target, 0);
        assert_eq!(rx_with_stop.wrap.target, 0);
        assert_eq!(line_control.wrap.target, 0);
        assert_eq!(spacing_detector.wrap.target, 1);
        assert_eq!(marking_detector.wrap.target, 1);
        assert_eq!(compact_spacing_detector.wrap.target, 1);
        assert_eq!(compact_marking_detector.wrap.target, 1);
        assert_eq!(pio_programs::MARK_PIN_LEVEL, 0);
        assert_eq!(pio_programs::SPACE_PIN_LEVEL, 1);
        assert_eq!(pio_programs::LINE_CONTROL_DONE_IRQ, 0);
        assert_eq!(pio_programs::RUN_DETECTED_IRQ, 0);
        assert_eq!(pio_programs::RUN_ABORTED_IRQ, 1);
    }

    #[test]
    fn pio_program_memory_fits_common_bringup_subsets() {
        let tx = pio_programs::tx_serial_program();
        let rx = pio_programs::rx_serial_program();
        let rx_with_stop = pio_programs::rx_serial_with_stop_program();
        let line_control = pio_programs::line_control_program();
        let spacing_detector = pio_programs::spacing_run_detector_program();
        let marking_detector = pio_programs::marking_run_detector_program();
        let compact_spacing_detector = pio_programs::compact_spacing_run_detector_program();
        let compact_marking_detector = pio_programs::compact_marking_run_detector_program();

        assert_eq!(tx.code.len(), pio_programs::TX_SERIAL_PROGRAM_WORDS);
        assert_eq!(rx.code.len(), pio_programs::RX_SERIAL_PROGRAM_WORDS);
        assert_eq!(
            rx_with_stop.code.len(),
            pio_programs::RX_SERIAL_WITH_STOP_PROGRAM_WORDS
        );
        assert_eq!(
            line_control.code.len(),
            pio_programs::LINE_CONTROL_PROGRAM_WORDS
        );
        assert_eq!(
            spacing_detector.code.len(),
            pio_programs::SPACING_RUN_DETECTOR_PROGRAM_WORDS
        );
        assert_eq!(
            marking_detector.code.len(),
            pio_programs::MARKING_RUN_DETECTOR_PROGRAM_WORDS
        );
        assert_eq!(
            compact_spacing_detector.code.len(),
            pio_programs::COMPACT_SPACING_RUN_DETECTOR_PROGRAM_WORDS
        );
        assert_eq!(
            compact_marking_detector.code.len(),
            pio_programs::COMPACT_MARKING_RUN_DETECTOR_PROGRAM_WORDS
        );

        let recorder_program_words =
            tx.code.len() + rx_with_stop.code.len() + line_control.code.len();
        let detector_program_words =
            rx_with_stop.code.len() + spacing_detector.code.len() + marking_detector.code.len();
        let all_program_words =
            recorder_program_words + spacing_detector.code.len() + marking_detector.code.len();
        let compact_responder_program_words = recorder_program_words
            + compact_spacing_detector.code.len()
            + compact_marking_detector.code.len();

        assert!(recorder_program_words <= pio::RP2040_MAX_PROGRAM_SIZE);
        assert!(detector_program_words <= pio::RP2040_MAX_PROGRAM_SIZE);
        assert!(all_program_words > pio::RP2040_MAX_PROGRAM_SIZE);
        assert_eq!(
            compact_responder_program_words,
            pio::RP2040_MAX_PROGRAM_SIZE - 2
        );
    }

    #[test]
    fn pio_program_allocation_exposes_first_board_subsets() {
        let recorder = pio_programs::PioProgramAllocation::recorder_smoke();
        let detector = pio_programs::PioProgramAllocation::responder_detector();
        let responder = pio_programs::PioProgramAllocation::responder_full();
        let compact_responder = pio_programs::PioProgramAllocation::responder_full_compact();

        assert_eq!(recorder.instruction_words(), 17);
        assert_eq!(detector.instruction_words(), 23);
        assert_eq!(responder.instruction_words(), 33);
        assert_eq!(compact_responder.instruction_words(), 30);
        assert!(recorder.fits_in_one_pio_block());
        assert!(detector.fits_in_one_pio_block());
        assert!(!responder.fits_in_one_pio_block());
        assert!(compact_responder.fits_in_one_pio_block());
    }

    #[test]
    fn pio_timing_plan_exposes_first_board_loop_counts() {
        let plan = pio_programs::PioTimingPlan::new(125_000_000);

        assert_eq!(plan.clock_divider_16_8(), (13_020, 213));
        assert_eq!(plan.recorder_break_loop_count, 119);
        assert_eq!(plan.break_detector_loop_count, 54);
        assert_eq!(plan.mark_detector_loop_count, 37);
    }
}

#[cfg(all(test, feature = "evidence"))]
mod evidence_tests {
    use super::*;
    use sdi12_bringup::evidence::{
        BoardFamily, BringupEvidence, Counterpart, EvidenceField, HardwareRole,
    };
    use sdi12_core::Address;

    #[test]
    fn rp_profile_maps_to_shared_hardware_evidence_profile() {
        let profile = RpPioProfile::recorder(RpBoard::Pico2W, 16).evidence_profile(
            "pico2w recorder",
            "bench interface rev A",
            Counterpart::KnownGoodSensor("bench sensor"),
        );

        assert_eq!(profile.board, BoardFamily::RpPico2W);
        assert_eq!(profile.role, HardwareRole::Recorder);
        assert_eq!(profile.adapter_crate, "sdi12-adapter-embassy-rp");
        assert_eq!(profile.backend, Some("PIO0"));
        assert_eq!(
            profile.backend_detail,
            Some(sdi12_bringup::evidence::BackendDetail::RpPio { pio: "PIO0" })
        );
        assert_eq!(profile.target_triple, Some("thumbv8m.main-none-eabihf"));
        assert_eq!(profile.data_pin, Some("GP16"));
        assert_eq!(profile.interface_circuit, Some("bench interface rev A"));
        assert_eq!(
            profile.capabilities.tx_timing,
            sdi12_bus::TxTimingProvenance::HardwareWaveform
        );
        assert_eq!(
            profile.capabilities.break_detection,
            sdi12_bus::DetectionProvenance::NotSupported
        );
    }

    #[test]
    fn rp_gpio_profile_maps_to_shared_hardware_evidence_profile() {
        let profile = RpGpioProfile::sensor(RpBoard::PicoW, 16, "Embassy time").evidence_profile(
            "pico w gpio sensor",
            "bench interface rev A",
            Counterpart::KnownGoodRecorder("bench recorder"),
        );

        assert_eq!(profile.board, BoardFamily::RpPicoW);
        assert_eq!(profile.role, HardwareRole::Sensor);
        assert_eq!(profile.adapter_crate, "sdi12-adapter-embassy-rp");
        assert_eq!(profile.backend, Some("timer/GPIO bitbang"));
        assert_eq!(
            profile.backend_detail,
            Some(sdi12_bringup::evidence::BackendDetail::RpTimerGpioBitbang {
                timer: "Embassy time",
            },)
        );
        assert_eq!(profile.target_triple, Some("thumbv6m-none-eabi"));
        assert_eq!(profile.data_pin, Some("GP16"));
        assert_eq!(profile.interface_circuit, Some("bench interface rev A"));
        assert_eq!(
            profile.capabilities,
            sdi12_bitbang::GPIO_INPUT_RELEASE_PROVENANCE
        );
    }

    #[test]
    fn rp_pio_sensor_reports_threshold_detector_provenance() {
        let profile = RpPioProfile::sensor(RpBoard::Pico, 16).evidence_profile(
            "pico sensor",
            "bench interface rev A",
            Counterpart::KnownGoodRecorder("bench recorder"),
        );

        assert_eq!(
            profile.capabilities.break_detection,
            sdi12_bus::DetectionProvenance::HardwareThreshold
        );
        assert_eq!(
            profile.capabilities.idle_detection,
            sdi12_bus::DetectionProvenance::HardwareThreshold
        );
    }

    #[test]
    fn invalid_rp_data_pin_does_not_satisfy_evidence_pin() {
        let profile = RpPioProfile::recorder(RpBoard::Pico, 40).evidence_profile(
            "invalid pin recorder",
            "bench interface rev A",
            Counterpart::KnownGoodSensor("bench sensor"),
        );

        assert_eq!(profile.data_pin, None);
    }

    #[test]
    fn rp_profiles_create_recorder_and_demo_sensor_hil_cases() {
        let address = Address::zero();
        let recorder = RpPioProfile::recorder(RpBoard::Pico, 16).recorder_hil_case(
            "pico recorder",
            "bench interface rev A",
            Counterpart::Board {
                family: BoardFamily::RpPico,
                role: HardwareRole::Sensor,
                label: "pico demo sensor",
            },
            sdi12_bringup::RecorderSmokeOptions::full(address),
        );
        let sensor = RpPioProfile::sensor(RpBoard::Pico, 16).demo_sensor_hil_case(
            "pico demo sensor",
            "bench interface rev A",
            Counterpart::Board {
                family: BoardFamily::RpPico,
                role: HardwareRole::Recorder,
                label: "pico recorder",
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
        assert!(missing.contains(&EvidenceField::CommandSequence));
        assert!(missing.contains(&EvidenceField::RecorderBreakTiming));
    }
}
