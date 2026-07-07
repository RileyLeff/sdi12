//! STM32 SDI-12 adapter bring-up crate for Embassy STM32.
//!
//! STM32 families expose several possible SDI-12 implementation strategies:
//! USART-assisted 7E1/8N1 plus GPIO release, packed-UART over raw 8N1, or
//! timer/GPIO sampling. This crate is the opt-in family boundary for those
//! designs. It keeps target profiles and validation steps compile checked while
//! avoiding a false claim that every STM32 UART/GPIO combination is equivalent.

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

pub use sdi12_bitbang::GpioBus;
pub use sdi12_bus::line::{LevelMapping, SemanticLine, Timer};
use sdi12_bus::{
    BusEvent, Delay, DetectBreak, DetectIdle, DriveLine, Duration, ErrorType, Flush, FrameMode,
    LineState, MonotonicClock, ReadByte, ReleaseLine, SetFrameMode, WaitForEvent, WriteByte,
};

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

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Stm32GpioTxUsartRxBusError<TxError, RxError> {
    Tx(TxError),
    Rx(RxError),
}

/// Composite STM32 bus using a line-control TX half plus a USART RX tap.
///
/// DATA+DIR board support composes naturally by making `Tx` a `GpioBus` over
/// `DataDirLine`; the USART RX tap stays independent and continues to drain
/// local echo after TX. USART/DMA-oriented transmit paths should keep the same
/// release/receive seam instead of being forced through `SemanticLine`.
pub struct Stm32GpioTxUsartRxBus<Tx, Rx> {
    tx: Tx,
    rx: Rx,
    rx_needs_flush: bool,
}

impl<Tx, Rx> Stm32GpioTxUsartRxBus<Tx, Rx> {
    pub const fn new(tx: Tx, rx: Rx) -> Self {
        Self {
            tx,
            rx,
            rx_needs_flush: false,
        }
    }

    pub fn into_parts(self) -> (Tx, Rx) {
        (self.tx, self.rx)
    }

    pub const fn tx_ref(&self) -> &Tx {
        &self.tx
    }

    pub fn tx_mut(&mut self) -> &mut Tx {
        &mut self.tx
    }

    pub const fn rx_ref(&self) -> &Rx {
        &self.rx
    }

    pub fn rx_mut(&mut self) -> &mut Rx {
        &mut self.rx
    }

    pub const fn rx_needs_flush(&self) -> bool {
        self.rx_needs_flush
    }

    fn note_local_line_activity(&mut self) {
        self.rx_needs_flush = true;
    }

    pub fn prepare_rx_after_local_tx(
        &mut self,
    ) -> Result<(), Stm32GpioTxUsartRxBusError<Tx::Error, Rx::Error>>
    where
        Tx: ErrorType,
        Rx: Flush,
    {
        if self.rx_needs_flush {
            self.rx.flush().map_err(Stm32GpioTxUsartRxBusError::Rx)?;
            self.rx_needs_flush = false;
        }
        Ok(())
    }
}

impl<Tx, Rx> ErrorType for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: ErrorType,
    Rx: ErrorType,
{
    type Error = Stm32GpioTxUsartRxBusError<Tx::Error, Rx::Error>;
}

impl<Tx, Rx> SetFrameMode for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: SetFrameMode,
    Rx: SetFrameMode,
{
    fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
        self.rx
            .set_frame_mode(mode)
            .map_err(Stm32GpioTxUsartRxBusError::Rx)?;
        self.tx
            .set_frame_mode(mode)
            .map_err(Stm32GpioTxUsartRxBusError::Tx)
    }
}

impl<Tx, Rx> DriveLine for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: DriveLine,
    Rx: ErrorType,
{
    fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
        self.tx
            .drive_line(state)
            .map_err(Stm32GpioTxUsartRxBusError::Tx)?;
        self.note_local_line_activity();
        Ok(())
    }
}

