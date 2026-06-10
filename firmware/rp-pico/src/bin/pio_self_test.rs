#![cfg_attr(
    all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")),
    no_std
)]
#![cfg_attr(
    all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")),
    no_main
)]

#[cfg(all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x")))]
mod firmware {
    use defmt::{info, warn};
    use defmt_rtt as _;
    use embassy_executor::Spawner;
    use embassy_rp::{
        bind_interrupts,
        gpio::Level,
        peripherals,
        pio::{Direction as PioDirection, Instance, InterruptHandler, Pin, Pio, StateMachine},
    };
    use embassy_time::{Duration as EmbassyDuration, Instant, Timer, with_timeout};
    use panic_probe as _;
    use sdi12_adapter_embassy_rp::{
        pio_programs::{
            LINE_CONTROL_DONE_IRQ, PioTimingPlan, decode_ascii_frame_bits,
            embassy::{
                line_control_config, load_compact_responder_programs, run_detector_config,
                rx_serial_with_stop_config, tx_serial_config,
            },
            encode_ascii_data_bits, line_control_loop_count, line_run_detector_loop_count,
        },
        usb_supervision,
    };

    bind_interrupts!(struct Irqs {
        PIO0_IRQ_0 => InterruptHandler<peripherals::PIO0>;
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const DATA_PIN: &str = "GP16";
    const ASCII_PATTERN: &[u8] = b"0\r\nI!";
    const SERIAL_READ_TIMEOUT_MS: u64 = 30;
    const DETECTOR_DRIVE_MS: u64 = 30;
    const DETECTOR_TIMEOUT_MS: u64 = 24;
    #[cfg(all(feature = "rp2040", not(feature = "rp235x")))]
    const RP_CHIP: &str = "RP2040";
    #[cfg(all(feature = "rp235x", not(feature = "rp2040")))]
    const RP_CHIP: &str = "RP235x";
    #[cfg(all(feature = "rp2040", feature = "rp235x"))]
    const RP_CHIP: &str = "RP";

    #[embassy_executor::main]
    async fn main(spawner: Spawner) {
        let p = embassy_rp::init(Default::default());
        let usb_supervision_started = usb_supervision::spawn_text_supervision(
            &spawner,
            p.USB,
            "SDI-12 Pico PIO self-test",
            "sdi12-pico-pio-self-test",
            Irqs,
        );

        let system_clock_hz = embassy_rp::clocks::clk_sys_freq();
        let mut pio = Pio::new(p.PIO0, Irqs);
        let timing = PioTimingPlan::new(system_clock_hz);
        let programs = load_compact_responder_programs(&mut pio.common);
        let data_pin = pio.common.make_pio_pin(p.PIN_16);

        if usb_supervision_started {
            info!("waiting for USB CDC host before starting PIO self-test");
            usb_supervision::wait_host().await;
        } else {
            warn!("PIO self-test USB supervision task spawn failed");
        }

        log(format_args!(
            "PIO self-test booted chip={RP_CHIP} pin={DATA_PIN} clk_sys_hz={system_clock_hz}"
        ));

        let tx_config = tx_serial_config(&programs.tx_serial, &data_pin, timing);
        let rx_config =
            rx_serial_with_stop_config(&programs.rx_serial_with_stop, &data_pin, timing);
        let line_config = line_control_config(&programs.line_control, &data_pin, timing);
        let detector_config =
            run_detector_config(&programs.compact_spacing_run_detector, &data_pin, timing);
        let marking_detector_config =
            run_detector_config(&programs.compact_marking_run_detector, &data_pin, timing);

        let mut tx = pio.sm0;
        let mut rx = pio.sm1;
        let mut line = pio.sm2;
        let mut detector = pio.sm3;
        let mut irq_flags = pio.irq_flags;
        let mut event_irq = pio.irq0;

        loop {
            run_serial_loopback(&mut tx, &mut rx, &data_pin, &tx_config, &rx_config).await;
            run_spacing_detector(
                &mut line,
                &mut detector,
                &data_pin,
                &line_config,
                &detector_config,
                &mut irq_flags,
                &mut event_irq,
            )
            .await;
            run_marking_detector(
                &mut line,
                &mut detector,
                &data_pin,
                &marking_detector_config,
                &mut irq_flags,
                &mut event_irq,
            )
            .await;
            Timer::after_secs(2).await;
        }
    }

    async fn run_serial_loopback<'d, PIO: Instance, const TX_SM: usize, const RX_SM: usize>(
        tx: &mut StateMachine<'d, PIO, TX_SM>,
        rx: &mut StateMachine<'d, PIO, RX_SM>,
        data_pin: &Pin<'d, PIO>,
        tx_config: &embassy_rp::pio::Config<'d, PIO>,
        rx_config: &embassy_rp::pio::Config<'d, PIO>,
    ) {
        tx.set_enable(false);
        rx.set_enable(false);
        tx.set_config(tx_config);
        rx.set_config(rx_config);
        tx.clear_fifos();
        rx.clear_fifos();
        rx.restart();
        tx.restart();
        rx.clkdiv_restart();
        tx.clkdiv_restart();
        rx.set_pin_dirs(PioDirection::In, &[data_pin]);
        tx.set_pins(Level::Low, &[data_pin]);
        tx.set_pin_dirs(PioDirection::Out, &[data_pin]);
        rx.set_enable(true);
        tx.set_enable(true);

        log(format_args!("serial loopback start pattern=0<CR><LF>I!"));
        let mut matched = 0u8;
        for expected in ASCII_PATTERN {
            let encoded = match encode_ascii_data_bits(*expected) {
                Ok(value) => value,
                Err(_) => {
                    log(format_args!(
                        "serial loopback encode error byte=0x{expected:02x}"
                    ));
                    continue;
                }
            };
            tx.tx().wait_push(u32::from(encoded)).await;
            match with_timeout(
                EmbassyDuration::from_millis(SERIAL_READ_TIMEOUT_MS),
                rx.rx().wait_pull(),
            )
            .await
            {
                Ok(word) => match decode_ascii_frame_bits(word as u16) {
                    Ok(decoded) if decoded == *expected => {
                        matched = matched.saturating_add(1);
                        log(format_args!(
                            "serial loopback byte ok raw=0x{word:08x} decoded=0x{decoded:02x}"
                        ));
                    }
                    Ok(decoded) => log(format_args!(
                        "serial loopback byte mismatch raw=0x{word:08x} expected=0x{expected:02x} decoded=0x{decoded:02x}"
                    )),
                    Err(_) => log(format_args!(
                        "serial loopback decode error raw=0x{word:08x} expected=0x{expected:02x}"
                    )),
                },
                Err(_) => log(format_args!(
                    "serial loopback timeout expected=0x{expected:02x}"
                )),
            }
        }

        tx.set_enable(false);
        tx.set_pin_dirs(PioDirection::In, &[data_pin]);
        rx.set_enable(false);
        log(format_args!(
            "serial loopback summary matched={matched} expected={}",
            ASCII_PATTERN.len()
        ));
    }

    async fn run_spacing_detector<
        'd,
        PIO: Instance,
        const LINE_SM: usize,
        const DETECT_SM: usize,
    >(
        line: &mut StateMachine<'d, PIO, LINE_SM>,
        detector: &mut StateMachine<'d, PIO, DETECT_SM>,
        data_pin: &Pin<'d, PIO>,
        line_config: &embassy_rp::pio::Config<'d, PIO>,
        detector_config: &embassy_rp::pio::Config<'d, PIO>,
        irq_flags: &mut embassy_rp::pio::IrqFlags<'d, PIO>,
        event_irq: &mut embassy_rp::pio::Irq<'d, PIO, { LINE_CONTROL_DONE_IRQ as usize }>,
    ) {
        line.set_enable(false);
        detector.set_enable(false);
        line.set_config(line_config);
        detector.set_config(detector_config);
        line.clear_fifos();
        detector.clear_fifos();
        line.restart();
        detector.restart();
        line.clkdiv_restart();
        detector.clkdiv_restart();
        detector.set_pin_dirs(PioDirection::In, &[data_pin]);
        line.set_pins(Level::Low, &[data_pin]);
        line.set_pin_dirs(PioDirection::Out, &[data_pin]);
        irq_flags.clear(LINE_CONTROL_DONE_IRQ as usize);

        detector
            .tx()
            .wait_push(line_run_detector_loop_count(
                sdi12_bus::BREAK_RECOGNIZE_ALWAYS,
            ))
            .await;
        detector.set_enable(true);
        line.tx()
            .wait_push(line_control_loop_count(sdi12_bus::Duration::from_millis(
                DETECTOR_DRIVE_MS,
            )))
            .await;
        let started_at = Instant::now();
        line.set_enable(true);

        let detected = with_timeout(
            EmbassyDuration::from_millis(DETECTOR_TIMEOUT_MS),
            event_irq.wait(),
        )
        .await
        .is_ok();
        let elapsed_us = started_at.elapsed().as_micros();
        if detected {
            log(format_args!(
                "spacing detector ok threshold_us={} line_elapsed_us={elapsed_us}",
                sdi12_bus::BREAK_RECOGNIZE_ALWAYS.as_micros(),
            ));
        } else {
            log(format_args!(
                "spacing detector timeout threshold_us={} line_elapsed_us={elapsed_us}",
                sdi12_bus::BREAK_RECOGNIZE_ALWAYS.as_micros(),
            ));
        }

        Timer::after_millis(DETECTOR_DRIVE_MS + 2).await;
        line.set_enable(false);
        detector.set_enable(false);
        line.set_pin_dirs(PioDirection::In, &[data_pin]);
        irq_flags.clear(LINE_CONTROL_DONE_IRQ as usize);
    }

    async fn run_marking_detector<
        'd,
        PIO: Instance,
        const LINE_SM: usize,
        const DETECT_SM: usize,
    >(
        line: &mut StateMachine<'d, PIO, LINE_SM>,
        detector: &mut StateMachine<'d, PIO, DETECT_SM>,
        data_pin: &Pin<'d, PIO>,
        detector_config: &embassy_rp::pio::Config<'d, PIO>,
        irq_flags: &mut embassy_rp::pio::IrqFlags<'d, PIO>,
        event_irq: &mut embassy_rp::pio::Irq<'d, PIO, { LINE_CONTROL_DONE_IRQ as usize }>,
    ) {
        line.set_enable(false);
        detector.set_enable(false);
        detector.set_config(detector_config);
        detector.clear_fifos();
        detector.restart();
        detector.clkdiv_restart();
        detector.set_pin_dirs(PioDirection::In, &[data_pin]);
        line.set_pins(Level::Low, &[data_pin]);
        line.set_pin_dirs(PioDirection::Out, &[data_pin]);
        irq_flags.clear(LINE_CONTROL_DONE_IRQ as usize);

        detector
            .tx()
            .wait_push(line_run_detector_loop_count(sdi12_bus::MARK_BEFORE_COMMAND))
            .await;
        detector.set_enable(true);

        let detected = with_timeout(
            EmbassyDuration::from_millis(DETECTOR_TIMEOUT_MS),
            event_irq.wait(),
        )
        .await
        .is_ok();
        if detected {
            log(format_args!(
                "marking detector ok threshold_us={}",
                sdi12_bus::MARK_BEFORE_COMMAND.as_micros()
            ));
        } else {
            log(format_args!(
                "marking detector timeout threshold_us={}",
                sdi12_bus::MARK_BEFORE_COMMAND.as_micros()
            ));
        }

        detector.set_enable(false);
        line.set_pin_dirs(PioDirection::In, &[data_pin]);
        irq_flags.clear(LINE_CONTROL_DONE_IRQ as usize);
    }

    fn log(args: core::fmt::Arguments<'_>) {
        let _ = usb_supervision::try_log_line(args);
    }
}

#[cfg(not(all(target_arch = "arm", any(feature = "rp2040", feature = "rp235x"))))]
fn main() {
    println!(
        "Build this example for RP2040/RP235x with \
         --target thumbv6m-none-eabi --features rp2040,usb-supervision or \
         --target thumbv8m.main-none-eabihf --features rp235x,usb-supervision"
    );
}
