#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use sdi12_adapter_linux_gpio::gpiocdev_backend::{GpiocdevLine, ReleaseMode};
    use sdi12_adapter_linux_gpio::{LevelMapping, LinuxGpioBus};
    use sdi12_core::Address;
    use sdi12_recorder::Recorder;

    let mut args = std::env::args().skip(1);
    let chip = args.next().unwrap_or_else(|| "/dev/gpiochip0".to_owned());
    let offset = args
        .next()
        .unwrap_or_else(|| "4".to_owned())
        .parse::<u32>()?;
    let address = args
        .next()
        .and_then(|value| value.into_bytes().into_iter().next())
        .map(Address::new)
        .transpose()?
        .unwrap_or(Address::new(b'0')?);

    let line = GpiocdevLine::open(
        chip,
        offset,
        LevelMapping::ACTIVE_HIGH_SPACING,
        ReleaseMode::Input,
    )?;
    let bus = LinuxGpioBus::new(line);
    let mut recorder = Recorder::new(bus);
    let mut response = heapless::Vec::<u8, 128>::new();
    let identification = recorder
        .identify(address, &mut response)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, format!("{error:?}")))?;

    println!("{identification:?}");
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("gpiocdev_recorder requires Linux GPIO character-device support");
}