impl<Tx, Rx> ReleaseLine for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: ReleaseLine,
    Rx: ErrorType,
{
    fn release_line(&mut self) -> Result<(), Self::Error> {
        self.tx
            .release_line()
            .map_err(Stm32GpioTxUsartRxBusError::Tx)?;
        self.note_local_line_activity();
        Ok(())
    }
}

impl<Tx, Rx> Delay for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: Delay,
    Rx: ErrorType,
{
    fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
        self.tx
            .delay(duration)
            .map_err(Stm32GpioTxUsartRxBusError::Tx)
    }
}

impl<Tx, Rx> WriteByte for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: WriteByte,
    Rx: ErrorType,
{
    fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
        self.tx
            .write_byte(byte)
            .map_err(Stm32GpioTxUsartRxBusError::Tx)?;
        self.note_local_line_activity();
        Ok(())
    }
}

impl<Tx, Rx> Flush for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: Flush,
    Rx: ErrorType,
{
    fn flush(&mut self) -> Result<(), Self::Error> {
        self.tx.flush().map_err(Stm32GpioTxUsartRxBusError::Tx)
    }
}

impl<Tx, Rx> MonotonicClock for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: MonotonicClock,
    Rx: ErrorType,
{
    fn now(&mut self) -> Result<Duration, Self::Error> {
        self.tx.now().map_err(Stm32GpioTxUsartRxBusError::Tx)
    }
}

impl<Tx, Rx> ReadByte for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: ErrorType,
    Rx: ReadByte + Flush,
{
    fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
        self.prepare_rx_after_local_tx()?;
        self.rx
            .read_byte(timeout)
            .map_err(Stm32GpioTxUsartRxBusError::Rx)
    }

    fn read_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
        self.prepare_rx_after_local_tx()?;
        self.rx
            .read_event(timeout)
            .map_err(Stm32GpioTxUsartRxBusError::Rx)
    }
}

impl<Tx, Rx> DetectBreak for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: DetectBreak,
    Rx: Flush,
{
    fn wait_for_break(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
        self.prepare_rx_after_local_tx()?;
        self.tx
            .wait_for_break(timeout)
            .map_err(Stm32GpioTxUsartRxBusError::Tx)
    }
}

impl<Tx, Rx> DetectIdle for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: DetectIdle,
    Rx: Flush,
{
    fn wait_for_idle(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
        self.prepare_rx_after_local_tx()?;
        self.tx
            .wait_for_idle(timeout)
            .map_err(Stm32GpioTxUsartRxBusError::Tx)
    }
}

impl<Tx, Rx> WaitForEvent for Stm32GpioTxUsartRxBus<Tx, Rx>
where
    Tx: ErrorType,
    Rx: WaitForEvent + Flush,
{
    fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
        self.prepare_rx_after_local_tx()?;
        self.rx
            .wait_for_event(timeout)
            .map_err(Stm32GpioTxUsartRxBusError::Rx)
    }
}

#[cfg(all(target_arch = "arm", feature = "embassy-stm32-gpio"))]
pub mod embassy_gpio {
    use core::convert::Infallible;

    use embassy_stm32::{
        Peri,
        gpio::{Flex, Level, Output, Pin, Pull, Speed},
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

    pub struct EmbassyStm32Line<'d> {
        pin: Flex<'d>,
        mapping: LevelMapping,
        active_level: Level,
        speed: Speed,
        release_mode: ReleaseMode,
    }

    impl<'d> EmbassyStm32Line<'d> {
        pub fn new(
            pin: Peri<'d, impl Pin>,
            mapping: LevelMapping,
            active_level: Level,
            speed: Speed,
            release_mode: ReleaseMode,
        ) -> Self {
            let mut line = Self {
                pin: Flex::new(pin),
                mapping,
                active_level,
                speed,
                release_mode,
            };
            let _ = line.release();
            line
        }

