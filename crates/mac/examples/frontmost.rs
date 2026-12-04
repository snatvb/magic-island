#[cfg(target_os = "macos")]
fn main() {
    println!("{:?}", magic_island_mac::foreground_window_facts());
}

#[cfg(not(target_os = "macos"))]
fn main() {}
