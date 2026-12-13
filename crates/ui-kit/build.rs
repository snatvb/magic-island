use std::path::PathBuf;

fn main() {
    let manifest_dir =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets the manifest dir"));
    println!("cargo:slint_dir={}", manifest_dir.join("ui").display());
    slint_build::compile("ui/dropdown_probe.slint").expect("dropdown_probe.slint compiles");
}
