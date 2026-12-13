use std::collections::HashMap;
use std::path::PathBuf;

fn main() {
    let kit = PathBuf::from(
        std::env::var_os("DEP_MAGIC_ISLAND_UI_KIT_SLINT_DIR").expect("ui-kit names its folder"),
    );
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(HashMap::from([("kit".to_string(), kit)]));
    slint_build::compile_with_config("ui/island.slint", config).expect("island.slint compiles");
}
