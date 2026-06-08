#![cfg_attr(
    all(
        target_arch = "arm",
        any(feature = "firmware-rp2040-sensor", feature = "firmware-rp235x-sensor")
    ),
    no_std
)]
#![cfg_attr(
    all(
        target_arch = "arm",
        any(feature = "firmware-rp2040-sensor", feature = "firmware-rp235x-sensor")
    ),
    no_main
)]

#[cfg(all(
    target_arch = "arm",
    any(feature = "firmware-rp2040-sensor", feature = "firmware-rp235x-sensor")
))]
mod firmware {
    use defmt_rtt as _;
    use panic_probe as _;

    use defmt::{error, info, warn};
    use embassy_executor::Spawner;
    use embassy_rp::{
        bind_interrupts, peripherals,
        pio::{InterruptHandler, Pio},
    };
    use embassy_time::Timer;
    use heapless::String;
    use sdi12_adapter_embassy_rp::pio_programs::{
        PioTimingPlan,
        embassy::{AsyncRpPioResponderBus, load_compact_responder_programs},
    };
    use sdi12_bringup::{BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY, BringupDemoSensor};
    use sdi12_core::Address;
    use sdi12_sensor::{AsyncResponder, ResponseAction, ServeOutcome};

    bind_interrupts!(struct Irqs {
        PIO0_IRQ_0 => InterruptHandler<peripherals::PIO0>;
    });

    const SYSTEM_CLOCK_HZ: u32 = 125_000_000;
    const SDI12_DATA_PIN: &str = "GP16";
    const COMMAND_BUFFER_BYTES: usize = 16;
    const ASCII_RESPONSE_BYTES: usize = 128;
    const BINARY_RESPONSE_BYTES: usize = 128;

    #[embassy_executor::main]
    async fn main(_spawner: Spawner) {
        let p = embassy_rp::init(Default::default());
        let mut pio = Pio::new(p.PIO0, Irqs);
        let timing = PioTimingPlan::new(SYSTEM_CLOCK_HZ);
        let programs = load_compact_responder_programs(&mut pio.common);
        let data_pin = pio.common.make_pio_pin(p.PIN_16);
        let mut bus = AsyncRpPioResponderBus::new(
            pio.sm0,
            pio.sm1,
            pio.sm2,
            pio.sm3,
            data_pin,
            pio.irq_flags,
            pio.irq0,
            programs,
            timing,
        );
        let address = Address::zero();
        let sensor = BringupDemoSensor::new(address);
        let mut responder = AsyncResponder::new(sensor);
        let mut command_sequence = String::<BRINGUP_DEMO_SENSOR_COMMAND_SEQUENCE_CAPACITY>::new();

        if BringupDemoSensor::new(address)
            .write_command_sequence(&mut command_sequence)
            .is_ok()
        {
            info!(
                "SDI-12 demo sensor command sequence: {=str}",
                command_sequence.as_str()
            );
        } else {
            warn!("SDI-12 demo sensor command sequence did not fit log buffer");
        }

        info!(
            "starting RP2040 SDI-12 demo sensor on {=str} with PIO0 SM0/SM1/SM2/SM3",
            SDI12_DATA_PIN
        );

        loop {
            match responder
                .serve_one::<_, COMMAND_BUFFER_BYTES, ASCII_RESPONSE_BYTES, BINARY_RESPONSE_BYTES>(
                    &mut bus,
                )
                .await
            {
                Ok(outcome) => {
                    let responded = log_outcome("break command", outcome);
                    if responded {
                        log_no_break_followup(&mut responder, &mut bus).await;
                    }
                }
                Err(_error) => {
                    error!("sensor serve failed; correlate the last log with scope capture");
                }
            }
            Timer::after_millis(1).await;
        }
    }

    async fn log_no_break_followup<
        PIO,
        const TX_SM: usize,
        const RX_SM: usize,
        const LINE_SM: usize,
        const DETECT_SM: usize,
    >(
        responder: &mut AsyncResponder<BringupDemoSensor>,
        bus: &mut AsyncRpPioResponderBus<'_, PIO, TX_SM, RX_SM, LINE_SM, DETECT_SM>,
    ) where
        PIO: embassy_rp::pio::Instance,
    {
        match responder
            .serve_one_without_break::<
                _,
                COMMAND_BUFFER_BYTES,
                ASCII_RESPONSE_BYTES,
                BINARY_RESPONSE_BYTES,
            >(bus)
            .await
        {
            Ok(ServeOutcome::NoCommand) => {}
            Ok(outcome) => {
                log_outcome("no-break command", outcome);
            }
            Err(_error) => {
                error!("sensor no-break serve failed; correlate with scope capture");
            }
        }
    }

    fn log_outcome(prefix: &'static str, outcome: ServeOutcome) -> bool {
        match outcome {
            ServeOutcome::NoBreak => {
                info!("{=str}: no break detected", prefix);
                false
            }
            ServeOutcome::IgnoredBreak { duration } => {
                info!(
                    "{=str}: ignored short break {} us",
                    prefix,
                    duration.as_micros()
                );
                false
            }
            ServeOutcome::MissingMark {
                duration: Some(duration),
            } => {
                info!(
                    "{=str}: missing mark, saw {} us",
                    prefix,
                    duration.as_micros()
                );
                false
            }
            ServeOutcome::MissingMark { duration: None } => {
                info!("{=str}: missing mark", prefix);
                false
            }
            ServeOutcome::NoCommand => {
                info!("{=str}: no command", prefix);
                false
            }
            ServeOutcome::CommandTimeout => {
                info!("{=str}: command timeout", prefix);
                false
            }
            ServeOutcome::InvalidCommand(_error) => {
                info!("{=str}: invalid command", prefix);
                false
            }
            ServeOutcome::IgnoredCommand => {
                info!("{=str}: ignored command", prefix);
                false
            }
            ServeOutcome::AddressChangeQuiet { until } => {
                info!(
                    "{=str}: address-change quiet until {} us",
                    prefix,
                    until.as_micros()
                );
                false
            }
            ServeOutcome::LowPowerIdle { duration } => {
                info!("{=str}: low-power idle {} us", prefix, duration.as_micros());
                false
            }
            ServeOutcome::Responded { action } => {
                log_response_action(prefix, action);
                true
            }
        }
    }

    fn log_response_action(prefix: &'static str, action: ResponseAction) {
        match action {
            ResponseAction::Ignored => info!("{=str}: no response for command", prefix),
            ResponseAction::Responded => info!("{=str}: responded", prefix),
            ResponseAction::MeasurementStarted {
                service_request_required,
            } => {
                info!(
                    "{=str}: measurement started, service_request_required={}",
                    prefix, service_request_required
                );
            }
            ResponseAction::AddressChanged { quiet_period } => {
                if let Some(period) = quiet_period {
                    info!(
                        "{=str}: address changed, quiet period {} us",
                        prefix,
                        period.as_micros()
                    );
                } else {
                    info!("{=str}: address changed", prefix);
                }
            }
        }
    }
}

#[cfg(not(all(
    target_arch = "arm",
    any(feature = "firmware-rp2040-sensor", feature = "firmware-rp235x-sensor")
)))]
fn main() {
    println!(
        "Build this example for RP2040/RP235x with \
         --target thumbv6m-none-eabi --features firmware-rp2040-sensor or \
         --target thumbv8m.main-none-eabihf --features firmware-rp235x-sensor"
    );
}
