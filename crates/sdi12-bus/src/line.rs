//! Software line contracts and line combinators.
//!
//! The protocol-facing bus traits in this crate model complete SDI-12 bus
//! capabilities. This module is one tier lower: it describes a software-timed
//! semantic line that can drive, release, and sample SDI-12 marking/spacing
//! states. Bit-bang engines use these contracts directly; hardware waveform
//! engines such as PIO, RMT, USART, or DMA should implement the bus capability
//! traits at their natural boundary instead of being forced through this line
//! abstraction.

use crate::{Duration, LineState, ReleaseProvenance};

/// Electrical activity level seen by a platform GPIO-style line.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum GpioLevel {
    Active,
    Inactive,
}

/// Mapping between SDI-12 semantic states and platform GPIO activity levels.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct LevelMapping {
    marking: GpioLevel,
    spacing: GpioLevel,
}

impl LevelMapping {
    /// SDI-12 physical polarity for non-inverting adapters:
    /// marking/idle is low or inactive, spacing/break is high or active.
    pub const ACTIVE_HIGH_SPACING: Self = Self {
        marking: GpioLevel::Inactive,
        spacing: GpioLevel::Active,
    };

    /// Inverted adapter polarity: marking/idle is active, spacing/break is
    /// inactive.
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

/// Software-timed semantic SDI-12 line.
///
/// `drive` and `sample` use SDI-12 semantic states, not raw voltage levels.
/// `sample()` returns the state observable at the host line. While this line is
/// actively driving, that sample may be only local read-back of the driven state
/// rather than an independent observation of the physical bus. Lines with an
/// independent sense path set [`OBSERVES_BUS_WHILE_DRIVING`] to `true`.
///
/// [`OBSERVES_BUS_WHILE_DRIVING`]: Self::OBSERVES_BUS_WHILE_DRIVING
pub trait SemanticLine {
    type Error;

    /// True when `sample()` observes the physical bus through a sense path
    /// independent of the drive path even during this line's own transmit.
    const OBSERVES_BUS_WHILE_DRIVING: bool = false;

    fn drive(&mut self, state: LineState) -> Result<(), Self::Error>;
    fn release(&mut self) -> Result<(), Self::Error>;
    fn sample(&mut self) -> Result<LineState, Self::Error>;

    /// Physical behavior performed by [`release`](Self::release).
    fn release_behavior(&self) -> ReleaseProvenance;
}

/// Software timer contract used by bit-level line engines.
pub trait Timer {
    fn delay(&mut self, duration: Duration);
    fn now(&mut self) -> Duration;
}

/// Direction control for a half-duplex external transceiver.
pub trait DirectionPin {
    type Error;

    /// Put the transceiver in host-to-bus transmit mode.
    fn set_transmit(&mut self) -> Result<(), Self::Error>;

    /// Put the transceiver in bus-to-host receive/release mode.
    fn set_receive(&mut self) -> Result<(), Self::Error>;
}

/// Error from composing a host DATA line with a direction-control pin.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum DataDirError<LineError, DirError> {
    Line(LineError),
    Dir(DirError),
    InnerLineMustReleaseHighZ,
}

/// Two-pin DATA+DIR semantic line for direction-controlled transceivers.
///
/// This is the software-line representation of boards such as the
/// `hardware/sdi12-phy` Rev A adapter. The inner DATA line must release to
/// input/high-Z because the external translator actively drives the host DATA
/// node while DIR is in receive mode.
///
/// The matched-level handoff sequences through SDI-12 marking/idle on both
/// transitions. That keeps the bus from seeing a spacing glitch and avoids
/// sustained host-pin/transceiver fights during ordinary turnarounds.
#[derive(Debug, Clone)]
pub struct DataDirLine<L, D> {
    data: L,
    dir: D,
    driving: bool,
}

impl<L, D> DataDirLine<L, D>
where
    L: SemanticLine,
    D: DirectionPin,
{
    pub fn new(mut data: L, mut dir: D) -> Result<Self, DataDirError<L::Error, D::Error>> {
        if data.release_behavior() != ReleaseProvenance::HighImpedance {
            return Err(DataDirError::InnerLineMustReleaseHighZ);
        }

        dir.set_receive().map_err(DataDirError::Dir)?;
        data.release().map_err(DataDirError::Line)?;
        Ok(Self {
            data,
            dir,
            driving: false,
        })
    }

    pub fn into_parts(self) -> (L, D) {
        (self.data, self.dir)
    }

    pub const fn data_ref(&self) -> &L {
        &self.data
    }

    pub const fn dir_ref(&self) -> &D {
        &self.dir
    }

    pub const fn is_driving(&self) -> bool {
        self.driving
    }
}

