//! ESP32-family SDI-12 adapter bring-up crate.
//!
//! ESP targets may use a timer-backed GPIO bitbang bus, UART plus GPIO/timer
//! support, packed 8N1 UART framing, RMT-assisted waveforms, or a combination
//! of those pieces. This crate is the opt-in family boundary for ESP SDI-12
//! support. It records compile-checked target profiles and validation steps
//! without claiming that a generic ESP UART or RMT channel is already a
//! compliant SDI-12 bus.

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
pub const ESP_RMT_RECORDER_BREAK_TICKS: u16 =
    sdi12_bus::RECORDER_FLOWCHART_BREAK.as_micros() as u16;
pub const ESP_RMT_MARK_BEFORE_COMMAND_TICKS: u16 =
    sdi12_bus::MARK_BEFORE_COMMAND.as_micros() as u16;
pub const ESP_RMT_BREAK_RECOGNIZE_ALWAYS_TICKS: u16 =
    sdi12_bus::BREAK_RECOGNIZE_ALWAYS.as_micros() as u16;

const _: () = assert!(sdi12_bus::RECORDER_FLOWCHART_BREAK.as_micros() <= u16::MAX as u64);
const _: () = assert!(sdi12_bus::MARK_BEFORE_COMMAND.as_micros() <= u16::MAX as u64);
const _: () = assert!(sdi12_bus::BREAK_RECOGNIZE_ALWAYS.as_micros() <= u16::MAX as u64);

#[cfg(all(
    any(target_arch = "xtensa", target_arch = "riscv32"),
    feature = "esp-hal-uart"
))]
pub mod esp_hal_uart {
    use super::EspUartFrameMode;
    use esp_hal::uart::{Config, DataBits, Parity, StopBits};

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
}

#[cfg(all(
    any(target_arch = "xtensa", target_arch = "riscv32"),
    feature = "esp-hal-rmt"
))]
pub mod esp_hal_rmt {
    use esp_hal::{
        gpio::Level,
        rmt::{PulseCode, RxChannelConfig, TxChannelConfig},
    };

    use super::{
        ESP_RMT_BREAK_RECOGNIZE_ALWAYS_TICKS, ESP_RMT_MARK_BEFORE_COMMAND_TICKS,
        ESP_RMT_RECORDER_BREAK_TICKS,
    };

    pub fn tx_channel_config() -> TxChannelConfig {
        TxChannelConfig::default()
            .with_clk_divider(1)
            .with_idle_output(false)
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
    "validate UART 1200-baud 7E1 support or choose packed 8N1",
    "capture RMT or GPIO break generation and release timing",
    "capture ASCII and high-volume binary frame timing",
    "verify parity/framing event handling or documented retry fallback",
    "validate responder break/idle detection under interrupt load",
    "verify electrical release through the selected SDI-12 interface circuit",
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
    fn rmt_tick_plan_matches_sdi12_timing_boundaries() {
        assert_eq!(ESP_RMT_TICK_HZ, 1_000_000);
        assert_eq!(ESP_RMT_TICK_US, 1);
        assert_eq!(ESP_RMT_RECORDER_BREAK_TICKS, 12_500);
        assert_eq!(ESP_RMT_MARK_BEFORE_COMMAND_TICKS, 8_330);
        assert_eq!(ESP_RMT_BREAK_RECOGNIZE_ALWAYS_TICKS, 12_000);
    }
}
