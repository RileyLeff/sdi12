//! STM32 SDI-12 adapter bring-up crate for Embassy STM32.
//!
//! STM32 families expose several possible SDI-12 implementation strategies:
//! USART-assisted 7E1/8N1 plus GPIO release, packed-UART over raw 8N1, or
//! timer/GPIO sampling. This crate is the opt-in family boundary for those
//! designs. It keeps target profiles and validation steps compile checked while
//! avoiding a false claim that every STM32 UART/GPIO combination is equivalent.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

pub use sdi12_adapter_gpio::{GpioBus, LevelMapping, SemanticLine, Timer};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Stm32Board {
    NucleoH7s3l8,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Stm32Backend {
    UsartGpioTimer {
        uart: &'static str,
        timer: &'static str,
    },
    PackedUartGpioTimer {
        uart: &'static str,
        timer: &'static str,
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
pub enum Stm32UsartFrameMode {
    Ascii7E1,
    Binary8N1,
}

impl Stm32UsartFrameMode {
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
pub struct Stm32Profile {
    pub board: Stm32Board,
    pub backend: Stm32Backend,
    pub data_pin: &'static str,
    pub role: Role,
}

pub type Stm32BringupBus<L, T> = GpioBus<L, T>;

#[cfg(all(target_arch = "arm", feature = "embassy-stm32-usart"))]
pub mod embassy_usart {
    use super::Stm32UsartFrameMode;
    use embassy_stm32::usart::{Config, DataBits, Parity, StopBits};

    pub fn config_for_frame_mode(mode: Stm32UsartFrameMode) -> Config {
        let mut config = Config::default();
        config.baudrate = mode.baudrate();
        config.stop_bits = StopBits::STOP1;
        config.detect_previous_overrun = true;
        config.eager_reads = Some(1);

        match mode {
            Stm32UsartFrameMode::Ascii7E1 => {
                config.data_bits = DataBits::DataBits7;
                config.parity = Parity::ParityEven;
            }
            Stm32UsartFrameMode::Binary8N1 => {
                config.data_bits = DataBits::DataBits8;
                config.parity = Parity::ParityNone;
            }
        }

        config
    }

    pub fn ascii_7e1_config() -> Config {
        config_for_frame_mode(Stm32UsartFrameMode::Ascii7E1)
    }

    pub fn binary_8n1_config() -> Config {
        config_for_frame_mode(Stm32UsartFrameMode::Binary8N1)
    }
}

impl Stm32Profile {
    pub const fn new(
        board: Stm32Board,
        backend: Stm32Backend,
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

    pub const fn nucleo_h7s3l8_recorder(
        uart: &'static str,
        data_pin: &'static str,
        timer: &'static str,
    ) -> Self {
        Self::new(
            Stm32Board::NucleoH7s3l8,
            Stm32Backend::UsartGpioTimer { uart, timer },
            data_pin,
            Role::Recorder,
        )
    }

    pub const fn nucleo_h7s3l8_sensor(
        uart: &'static str,
        data_pin: &'static str,
        timer: &'static str,
    ) -> Self {
        Self::new(
            Stm32Board::NucleoH7s3l8,
            Stm32Backend::UsartGpioTimer { uart, timer },
            data_pin,
            Role::Sensor,
        )
    }
}

#[cfg(feature = "evidence")]
impl Stm32Profile {
    pub const fn evidence_board(self) -> sdi12_bringup::evidence::BoardFamily<'static> {
        match self.board {
            Stm32Board::NucleoH7s3l8 => sdi12_bringup::evidence::BoardFamily::Stm32NucleoH7s3l8,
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
            Stm32Board::NucleoH7s3l8 => "thumbv7em-none-eabihf",
        }
    }

    pub const fn evidence_backend(self) -> &'static str {
        match self.backend {
            Stm32Backend::UsartGpioTimer { .. } => "USART/GPIO/timer",
            Stm32Backend::PackedUartGpioTimer { .. } => "packed UART/GPIO/timer",
            Stm32Backend::TimerGpioBitbang { .. } => "timer/GPIO bitbang",
        }
    }

    pub const fn evidence_backend_detail(self) -> sdi12_bringup::evidence::BackendDetail<'static> {
        match self.backend {
            Stm32Backend::UsartGpioTimer { uart, timer } => {
                sdi12_bringup::evidence::BackendDetail::Stm32UsartGpioTimer { uart, timer }
            }
            Stm32Backend::PackedUartGpioTimer { uart, timer } => {
                sdi12_bringup::evidence::BackendDetail::Stm32PackedUartGpioTimer { uart, timer }
            }
            Stm32Backend::TimerGpioBitbang { timer } => {
                sdi12_bringup::evidence::BackendDetail::Stm32TimerGpioBitbang { timer }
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
            "sdi12-adapter-embassy-stm32",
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
    "target-check Embassy STM32 USART config for SDI-12 ASCII 7E1 and binary 8N1",
    "confirm selected USART supports 1200-baud 7E1 and 8N1 or choose packed 8N1",
    "capture recorder break generation and release timing",
    "capture ASCII and binary frame-mode switching",
    "measure GPIO or USART receive parity/framing event reporting",
    "validate responder break/idle detection and first-byte latency",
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
    fn stm32_profile_maps_to_shared_hardware_evidence_profile() {
        let profile = Stm32Profile::nucleo_h7s3l8_sensor("USART1", "PA9", "TIM2").evidence_profile(
            "nucleo sensor",
            "bench interface rev A",
            Counterpart::KnownGoodRecorder("bench recorder"),
        );

        assert_eq!(profile.board, BoardFamily::Stm32NucleoH7s3l8);
        assert_eq!(profile.role, HardwareRole::Sensor);
        assert_eq!(profile.adapter_crate, "sdi12-adapter-embassy-stm32");
        assert_eq!(profile.backend, Some("USART/GPIO/timer"));
        assert_eq!(
            profile.backend_detail,
            Some(
                sdi12_bringup::evidence::BackendDetail::Stm32UsartGpioTimer {
                    uart: "USART1",
                    timer: "TIM2",
                },
            )
        );
        assert_eq!(profile.target_triple, Some("thumbv7em-none-eabihf"));
        assert_eq!(profile.data_pin, Some("PA9"));
        assert_eq!(profile.interface_circuit, Some("bench interface rev A"));
    }

    #[test]
    fn stm32_backend_detail_matches_non_default_backend_variants() {
        let packed = Stm32Profile::new(
            Stm32Board::NucleoH7s3l8,
            Stm32Backend::PackedUartGpioTimer {
                uart: "USART2",
                timer: "TIM3",
            },
            "PA10",
            Role::Recorder,
        )
        .evidence_profile(
            "nucleo packed recorder",
            "bench interface rev A",
            Counterpart::KnownGoodSensor("bench sensor"),
        );
        let bitbang = Stm32Profile::new(
            Stm32Board::NucleoH7s3l8,
            Stm32Backend::TimerGpioBitbang { timer: "TIM4" },
            "PA11",
            Role::Sensor,
        )
        .evidence_profile(
            "nucleo bitbang sensor",
            "bench interface rev A",
            Counterpart::KnownGoodRecorder("bench recorder"),
        );

        assert_eq!(packed.backend, Some("packed UART/GPIO/timer"));
        assert_eq!(
            packed.backend_detail,
            Some(
                sdi12_bringup::evidence::BackendDetail::Stm32PackedUartGpioTimer {
                    uart: "USART2",
                    timer: "TIM3",
                },
            )
        );
        assert_eq!(bitbang.backend, Some("timer/GPIO bitbang"));
        assert_eq!(
            bitbang.backend_detail,
            Some(sdi12_bringup::evidence::BackendDetail::Stm32TimerGpioBitbang { timer: "TIM4" },)
        );
    }

    #[test]
    fn stm32_profiles_create_recorder_and_demo_sensor_hil_cases() {
        let address = Address::zero();
        let recorder = Stm32Profile::nucleo_h7s3l8_recorder("USART1", "PA9", "TIM2")
            .recorder_hil_case(
                "nucleo recorder",
                "bench interface rev A",
                Counterpart::Board {
                    family: BoardFamily::Stm32NucleoH7s3l8,
                    role: HardwareRole::Sensor,
                    label: "nucleo demo sensor",
                },
                sdi12_bringup::RecorderSmokeOptions::full(address),
            );
        let sensor = Stm32Profile::nucleo_h7s3l8_sensor("USART1", "PA9", "TIM2")
            .demo_sensor_hil_case(
                "nucleo demo sensor",
                "bench interface rev A",
                Counterpart::Board {
                    family: BoardFamily::Stm32NucleoH7s3l8,
                    role: HardwareRole::Recorder,
                    label: "nucleo recorder",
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
            sensor.missing_required_demo_sensor_evidence_fields(
                address,
                &BringupEvidence::new(sensor.profile),
                &mut missing,
            ),
            missing.len(),
        );
        assert!(missing.contains(&EvidenceField::GitCommit));
        assert!(missing.contains(&EvidenceField::DetectedBreakTiming));
        assert!(missing.contains(&EvidenceField::ResponseStartLatency));
    }
}

#[cfg(test)]
mod frame_mode_tests {
    use super::*;

    #[test]
    fn frame_modes_match_sdi12_serial_requirements() {
        assert_eq!(Stm32UsartFrameMode::Ascii7E1.baudrate(), 1200);
        assert_eq!(Stm32UsartFrameMode::Ascii7E1.data_bits(), 7);
        assert!(Stm32UsartFrameMode::Ascii7E1.uses_even_parity());
        assert_eq!(Stm32UsartFrameMode::Ascii7E1.stop_bits(), 1);

        assert_eq!(Stm32UsartFrameMode::Binary8N1.baudrate(), 1200);
        assert_eq!(Stm32UsartFrameMode::Binary8N1.data_bits(), 8);
        assert!(!Stm32UsartFrameMode::Binary8N1.uses_even_parity());
        assert_eq!(Stm32UsartFrameMode::Binary8N1.stop_bits(), 1);
    }
}