impl<L, D> SemanticLine for DataDirLine<L, D>
where
    L: SemanticLine,
    D: DirectionPin,
{
    type Error = DataDirError<L::Error, D::Error>;

    const OBSERVES_BUS_WHILE_DRIVING: bool = false;

    fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
        if !self.driving {
            self.data
                .drive(LineState::Marking)
                .map_err(DataDirError::Line)?;
            self.dir.set_transmit().map_err(DataDirError::Dir)?;
            self.driving = true;
        }
        self.data.drive(state).map_err(DataDirError::Line)
    }

    fn release(&mut self) -> Result<(), Self::Error> {
        if self.driving {
            self.data
                .drive(LineState::Marking)
                .map_err(DataDirError::Line)?;
            self.dir.set_receive().map_err(DataDirError::Dir)?;
            self.driving = false;
        }
        self.data.release().map_err(DataDirError::Line)
    }

    fn sample(&mut self) -> Result<LineState, Self::Error> {
        self.data.sample().map_err(DataDirError::Line)
    }

    fn release_behavior(&self) -> ReleaseProvenance {
        ReleaseProvenance::HighImpedance
    }
}

#[cfg(feature = "embedded-hal")]
pub mod hal {
    use super::DirectionPin;
    use embedded_hal::digital::OutputPin;

    /// Active-high direction pin: high = transmit, low = receive.
    #[derive(Debug, Clone, Copy, Eq, PartialEq)]
    pub struct ActiveHighDir<P> {
        pin: P,
    }

    impl<P> ActiveHighDir<P> {
        pub const fn new(pin: P) -> Self {
            Self { pin }
        }

        pub fn into_inner(self) -> P {
            self.pin
        }
    }

    impl<P> DirectionPin for ActiveHighDir<P>
    where
        P: OutputPin,
    {
        type Error = P::Error;

        fn set_transmit(&mut self) -> Result<(), Self::Error> {
            self.pin.set_high()
        }

        fn set_receive(&mut self) -> Result<(), Self::Error> {
            self.pin.set_low()
        }
    }

    /// Active-low direction pin: low = transmit, high = receive.
    #[derive(Debug, Clone, Copy, Eq, PartialEq)]
    pub struct ActiveLowDir<P> {
        pin: P,
    }

    impl<P> ActiveLowDir<P> {
        pub const fn new(pin: P) -> Self {
            Self { pin }
        }

        pub fn into_inner(self) -> P {
            self.pin
        }
    }

