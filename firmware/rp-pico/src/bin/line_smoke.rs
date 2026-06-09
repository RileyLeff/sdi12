#![cfg_attr(
    all(
        target_arch = "arm",
        any(feature = "rp2040", feature = "rp235x")
    ),
    no_std
)]
#![cfg_attr(
    all(
        target_arch = "arm",
        any(feature = "rp2040", feature = "rp235x")
    ),
    no_main
)]

#[cfg(all(
    target_arch = "arm",
    any(feature = "rp2040", feature = "rp235x")
))]
mod firmware {
    use defmt::{info, warn};
    use defmt_rtt as _;
    use embassy_executor::Spawner;
    use embassy_rp::{
        bind_interrupts,
        gpio::{Level, Output},
        peripherals,
    };
    use embassy_time::Timer;
    use panic_probe as _;
    #[cfg(feature = "usb-supervision")]
    use sdi12_adapter_embassy_rp::usb_supervision;

    bind_interrupts!(struct Irqs {
        #[cfg(feature = "usb-supervision")]
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const DATA_PIN: &str = "GP16";
    const MARKING_IDLE_US: u64 = 1_000_000;

    #[embassy_executor::main]
    async fn main(spawner: Spawner) {
        #[cfg(not(feature = "usb-supervision"))]
        let _ = &spawner;

        let p = embassy_rp::init(Default::default());
        let mut data = Output::new(p.PIN_16, Level::Low);
        let mut led = Output::new(p.PIN_25, Level::Low);

        #[cfg(feature = "usb-supervision")]
        let usb_supervision_started = usb_supervision::spawn_text_supervision(
            &spawner,
            p.USB,
            "SDI-12 Pico line smoke",
            "sdi12-pico-line-smoke",
            Irqs,
        );

        #[cfg(not(feature = "usb-supervision"))]
        warn!("line-smoke built without usb-supervision");
        #[cfg(feature = "usb-supervision")]
        if usb_supervision_started {
            info!("line-smoke USB supervision started");
            let _ = usb_supervision::try_log_line(format_args!(
                "line-smoke booted: driving {DATA_PIN} SDI-12 break pulses"
            ));
        } else {
            warn!("line-smoke supervision task spawn failed");
        }

        let spacing_pulse_us = sdi12_bus::RECORDER_FLOWCHART_BREAK.as_micros() as u64;
        info!(
            "line-smoke driving {=str}: spacing={} us, marking={} us",
            DATA_PIN, spacing_pulse_us, MARKING_IDLE_US
        );
        #[cfg(feature = "usb-supervision")]
        let _ = usb_supervision::try_log_line(format_args!(
            "timing spacing_us={spacing_pulse_us} marking_us={MARKING_IDLE_US}"
        ));

        let mut count = 0u32;
        loop {
            data.set_high();
            led.set_high();
            log_pulse(count, "spacing-high");
            Timer::after_micros(spacing_pulse_us).await;

            data.set_low();
            led.set_low();
            log_pulse(count, "marking-low");
            count = count.wrapping_add(1);
            Timer::after_micros(MARKING_IDLE_US).await;
        }
    }

    fn log_pulse(count: u32, phase: &str) {
        info!("line-smoke pulse {} {=str}", count, phase);
        #[cfg(feature = "usb-supervision")]
        let _ = usb_supervision::try_log_line(format_args!("pulse {count} {phase}"));
    }
}

#[cfg(not(all(
    target_arch = "arm",
    any(feature = "rp2040", feature = "rp235x")
)))]
fn main() {
    println!(
        "Build this example for RP2040/RP235x with \
         --target thumbv6m-none-eabi --features rp2040,usb-supervision or \
         --target thumbv8m.main-none-eabihf --features rp235x,usb-supervision"
    );
}
