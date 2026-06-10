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
    use defmt::info;
    #[cfg(not(feature = "usb-supervision"))]
    use defmt::warn;
    use defmt_rtt as _;
    use embassy_executor::Spawner;
    #[cfg(feature = "usb-supervision")]
    use embassy_rp::bind_interrupts;
    use embassy_rp::{
        gpio::{Level, Pull},
        peripherals,
    };
    use embassy_time::Timer;
    use panic_probe as _;
    #[cfg(feature = "usb-supervision")]
    use sdi12_adapter_embassy_rp::usb_supervision;
    use sdi12_adapter_embassy_rp::{
        LevelMapping,
        embassy_gpio::{ReleaseMode, gpio_bitbang_bus},
    };
    use sdi12_bus::{BusEvent, Duration, FrameMode, ReadByte, SetFrameMode};

    #[cfg(feature = "usb-supervision")]
    bind_interrupts!(struct Irqs {
        USBCTRL_IRQ => embassy_rp::usb::InterruptHandler<peripherals::USB>;
    });

    const DATA_PIN: &str = "GP16";
    const READ_TIMEOUT: Duration = Duration::from_millis(50);
    const IDLE_LOG_INTERVAL: u32 = 40;
    #[cfg(all(feature = "rp2040", not(feature = "rp235x")))]
    const RP_CHIP: &str = "RP2040";
    #[cfg(all(feature = "rp235x", not(feature = "rp2040")))]
    const RP_CHIP: &str = "RP235x";
    #[cfg(all(feature = "rp2040", feature = "rp235x"))]
    const RP_CHIP: &str = "RP";

    #[embassy_executor::main]
    async fn main(spawner: Spawner) {
        #[cfg(not(feature = "usb-supervision"))]
        let _ = &spawner;

        let p = embassy_rp::init(Default::default());
        #[cfg(feature = "usb-supervision")]
        let usb_supervision_started = usb_supervision::spawn_text_supervision(
            &spawner,
            p.USB,
            "SDI-12 Pico GPIO listener",
            "sdi12-pico-gpio-listener",
            Irqs,
        );

        let mut bus = gpio_bitbang_bus(
            p.PIN_16,
            LevelMapping::ACTIVE_HIGH_SPACING,
            Level::High,
            ReleaseMode::Input { pull: Pull::None },
        );
        let _ = SetFrameMode::set_frame_mode(&mut bus, FrameMode::Ascii7E1);

        #[cfg(feature = "usb-supervision")]
        if usb_supervision_started {
            info!("waiting for USB CDC host before starting GPIO listener");
            usb_supervision::wait_host().await;
            info!("USB CDC GPIO listener supervision connected");
        }
        #[cfg(not(feature = "usb-supervision"))]
        warn!("gpio-listen built without usb-supervision");

        supervise(format_args!(
            "starting {RP_CHIP} GPIO listener on {DATA_PIN}; active-high spacing, input release"
        ));

        let mut idle_count = 0u32;
        loop {
            match ReadByte::read_event(&mut bus, READ_TIMEOUT) {
                Ok(BusEvent::Byte(byte)) => {
                    idle_count = 0;
                    supervise(format_args!(
                        "GPIO listener byte 0x{byte:02x} '{}'",
                        printable_ascii(byte)
                    ));
                }
                Ok(BusEvent::ParityError) => {
                    idle_count = 0;
                    supervise(format_args!("GPIO listener parity-error"));
                }
                Ok(BusEvent::FramingError) => {
                    idle_count = 0;
                    supervise(format_args!("GPIO listener framing-error"));
                }
                Ok(BusEvent::BusContention) => {
                    idle_count = 0;
                    supervise(format_args!("GPIO listener bus-contention"));
                }
                Ok(BusEvent::Break(duration)) => {
                    idle_count = 0;
                    supervise(format_args!(
                        "GPIO listener break {} us",
                        duration.as_micros()
                    ));
                }
                Ok(BusEvent::Idle(duration)) => {
                    idle_count = 0;
                    supervise(format_args!(
                        "GPIO listener idle {} us",
                        duration.as_micros()
                    ));
                }
                Ok(BusEvent::Timeout) => {
                    idle_count = idle_count.wrapping_add(1);
                    if idle_count % IDLE_LOG_INTERVAL == 0 {
                        supervise(format_args!("GPIO listener idle poll count={idle_count}"));
                    }
                }
                Err(_error) => {
                    idle_count = 0;
                    supervise(format_args!("GPIO listener bus error"));
                }
            }
            Timer::after_millis(1).await;
        }
    }

    fn supervise(_args: core::fmt::Arguments<'_>) {
        #[cfg(feature = "usb-supervision")]
        {
            let _ = usb_supervision::try_log_line(_args);
        }
    }

    const fn printable_ascii(byte: u8) -> char {
        if byte.is_ascii_graphic() || byte == b' ' {
            byte as char
        } else {
            '.'
        }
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
