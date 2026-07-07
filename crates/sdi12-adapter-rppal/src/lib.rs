//! Raspberry Pi `rppal` adapter for SDI-12.
//!
//! This crate adapts `rppal::gpio::IoPin` to the semantic line backend used by
//! `sdi12-adapter-linux-gpio`. It intentionally does not fork recorder or
//! responder protocol logic: use [`RppalBus`] anywhere a `sdi12-bus` blocking
//! recorder or responder bus is accepted.
//!
//! Like all Linux userspace GPIO approaches, this is best-effort until measured
//! on the target Raspberry Pi, kernel, and interface circuit.

#![deny(unsafe_code)]

pub use sdi12_adapter_linux_gpio::{LinuxGpioBus, SemanticLine};
pub use sdi12_bus::line::{GpioLevel, LevelMapping};

#[cfg(target_os = "linux")]
mod linux {
    use super::{GpioLevel, LevelMapping, LinuxGpioBus, SemanticLine};
    use rppal::gpio::{Gpio, IoPin, Level, Mode};
    use sdi12_bus::{LineState, ReleaseProvenance};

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
    pub struct RppalLine {
        pin: IoPin,
        mapping: LevelMapping,
        release_mode: ReleaseMode,
    }

    pub type RppalBus = LinuxGpioBus<RppalLine>;

    impl RppalLine {
        pub fn open(
            bcm_pin: u8,
            mapping: LevelMapping,
            release_mode: ReleaseMode,
        ) -> Result<Self, rppal::gpio::Error> {
            let pin = Gpio::new()?.get(bcm_pin)?.into_io(Mode::Input);
            Ok(Self {
                pin,
                mapping,
                release_mode,
            })
        }

        pub fn from_io_pin(pin: IoPin, mapping: LevelMapping, release_mode: ReleaseMode) -> Self {
            Self {
                pin,
                mapping,
                release_mode,
            }
        }

        pub fn into_io_pin(self) -> IoPin {
            self.pin
        }

        fn drive_level(&mut self, level: Level) {
            match level {
                Level::High => self.pin.set_high(),
                Level::Low => self.pin.set_low(),
            }
            self.pin.set_mode(Mode::Output);
        }

        fn level_for_state(&self, state: LineState) -> Level {
            match self.mapping.level_for_state(state) {
                GpioLevel::Active => Level::High,
                GpioLevel::Inactive => Level::Low,
            }
        }
    }

    impl SemanticLine for RppalLine {
        type Error = rppal::gpio::Error;

        fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
            self.drive_level(self.level_for_state(state));
            Ok(())
        }

        fn release(&mut self) -> Result<(), Self::Error> {
            match self.release_mode {
                ReleaseMode::Input => self.pin.set_mode(Mode::Input),
                ReleaseMode::DriveMarking => {
                    self.drive_level(self.level_for_state(LineState::Marking))
                }
            }
            Ok(())
        }

        fn sample(&mut self) -> Result<LineState, Self::Error> {
            let level = match self.pin.read() {
                Level::High => GpioLevel::Active,
                Level::Low => GpioLevel::Inactive,
            };
            Ok(self.mapping.state_for_level(level))
        }

        fn release_behavior(&self) -> ReleaseProvenance {
            match self.release_mode {
                ReleaseMode::Input => ReleaseProvenance::HighImpedance,
                ReleaseMode::DriveMarking => ReleaseProvenance::DriveMarking,
            }
        }
    }

    pub fn open_bus(
        bcm_pin: u8,
        mapping: LevelMapping,
        release_mode: ReleaseMode,
    ) -> Result<RppalBus, rppal::gpio::Error> {
        Ok(LinuxGpioBus::new(RppalLine::open(
            bcm_pin,
            mapping,
            release_mode,
        )?))
    }
}

#[cfg(target_os = "linux")]
pub use linux::{ReleaseMode, RppalBus, RppalLine, open_bus};
