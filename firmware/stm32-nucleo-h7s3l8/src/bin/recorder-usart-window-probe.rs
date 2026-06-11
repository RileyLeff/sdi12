#![cfg_attr(all(target_arch = "arm", feature = "h7s3l8"), no_std)]
#![cfg_attr(all(target_arch = "arm", feature = "h7s3l8"), no_main)]

#[cfg(all(target_arch = "arm", feature = "h7s3l8"))]
mod firmware {
    use defmt_rtt as _;
    use panic_probe as _;

    use defmt::{error, info};
    use embassy_executor::Spawner;
    use embassy_stm32::{
        gpio::{Level, Pull, Speed},
        usart::UartRx,
    };
    use embassy_time::Timer;
    use heapless::Vec;
    use sdi12_adapter_embassy_stm32::{
        LevelMapping, Stm32GpioTxUsartRxBus,
        embassy_gpio::{EmbassyTimeTimer, ReleaseMode, gpio_bitbang_bus},
        embassy_usart::{self, EmbassyStm32UsartRxBus},
    };
    use sdi12_bus::{
        BlockingBus, BusEvent, Duration as BusDuration, FrameMode, MonotonicClock, ReadByte,
    };

    const GPIO_TX_PIN: &str = "PB14";
    const USART_RX_PIN: &str = "PA10";
    const CAPTURE_EVENTS: usize = 64;
    const CAPTURE_WINDOW: BusDuration = BusDuration::from_micros(150_000);
    const EVENT_READ_TIMEOUT: BusDuration = BusDuration::from_micros(1_000);

    #[derive(Clone, Copy)]
    struct EventSample {
        at: BusDuration,
        event: BusEvent,
    }

    #[embassy_executor::main]
    async fn main(_spawner: Spawner) {
        let p = embassy_stm32::init(Default::default());
        let tx = gpio_bitbang_bus(
            p.PB14,
            LevelMapping::ACTIVE_HIGH_SPACING,
            Level::High,
            Speed::Low,
            ReleaseMode::Input { pull: Pull::None },
        );
        let uart_rx =
            UartRx::new_blocking(p.USART1, p.PA10, embassy_usart::ascii_7e1_config()).unwrap();
        let rx = EmbassyStm32UsartRxBus::new(uart_rx, EmbassyTimeTimer);
        let mut bus = Stm32GpioTxUsartRxBus::new(tx, rx);
        let mut samples = Vec::<EventSample, CAPTURE_EVENTS>::new();
        let mut round = 0u32;

        info!(
            "STM32 USART window probe: tx={=str} rx={=str} command=?!",
            GPIO_TX_PIN, USART_RX_PIN
        );
        info!(
            "uses real GPIO-TX/USART-RX bus: break + mark + ?! + release, then silent USART event capture"
        );

        loop {
            round = round.wrapping_add(1);
            Timer::after_secs(5).await;
            samples.clear();
            match run_probe_round(&mut bus, &mut samples) {
                Ok((command_stop, timeouts)) => {
                    info!(
                        "probe round {}: command_stop={}us captured={} timeouts={}",
                        round,
                        command_stop.as_micros(),
                        samples.len(),
                        timeouts
                    );
                    for (index, sample) in samples.iter().enumerate() {
                        log_event(index, *sample);
                    }
                }
                Err(_error) => error!("probe round {} failed", round),
            }
        }
    }

    fn run_probe_round<B, const N: usize>(
        bus: &mut B,
        samples: &mut Vec<EventSample, N>,
    ) -> Result<(BusDuration, u32), B::Error>
    where
        B: BlockingBus + MonotonicClock,
    {
        bus.send_break()?;
        bus.mark_before_command()?;
        bus.write_all(FrameMode::Ascii7E1, b"?!")?;
        bus.release_line()?;

        let command_stop = bus.now()?;
        let capture_end = command_stop.saturating_add(CAPTURE_WINDOW);
        let mut timeouts = 0u32;
        loop {
            let now = bus.now()?;
            if now >= capture_end || samples.is_full() {
                break;
            }
            let timeout = min_duration(EVENT_READ_TIMEOUT, capture_end.saturating_sub(now));
            let event = ReadByte::read_event(bus, timeout)?;
            let event_time = bus.now()?.saturating_sub(command_stop);
            match event {
                BusEvent::Timeout => timeouts = timeouts.saturating_add(1),
                _ => {
                    let _ = samples.push(EventSample {
                        at: event_time,
                        event,
                    });
                }
            }
        }

        Ok((command_stop, timeouts))
    }

    fn min_duration(left: BusDuration, right: BusDuration) -> BusDuration {
        if left <= right { left } else { right }
    }

    fn log_event(index: usize, sample: EventSample) {
        match sample.event {
            BusEvent::Byte(byte) => info!(
                "event {} at +{}us: byte 0x{=u8:02x}",
                index,
                sample.at.as_micros(),
                byte
            ),
            BusEvent::ParityError => {
                info!(
                    "event {} at +{}us: parity error",
                    index,
                    sample.at.as_micros()
                )
            }
            BusEvent::FramingError => info!(
                "event {} at +{}us: framing error",
                index,
                sample.at.as_micros()
            ),
            BusEvent::BusContention => info!(
                "event {} at +{}us: bus contention",
                index,
                sample.at.as_micros()
            ),
            BusEvent::Break(duration) => info!(
                "event {} at +{}us: break {}us",
                index,
                sample.at.as_micros(),
                duration.as_micros()
            ),
            BusEvent::Idle(duration) => info!(
                "event {} at +{}us: idle {}us",
                index,
                sample.at.as_micros(),
                duration.as_micros()
            ),
            BusEvent::Timeout => {}
        }
    }
}

#[cfg(not(all(target_arch = "arm", feature = "h7s3l8")))]
fn main() {
    println!(
        "Build this example for STM32 NUCLEO-H7S3L8 with \
         --target thumbv7em-none-eabihf --features h7s3l8"
    );
}
