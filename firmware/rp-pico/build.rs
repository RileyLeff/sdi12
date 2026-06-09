use std::{env, fs, path::PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    let rp2040 = env::var_os("CARGO_FEATURE_RP2040").is_some();
    let rp235x = env::var_os("CARGO_FEATURE_RP235X").is_some();

    match (rp2040, rp235x) {
        (true, false) => copy_memory_script(&manifest_dir, &out_dir, "memory-rp2040.x"),
        (false, true) => {
            copy_memory_script(&manifest_dir, &out_dir, "memory-rp235x.x");
            copy_linker_script(&manifest_dir, &out_dir, "link-rp235x.x");
        }
        (true, true) => panic!("select exactly one of rp2040 or rp235x"),
        (false, false) => panic!("select one board feature: rp2040 or rp235x"),
    }

    println!("cargo:rustc-link-search={}", out_dir.display());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=memory-rp2040.x");
    println!("cargo:rerun-if-changed=memory-rp235x.x");
    println!("cargo:rerun-if-changed=link-rp235x.x");
}

fn copy_memory_script(manifest_dir: &PathBuf, out_dir: &PathBuf, script: &str) {
    fs::copy(manifest_dir.join(script), out_dir.join("memory.x")).unwrap();
}

fn copy_linker_script(manifest_dir: &PathBuf, out_dir: &PathBuf, script: &str) {
    fs::copy(manifest_dir.join(script), out_dir.join(script)).unwrap();
}
