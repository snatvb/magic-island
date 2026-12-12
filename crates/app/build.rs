const ICON: &str = "../ui/ui/assets/app.ico";

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed={ICON}");
        println!("cargo:rerun-if-changed=magic-island.manifest");
        let mut resources = winresource::WindowsResource::new();
        resources.set_icon(ICON);
        resources.set_manifest_file("magic-island.manifest");
        resources.set("ProductName", "Magic Island");
        resources.set("FileDescription", "Magic Island");
        resources.set("OriginalFilename", "magic-island.exe");
        resources.set("InternalName", "magic-island");
        resources.compile().expect("Windows resources compile");
    }
}
