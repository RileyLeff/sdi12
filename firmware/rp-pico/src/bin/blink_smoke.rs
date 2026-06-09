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
    use defmt::info;
    use defmt_rtt as _;
    use embassy_executor::Spawner;
    use embassy_rp::gpio::{Level, Output};
    use embassy_time::Timer;
    use panic_probe as _;

    #[embassy_executor::main]
    async fn main(_spawner: Spawner) {
        let p = embassy_rp::init(Default::default());
        let mut led = Output::new(p.PIN_25, Level::Low);
        let mut count = 0u32;

        info!("blink-smoke booted");
        loop {
            led.set_high();
            info!("blink-smoke heartbeat {} high", count);
            count = count.wrapping_add(1);
            Timer::after_millis(250).await;

            led.set_low();
            info!("blink-smoke heartbeat {} low", count);
            count = count.wrapping_add(1);
            Timer::after_millis(750).await;
        }
    }
}

#[cfg(not(all(
    target_arch = "arm",
    any(feature = "rp2040", feature = "rp235x")
)))]
fn main() {
    println!(
        "Build this example for RP2040/RP235x with \
         --target thumbv6m-none-eabi --features rp2040 or \
         --target thumbv8m.main-none-eabihf --features rp235x"
    );
}
