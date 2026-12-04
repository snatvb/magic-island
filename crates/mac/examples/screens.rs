#[cfg(target_os = "macos")]
fn main() {
    for monitor in magic_island_mac::monitors() {
        println!(
            "monitor name={:?} primary={} work_area={:?}",
            monitor.name, monitor.primary, monitor.work_area
        );
    }
    let cursor = magic_island_mac::cursor_position();
    println!("cursor={cursor:?}");
    if let Some((x, y)) = cursor {
        println!("monitor_at={:?}", magic_island_mac::monitor_at(x, y));
        println!(
            "monitor_bounds_at={:?}",
            magic_island_mac::monitor_bounds_at(x, y)
        );
    }
    println!(
        "drag_modifier_pressed={}",
        magic_island_mac::drag_modifier_pressed()
    );
    println!(
        "double_click_time={:?}",
        magic_island_mac::double_click_time()
    );
}

#[cfg(not(target_os = "macos"))]
fn main() {}