    impl<P> DirectionPin for ActiveLowDir<P>
    where
        P: OutputPin,
    {
        type Error = P::Error;

        fn set_transmit(&mut self) -> Result<(), Self::Error> {
            self.pin.set_low()
        }

        fn set_receive(&mut self) -> Result<(), Self::Error> {
            self.pin.set_high()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LineState;
    use proptest::prelude::*;
    use std::{cell::RefCell, convert::Infallible, rc::Rc, vec::Vec};

    #[derive(Debug, Clone, Copy)]
    enum LineOp {
        Drive(LineState),
        Release,
        Sample,
    }

    #[derive(Debug)]
    struct SharedState {
        dir_transmit: bool,
        data_output: bool,
        data_state: LineState,
        violations: Vec<(&'static str, bool, bool, LineState)>,
        data_drives: usize,
        dir_transmit_edges: usize,
    }

    impl Default for SharedState {
        fn default() -> Self {
            Self {
                dir_transmit: false,
                data_output: false,
                data_state: LineState::Marking,
                violations: Vec::new(),
                data_drives: 0,
                dir_transmit_edges: 0,
            }
        }
    }

    impl SharedState {
        fn observe(&mut self) {
            if self.dir_transmit && !self.data_output {
                self.violations.push((
                    "floating_data_while_transmitting",
                    self.dir_transmit,
                    self.data_output,
                    self.data_state,
                ));
            } else if self.data_output
                && !self.dir_transmit
                && self.data_state == LineState::Spacing
            {
                self.violations.push((
                    "spacing_data_while_receiving",
                    self.dir_transmit,
                    self.data_output,
                    self.data_state,
                ));
            }
        }
    }

    #[derive(Debug, Clone)]
    struct SharedDataLine {
        state: Rc<RefCell<SharedState>>,
        release_behavior: ReleaseProvenance,
    }

    impl SharedDataLine {
        fn high_z(state: Rc<RefCell<SharedState>>) -> Self {
            Self {
                state,
                release_behavior: ReleaseProvenance::HighImpedance,
            }
        }

        fn drive_marking(state: Rc<RefCell<SharedState>>) -> Self {
            Self {
                state,
                release_behavior: ReleaseProvenance::DriveMarking,
            }
        }
    }

    impl SemanticLine for SharedDataLine {
        type Error = Infallible;

        fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
            let mut shared = self.state.borrow_mut();
            shared.data_output = true;
            shared.data_state = state;
            shared.data_drives += 1;
            shared.observe();
            Ok(())
        }

        fn release(&mut self) -> Result<(), Self::Error> {
            let mut shared = self.state.borrow_mut();
            shared.data_output = false;
            shared.observe();
            Ok(())
        }

        fn sample(&mut self) -> Result<LineState, Self::Error> {
            Ok(self.state.borrow().data_state)
        }

        fn release_behavior(&self) -> ReleaseProvenance {
            self.release_behavior
        }
    }

    #[derive(Debug, Clone)]
    struct SharedDirPin {
        state: Rc<RefCell<SharedState>>,
    }

    impl DirectionPin for SharedDirPin {
        type Error = Infallible;

        fn set_transmit(&mut self) -> Result<(), Self::Error> {
            let mut shared = self.state.borrow_mut();
            if !shared.dir_transmit {
                shared.dir_transmit_edges += 1;
            }
            shared.dir_transmit = true;
            shared.observe();
            Ok(())
        }

        fn set_receive(&mut self) -> Result<(), Self::Error> {
            let mut shared = self.state.borrow_mut();
            shared.dir_transmit = false;
            shared.observe();
            Ok(())
        }
    }

    fn arb_line_op() -> impl Strategy<Value = LineOp> {
        prop_oneof![
            Just(LineOp::Drive(LineState::Marking)),
            Just(LineOp::Drive(LineState::Spacing)),
            Just(LineOp::Release),
            Just(LineOp::Sample),
        ]
    }

    proptest! {
        #[test]
        fn data_dir_line_never_enters_bad_handoff_states(
            ops in proptest::collection::vec(arb_line_op(), 0..64)
        ) {
            let state = Rc::new(RefCell::new(SharedState {
                data_state: LineState::Marking,
                ..SharedState::default()
            }));
            let data = SharedDataLine::high_z(Rc::clone(&state));
            let dir = SharedDirPin { state: Rc::clone(&state) };
            let mut line = DataDirLine::new(data, dir).unwrap();

            let mut expected_transitions_to_drive = 0usize;
            let mut logically_driving = false;

            for op in ops {
                match op {
                    LineOp::Drive(state) => {
                        if !logically_driving {
                            expected_transitions_to_drive += 1;
                            logically_driving = true;
                        }
                        line.drive(state).unwrap();
                    }
                    LineOp::Release => {
                        logically_driving = false;
                        line.release().unwrap();
                    }
                    LineOp::Sample => {
                        let _ = line.sample().unwrap();
                    }
                }
            }

            let shared = state.borrow();
            prop_assert_eq!(&shared.violations, &[]);
            prop_assert_eq!(shared.dir_transmit_edges, expected_transitions_to_drive);
        }
    }

    #[test]
    fn data_dir_line_rejects_drive_marking_inner_release() {
        let state = Rc::new(RefCell::new(SharedState {
            data_state: LineState::Marking,
            ..SharedState::default()
        }));
        let data = SharedDataLine::drive_marking(Rc::clone(&state));
        let dir = SharedDirPin { state };

        let error = DataDirLine::new(data, dir).unwrap_err();
        assert_eq!(error, DataDirError::InnerLineMustReleaseHighZ);
    }
}