        pub fn input_release_active_high(
            pin: Peri<'d, impl Pin>,
            mapping: LevelMapping,
            speed: Speed,
        ) -> Self {
            Self::new(
                pin,
                mapping,
                Level::High,
                speed,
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

    impl SemanticLine for EmbassyStm32Line<'_> {
        type Error = Infallible;

        fn drive(&mut self, state: LineState) -> Result<(), Self::Error> {
            let level = self.output_level(self.mapping.level_for_state(state));
            self.pin.set_level(level);
            self.pin.set_as_output(self.speed);
            Ok(())
        }

        fn release(&mut self) -> Result<(), Self::Error> {
            match self.release_mode {
                ReleaseMode::Input { pull } => self.pin.set_as_input(pull),
                ReleaseMode::DriveMarking => {
                    let level = self.output_level(self.mapping.level_for_state(LineState::Marking));
                    self.pin.set_level(level);
                    self.pin.set_as_output(self.speed);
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

    pub type EmbassyStm32GpioBus<'d> = GpioBus<EmbassyStm32Line<'d>, EmbassyTimeTimer>;

    pub struct EmbassyStm32ActiveHighDir<'d> {
        pin: Output<'d>,
    }

    impl<'d> EmbassyStm32ActiveHighDir<'d> {
        pub fn new(pin: Peri<'d, impl Pin>, speed: Speed) -> Self {
            Self {
                pin: Output::new(pin, Level::Low, speed),
            }
        }

        pub fn into_inner(self) -> Output<'d> {
            self.pin
        }
    }

    impl DirectionPin for EmbassyStm32ActiveHighDir<'_> {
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

    pub type EmbassyStm32DataDirLine<'d> =
        DataDirLine<EmbassyStm32Line<'d>, EmbassyStm32ActiveHighDir<'d>>;
    pub type EmbassyStm32PhyGpioBus<'d> = GpioBus<EmbassyStm32DataDirLine<'d>, EmbassyTimeTimer>;

    pub fn gpio_bitbang_bus<'d>(
        pin: Peri<'d, impl Pin>,
        mapping: LevelMapping,
        active_level: Level,
        speed: Speed,
        release_mode: ReleaseMode,
    ) -> EmbassyStm32GpioBus<'d> {
        GpioBus::with_timer(
            EmbassyStm32Line::new(pin, mapping, active_level, speed, release_mode),
            EmbassyTimeTimer,
        )
    }

    pub fn phy_data_dir_bus<'d>(
        data_pin: Peri<'d, impl Pin>,
        dir_pin: Peri<'d, impl Pin>,
        speed: Speed,
    ) -> Result<EmbassyStm32PhyGpioBus<'d>, DataDirError<Infallible, Infallible>> {
        let data = EmbassyStm32Line::input_release_active_high(
            data_pin,
            LevelMapping::ACTIVE_HIGH_SPACING,
            speed,
        );
        let dir = EmbassyStm32ActiveHighDir::new(dir_pin, speed);
        let line = DataDirLine::new(data, dir)?;
        Ok(GpioBus::with_timer(line, EmbassyTimeTimer))
    }

    fn embassy_duration(duration: Duration) -> embassy_time::Duration {
        embassy_time::Duration::from_micros(duration.as_micros())
    }
}

#[cfg(all(target_arch = "arm", feature = "embassy-stm32-usart"))]
pub mod embassy_usart {
    use super::Stm32UsartFrameMode;
    use embassy_stm32::{
        mode::Blocking,
        usart::{Config, ConfigError, DataBits, Error as UsartError, Parity, StopBits, UartRx},
    };
    use sdi12_bus::{
        BusEvent, Delay, Duration, ErrorType, Flush, FrameMode, MonotonicClock, ReadByte,
        ReleaseLine, SetFrameMode, WaitForEvent, byte_completion_timeout, line::Timer,
    };

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum EmbassyStm32UsartRxBusError {
        Config(ConfigError),
        Rx(UsartError),
    }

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

    pub const fn hardware_frame_mode(mode: FrameMode) -> Stm32UsartFrameMode {
        match mode {
            FrameMode::Ascii7E1 => Stm32UsartFrameMode::Ascii7E1,
            FrameMode::PackedAscii7E1Over8N1 | FrameMode::Binary8N1 => {
                Stm32UsartFrameMode::Binary8N1
            }
        }
    }

