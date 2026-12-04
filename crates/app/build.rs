fn main() {
    slint_build::compile("ui/island.slint").expect("island.slint compiles");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=ui/assets/app.ico");
        let mut resources = winresource::WindowsResource::new();
        resources.set_icon("ui/assets/app.ico");
        resources.set("ProductName", "Magic Island");
        resources.set("FileDescription", "Magic Island");
        resources.set("OriginalFilename", "magic-island.exe");
        resources.set("InternalName", "magic-island");
        resources.compile().expect("Windows resources compile");
    }
}
