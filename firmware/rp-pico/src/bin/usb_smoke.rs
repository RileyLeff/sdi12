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

    #[embassy_executor::main]
    async fn main(spawner: Spawner) {
        #[cfg(not(feature = "usb-supervision"))]
        let _ = &spawner;

        let p = embassy_rp::init(Default::default());
        let mut led = Output::new(p.PIN_25, Level::Low);

        #[cfg(feature = "usb-supervision")]
        let usb_supervision_started = usb_supervision::spawn_text_supervision(
            &spawner,
            p.USB,
            "SDI-12 Pico USB smoke",
            "sdi12-pico-usb-smoke",
            Irqs,
        );

        #[cfg(not(feature = "usb-supervision"))]
        warn!("usb-smoke built without usb-supervision; only GP25 heartbeat is active");
        #[cfg(feature = "usb-supervision")]
        if usb_supervision_started {
            info!("usb-smoke supervision started; waiting for host connection");
            let _ = usb_supervision::try_log_line(format_args!("usb-smoke booted"));
        } else {
            warn!("usb-smoke supervision task spawn failed");
        }

        let mut count = 0u32;
        loop {
            led.set_high();
            heartbeat_log(count, "high");
            count = count.wrapping_add(1);
            Timer::after_millis(250).await;
            led.set_low();
            heartbeat_log(count, "low");
            count = count.wrapping_add(1);
            Timer::after_millis(750).await;
        }
    }

    fn heartbeat_log(count: u32, level: &str) {
        info!("usb-smoke heartbeat {} {=str}", count, level);
        #[cfg(feature = "usb-supervision")]
        let _ = usb_supervision::try_log_line(format_args!("heartbeat {count} {level}"));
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
