#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use sdi12_adapter_rppal::{LevelMapping, ReleaseMode, open_bus};
    use sdi12_recorder::Recorder;
    use sdi12_recorder::protocol::Address;

    let mut args = std::env::args().skip(1);
    let bcm_pin = args
        .next()
        .unwrap_or_else(|| "4".to_owned())
        .parse::<u8>()?;
    let address = args
        .next()
        .and_then(|value| value.into_bytes().into_iter().next())
        .map(Address::new)
        .transpose()?
        .unwrap_or(Address::new(b'0')?);

    let bus = open_bus(
        bcm_pin,
        LevelMapping::ACTIVE_HIGH_SPACING,
        ReleaseMode::Input,
    )?;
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
    eprintln!("sdi12-adapter-rppal examples require Raspberry Pi Linux");
}