    pub fn config_for_bus_frame_mode(mode: FrameMode) -> Config {
        config_for_frame_mode(hardware_frame_mode(mode))
    }

    pub const fn usart_fifo_read_timeout(timeout: Duration) -> Duration {
        byte_completion_timeout(timeout)
    }

    pub struct EmbassyStm32UsartRxBus<'d, T> {
        uart: UartRx<'d, Blocking>,
        timer: T,
        mode: FrameMode,
        poll_interval: Duration,
    }

    impl<'d, T> EmbassyStm32UsartRxBus<'d, T> {
        pub fn new(uart: UartRx<'d, Blocking>, timer: T) -> Self {
            Self {
                uart,
                timer,
                mode: FrameMode::Ascii7E1,
                poll_interval: Duration::from_micros(sdi12_bus::BIT_TIME_US / 16),
            }
        }

        pub fn into_parts(self) -> (UartRx<'d, Blocking>, T) {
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

        fn clear_rx_state(&mut self) -> Result<(), EmbassyStm32UsartRxBusError> {
            const DRAIN_ITERATIONS: usize = 32;

            for _ in 0..DRAIN_ITERATIONS {
                match embedded_hal_nb::serial::Read::read(&mut self.uart) {
                    Ok(_) => {}
                    Err(nb::Error::WouldBlock) => break,
                    Err(nb::Error::Other(_)) => {}
                }
            }
            Ok(())
        }

        fn rx_error_event(error: UsartError) -> BusEvent {
            match error {
                UsartError::Parity => BusEvent::ParityError,
                UsartError::Framing
                | UsartError::Noise
                | UsartError::Overrun
                | UsartError::BufferTooLong => BusEvent::FramingError,
                _ => BusEvent::FramingError,
            }
        }
    }

    impl<T> ErrorType for EmbassyStm32UsartRxBus<'_, T> {
        type Error = EmbassyStm32UsartRxBusError;
    }

    impl<T> SetFrameMode for EmbassyStm32UsartRxBus<'_, T> {
        fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
            if self.mode == mode {
                return Ok(());
            }
            self.uart
                .set_config(&config_for_bus_frame_mode(mode))
                .map_err(EmbassyStm32UsartRxBusError::Config)?;
            self.mode = mode;
            Ok(())
        }
    }

    impl<T> ReleaseLine for EmbassyStm32UsartRxBus<'_, T> {
        fn release_line(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    impl<T> Delay for EmbassyStm32UsartRxBus<'_, T>
    where
        T: Timer,
    {
        fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
            self.timer.delay(duration);
            Ok(())
        }
    }

    impl<T> MonotonicClock for EmbassyStm32UsartRxBus<'_, T>
    where
        T: Timer,
    {
        fn now(&mut self) -> Result<Duration, Self::Error> {
            Ok(self.timer.now())
        }
    }

    impl<T> ReadByte for EmbassyStm32UsartRxBus<'_, T>
    where
        T: Timer,
    {
        fn read_byte(&mut self, timeout: Duration) -> Result<Option<u8>, Self::Error> {
            let deadline = self
                .timer
                .now()
                .saturating_add(usart_fifo_read_timeout(timeout));

            loop {
                match embedded_hal_nb::serial::Read::read(&mut self.uart) {
                    Ok(byte) => return Ok(Some(byte)),
                    Err(nb::Error::WouldBlock) => {}
                    Err(nb::Error::Other(error)) => {
                        return Err(EmbassyStm32UsartRxBusError::Rx(error));
                    }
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
                .saturating_add(usart_fifo_read_timeout(timeout));

            loop {
                match embedded_hal_nb::serial::Read::read(&mut self.uart) {
                    Ok(byte) => return Ok(BusEvent::Byte(byte)),
                    Err(nb::Error::WouldBlock) => {}
                    Err(nb::Error::Other(error)) => return Ok(Self::rx_error_event(error)),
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

    impl<T> Flush for EmbassyStm32UsartRxBus<'_, T> {
        fn flush(&mut self) -> Result<(), Self::Error> {
            self.clear_rx_state()
        }
    }

    impl<T> WaitForEvent for EmbassyStm32UsartRxBus<'_, T>
    where
        T: Timer,
    {
        fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            self.read_event(timeout)
        }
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

    pub const fn nucleo_h7s3l8_gpio_recorder(data_pin: &'static str, timer: &'static str) -> Self {
        Self::new(
            Stm32Board::NucleoH7s3l8,
            Stm32Backend::TimerGpioBitbang { timer },
            data_pin,
            Role::Recorder,
        )
    }

    pub const fn nucleo_h7s3l8_gpio_sensor(data_pin: &'static str, timer: &'static str) -> Self {
        Self::new(
            Stm32Board::NucleoH7s3l8,
            Stm32Backend::TimerGpioBitbang { timer },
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

    pub const fn evidence_capabilities(self) -> sdi12_bus::BusProvenance {
        match self.backend {
            Stm32Backend::UsartGpioTimer { .. } => sdi12_bus::BusProvenance::new(
                sdi12_bus::TxTimingProvenance::SoftwareTimed,
                sdi12_bus::RxTimingProvenance::PeripheralByte,
                sdi12_bus::DetectionProvenance::SoftwareMeasured,
                sdi12_bus::DetectionProvenance::SoftwareMeasured,
                sdi12_bus::ReleaseProvenance::HighImpedance,
                sdi12_bus::EchoProvenance::Drained,
            ),
            Stm32Backend::PackedUartGpioTimer { .. } => {
                sdi12_bus::BusProvenance::byte_stream(sdi12_bus::EchoProvenance::Unknown)
            }
            Stm32Backend::TimerGpioBitbang { .. } => sdi12_bitbang::GPIO_INPUT_RELEASE_PROVENANCE,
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
    "target-check Embassy STM32 USART config for SDI-12 ASCII 7E1 and binary 8N1",
    "confirm selected USART RX tap supports 1200-baud 7E1 and 8N1 byte receive",
    "verify local GPIO-TX echo is drained from the USART RX tap before receive windows",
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
        let profile = Stm32Profile::nucleo_h7s3l8_sensor(
            "USART1",
            "PB14 line control / PA10 USART1_RX tap",
            "TIM2",
        )
        .evidence_profile(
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
        assert_eq!(
            profile.data_pin,
            Some("PB14 line control / PA10 USART1_RX tap")
        );
        assert_eq!(profile.interface_circuit, Some("bench interface rev A"));
        assert_eq!(
            profile.capabilities.tx_timing,
            sdi12_bus::TxTimingProvenance::SoftwareTimed
        );
        assert_eq!(
            profile.capabilities.rx_timing,
            sdi12_bus::RxTimingProvenance::PeripheralByte
        );
        assert_eq!(
            profile.capabilities.break_detection,
            sdi12_bus::DetectionProvenance::SoftwareMeasured
        );
        assert_eq!(
            profile.capabilities.release_behavior,
            sdi12_bus::ReleaseProvenance::HighImpedance
        );
        assert_eq!(
            profile.capabilities.echo_handling,
            sdi12_bus::EchoProvenance::Drained
        );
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
            packed.capabilities,
            sdi12_bus::BusProvenance::byte_stream(sdi12_bus::EchoProvenance::Unknown)
        );
        assert_eq!(
            bitbang.backend_detail,
            Some(sdi12_bringup::evidence::BackendDetail::Stm32TimerGpioBitbang { timer: "TIM4" },)
        );
        assert_eq!(
            bitbang.capabilities,
            sdi12_bitbang::GPIO_INPUT_RELEASE_PROVENANCE
        );
    }

    #[test]
    fn stm32_gpio_profile_constructors_use_timer_bitbang_backend() {
        let recorder = Stm32Profile::nucleo_h7s3l8_gpio_recorder("PB14", "Embassy time TIM2")
            .evidence_profile(
                "nucleo gpio recorder",
                "bench interface rev A",
                Counterpart::KnownGoodSensor("bench sensor"),
            );
        let sensor = Stm32Profile::nucleo_h7s3l8_gpio_sensor("PB14", "Embassy time TIM2")
            .evidence_profile(
                "nucleo gpio sensor",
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
                sdi12_bringup::evidence::BackendDetail::Stm32TimerGpioBitbang {
                    timer: "Embassy time TIM2",
                }
            )
        );
        assert_eq!(sensor.data_pin, Some("PB14"));
    }

    #[test]
    fn stm32_profiles_create_recorder_and_demo_sensor_hil_cases() {
        let address = Address::zero();
        let recorder = Stm32Profile::nucleo_h7s3l8_recorder(
            "USART1",
            "PB14 line control / PA10 USART1_RX tap",
            "TIM2",
        )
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
        let sensor = Stm32Profile::nucleo_h7s3l8_sensor(
            "USART1",
            "PB14 line control / PA10 USART1_RX tap",
            "TIM2",
        )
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

#[cfg(test)]
mod composition_tests {
    use super::*;
    use heapless::Vec;

    #[derive(Debug, Clone, Copy, Eq, PartialEq)]
    enum FakeError {
        Failed,
    }

    #[derive(Debug, Clone, Copy, Eq, PartialEq)]
    enum TxOp {
        SetFrameMode(FrameMode),
        Drive(LineState),
        Release,
        Delay(u64),
        Write(u8),
        Flush,
        WaitBreak(u64),
        WaitIdle(u64),
    }

    struct FakeTx {
        mode: FrameMode,
        ops: Vec<TxOp, 16>,
        now: Duration,
        break_result: Option<Duration>,
        idle_result: Option<Duration>,
    }

    impl FakeTx {
        fn new() -> Self {
            Self {
                mode: FrameMode::Ascii7E1,
                ops: Vec::new(),
                now: Duration::zero(),
                break_result: Some(Duration::from_millis(12)),
                idle_result: Some(Duration::from_millis(87)),
            }
        }
    }

    impl ErrorType for FakeTx {
        type Error = FakeError;
    }

    impl SetFrameMode for FakeTx {
        fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
            self.mode = mode;
            self.ops
                .push(TxOp::SetFrameMode(mode))
                .map_err(|_| FakeError::Failed)
        }
    }

    impl DriveLine for FakeTx {
        fn drive_line(&mut self, state: LineState) -> Result<(), Self::Error> {
            self.ops
                .push(TxOp::Drive(state))
                .map_err(|_| FakeError::Failed)
        }
    }

    impl ReleaseLine for FakeTx {
        fn release_line(&mut self) -> Result<(), Self::Error> {
            self.ops.push(TxOp::Release).map_err(|_| FakeError::Failed)
        }
    }

    impl Delay for FakeTx {
        fn delay(&mut self, duration: Duration) -> Result<(), Self::Error> {
            self.now = self.now.saturating_add(duration);
            self.ops
                .push(TxOp::Delay(duration.as_micros()))
                .map_err(|_| FakeError::Failed)
        }
    }

    impl WriteByte for FakeTx {
        fn write_byte(&mut self, byte: u8) -> Result<(), Self::Error> {
            self.ops
                .push(TxOp::Write(byte))
                .map_err(|_| FakeError::Failed)
        }
    }

    impl Flush for FakeTx {
        fn flush(&mut self) -> Result<(), Self::Error> {
            self.ops.push(TxOp::Flush).map_err(|_| FakeError::Failed)
        }
    }

    impl MonotonicClock for FakeTx {
        fn now(&mut self) -> Result<Duration, Self::Error> {
            Ok(self.now)
        }
    }

    impl DetectBreak for FakeTx {
        fn wait_for_break(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
            self.ops
                .push(TxOp::WaitBreak(timeout.as_micros()))
                .map_err(|_| FakeError::Failed)?;
            Ok(self.break_result)
        }
    }

    impl DetectIdle for FakeTx {
        fn wait_for_idle(&mut self, timeout: Duration) -> Result<Option<Duration>, Self::Error> {
            self.ops
                .push(TxOp::WaitIdle(timeout.as_micros()))
                .map_err(|_| FakeError::Failed)?;
            Ok(self.idle_result)
        }
    }

    struct FakeRx {
        mode: FrameMode,
        flushes: u8,
        event: BusEvent,
        byte: Option<u8>,
    }

    impl FakeRx {
        fn new() -> Self {
            Self {
                mode: FrameMode::Ascii7E1,
                flushes: 0,
                event: BusEvent::Byte(b'0'),
                byte: Some(b'1'),
            }
        }
    }

    impl ErrorType for FakeRx {
        type Error = FakeError;
    }

    impl SetFrameMode for FakeRx {
        fn set_frame_mode(&mut self, mode: FrameMode) -> Result<(), Self::Error> {
            self.mode = mode;
            Ok(())
        }
    }

    impl ReadByte for FakeRx {
        fn read_byte(&mut self, _timeout: Duration) -> Result<Option<u8>, Self::Error> {
            Ok(self.byte.take())
        }

        fn read_event(&mut self, _timeout: Duration) -> Result<BusEvent, Self::Error> {
            Ok(self.event)
        }
    }

    impl Flush for FakeRx {
        fn flush(&mut self) -> Result<(), Self::Error> {
            self.flushes = self.flushes.saturating_add(1);
            Ok(())
        }
    }

    impl WaitForEvent for FakeRx {
        fn wait_for_event(&mut self, timeout: Duration) -> Result<BusEvent, Self::Error> {
            self.read_event(timeout)
        }
    }

    #[test]
    fn set_frame_mode_updates_gpio_tx_and_usart_rx() {
        let mut bus = Stm32GpioTxUsartRxBus::new(FakeTx::new(), FakeRx::new());

        bus.set_frame_mode(FrameMode::Binary8N1).unwrap();

        assert_eq!(bus.tx_ref().mode, FrameMode::Binary8N1);
        assert_eq!(bus.rx_ref().mode, FrameMode::Binary8N1);
        assert_eq!(
            bus.tx_ref().ops.as_slice(),
            &[TxOp::SetFrameMode(FrameMode::Binary8N1)]
        );
    }

    #[test]
    fn read_event_drains_local_gpio_echo_once() {
        let mut bus = Stm32GpioTxUsartRxBus::new(FakeTx::new(), FakeRx::new());

        bus.write_byte(b'?').unwrap();
        assert!(bus.rx_needs_flush());

        assert_eq!(
            bus.read_event(Duration::from_millis(15)).unwrap(),
            BusEvent::Byte(b'0')
        );
        assert!(!bus.rx_needs_flush());
        assert_eq!(bus.rx_ref().flushes, 1);

        assert_eq!(
            bus.read_event(Duration::from_millis(15)).unwrap(),
            BusEvent::Byte(b'0')
        );
        assert_eq!(bus.rx_ref().flushes, 1);
    }

    #[test]
    fn break_detection_drains_pending_echo_then_uses_gpio_tx_half() {
        let mut bus = Stm32GpioTxUsartRxBus::new(FakeTx::new(), FakeRx::new());

        bus.drive_line(LineState::Spacing).unwrap();
        bus.delay(Duration::from_millis(12)).unwrap();
        assert_eq!(
            bus.wait_for_break(Duration::from_millis(100)).unwrap(),
            Some(Duration::from_millis(12))
        );

        assert_eq!(bus.rx_ref().flushes, 1);
        assert_eq!(
            bus.tx_ref().ops.as_slice(),
            &[
                TxOp::Drive(LineState::Spacing),
                TxOp::Delay(12_000),
                TxOp::WaitBreak(100_000),
            ]
        );
    }
}
