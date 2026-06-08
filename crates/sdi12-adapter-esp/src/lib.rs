//! ESP32-family SDI-12 adapter bring-up crate.
//!
//! ESP targets may use UART plus GPIO/timer support, packed 8N1 UART framing,
//! RMT-assisted waveforms, or a combination of those pieces. This crate is the
//! opt-in family boundary for ESP SDI-12 support. It records compile-checked
//! target profiles and validation steps without claiming that a generic ESP UART
//! or RMT channel is already a compliant SDI-12 bus.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

pub use sdi12_adapter_gpio::{GpioBus, LevelMapping, SemanticLine, Timer};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum EspBoard {
    Esp32S3Wroom1,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum EspBackend {
    UartGpioTimer,
    PackedUartGpioTimer,
    RmtGpio,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Role {
    Recorder,
    Sensor,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct EspProfile {
    pub board: EspBoard,
    pub backend: EspBackend,
    pub uart: &'static str,
    pub data_pin: &'static str,
    pub rmt_channel: Option<&'static str>,
    pub role: Role,
}

pub type EspBringupBus<L, T> = GpioBus<L, T>;

impl EspProfile {
    pub const fn new(
        board: EspBoard,
        backend: EspBackend,
        uart: &'static str,
        data_pin: &'static str,
        rmt_channel: Option<&'static str>,
        role: Role,
    ) -> Self {
        Self {
            board,
            backend,
            uart,
            data_pin,
            rmt_channel,
            role,
        }
    }

    pub const fn esp32_s3_wroom1_recorder(
        uart: &'static str,
        data_pin: &'static str,
        rmt_channel: Option<&'static str>,
    ) -> Self {
        Self::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::RmtGpio,
            uart,
            data_pin,
            rmt_channel,
            Role::Recorder,
        )
    }

    pub const fn esp32_s3_wroom1_sensor(
        uart: &'static str,
        data_pin: &'static str,
        rmt_channel: Option<&'static str>,
    ) -> Self {
        Self::new(
            EspBoard::Esp32S3Wroom1,
            EspBackend::RmtGpio,
            uart,
            data_pin,
            rmt_channel,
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
            EspBackend::UartGpioTimer => "UART/GPIO/timer",
            EspBackend::PackedUartGpioTimer => "packed UART/GPIO/timer",
            EspBackend::RmtGpio => "RMT/GPIO",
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
        .with_backend_detail(sdi12_bringup::evidence::BackendDetail::EspUartRmt {
            uart: self.uart,
            rmt_channel: self.rmt_channel,
        })
        .with_target_triple(self.evidence_target_triple())
        .with_data_pin(self.data_pin)
        .with_interface_circuit(interface_circuit)
        .with_counterpart(counterpart)
    }
}

pub const VALIDATION_STEPS: &[&str] = &[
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
    use sdi12_bringup::evidence::{BoardFamily, Counterpart, HardwareRole};

    #[test]
    fn esp_profile_maps_to_shared_hardware_evidence_profile() {
        let profile = EspProfile::esp32_s3_wroom1_recorder("UART1", "GPIO4", Some("RMT0"))
            .evidence_profile(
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
            Some(sdi12_bringup::evidence::BackendDetail::EspUartRmt {
                uart: "UART1",
                rmt_channel: Some("RMT0"),
            })
        );
        assert_eq!(profile.target_triple, Some("xtensa-esp32s3-none-elf"));
        assert_eq!(profile.data_pin, Some("GPIO4"));
        assert_eq!(profile.interface_circuit, Some("bench interface rev A"));
    }
}
