slint::include_modules!();

use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, SharedString, Timer, TimerMode};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
};

const COLLAPSED_WIDTH: f32 = 220.0;
const COLLAPSED_HEIGHT: f32 = 36.0;
const EXPANDED_WIDTH: f32 = 420.0;
const EXPANDED_HEIGHT: f32 = 260.0;
const TOP_MARGIN: f32 = 8.0;
const ANIMATION_SECONDS: f32 = 0.2;
const FRAME_INTERVAL: Duration = Duration::from_millis(8);
const AGENT_START_SECONDS: [u64; 3] = [754, 312, 1805];

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        2.0 * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
    }
}

fn format_elapsed(total_seconds: u64) -> SharedString {
    format!("{:02}:{:02}", total_seconds / 60, total_seconds % 60).into()
}

fn place_window(window: &IslandWindow, width: f32, height: f32) {
    window.window().with_winit_window(|winit_window| {
        let scale = winit_window.scale_factor() as f32;
        let monitor_width = winit_window
            .primary_monitor()
            .map(|monitor| monitor.size().width as f32)
            .unwrap_or(1920.0 * scale);
        let physical_width = (width * scale).round() as i32;
        let physical_height = (height * scale).round() as i32;
        let x = ((monitor_width as i32 - physical_width) / 2).max(0);
        let y = (TOP_MARGIN * scale).round() as i32;
        if let Ok(RawWindowHandle::Win32(handle)) = winit_window.window_handle().map(|h| h.as_raw())
        {
            let hwnd = HWND(handle.hwnd.get() as *mut _);
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    x,
                    y,
                    physical_width,
                    physical_height,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    });
}

fn apply_expansion(window: &IslandWindow, expansion: f32) {
    let width = COLLAPSED_WIDTH + (EXPANDED_WIDTH - COLLAPSED_WIDTH) * expansion;
    let height = COLLAPSED_HEIGHT + (EXPANDED_HEIGHT - COLLAPSED_HEIGHT) * expansion;
    window.set_expansion(expansion);
    window.set_pill_width(width);
    window.set_pill_height(height);
    place_window(window, width, height);
}

struct Animation {
    timer: Timer,
    current: Cell<f32>,
    from: Cell<f32>,
    target: Cell<f32>,
    started: Cell<Instant>,
}

fn animate_to(animation: &Rc<Animation>, window: &slint::Weak<IslandWindow>, target: f32) {
    animation.from.set(animation.current.get());
    animation.target.set(target);
    animation.started.set(Instant::now());
    let animation_in_tick = animation.clone();
    let window = window.clone();
    animation
        .timer
        .start(TimerMode::Repeated, FRAME_INTERVAL, move || {
            let progress = (animation_in_tick.started.get().elapsed().as_secs_f32()
                / ANIMATION_SECONDS)
                .min(1.0);
            let from = animation_in_tick.from.get();
            let value = from + (animation_in_tick.target.get() - from) * ease_in_out(progress);
            animation_in_tick.current.set(value);
            if let Some(window) = window.upgrade() {
                apply_expansion(&window, value);
            }
            if progress >= 1.0 {
                animation_in_tick.timer.stop();
            }
        });
}

fn main() {
    let start_expanded = std::env::args().any(|argument| argument == "--expanded");

    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_window_attributes_hook(|attributes| {
            attributes.with_skip_taskbar(true).with_transparent(true)
        })
        .select()
        .unwrap();

    let window = IslandWindow::new().unwrap();
    let initial_expansion = if start_expanded { 1.0 } else { 0.0 };
    apply_expansion(&window, initial_expansion);

    let animation = Rc::new(Animation {
        timer: Timer::default(),
        current: Cell::new(initial_expansion),
        from: Cell::new(initial_expansion),
        target: Cell::new(initial_expansion),
        started: Cell::new(Instant::now()),
    });

    if !start_expanded {
        let weak = window.as_weak();
        let animation = animation.clone();
        window.on_hover_changed(move |hovering| {
            animate_to(&animation, &weak, if hovering { 1.0 } else { 0.0 });
        });
    }

    let session_start = Instant::now();
    let refresh_elapsed = {
        let weak = window.as_weak();
        move || {
            let elapsed = session_start.elapsed().as_secs();
            if let Some(window) = weak.upgrade() {
                window.set_elapsed_1(format_elapsed(AGENT_START_SECONDS[0] + elapsed));
                window.set_elapsed_2(format_elapsed(AGENT_START_SECONDS[1] + elapsed));
                window.set_elapsed_3(format_elapsed(AGENT_START_SECONDS[2] + elapsed));
            }
        }
    };
    refresh_elapsed();
    let tick_timer = Timer::default();
    tick_timer.start(TimerMode::Repeated, Duration::from_secs(1), refresh_elapsed);

    let weak_for_first_frame = window.as_weak();
    Timer::single_shot(Duration::from_millis(100), move || {
        if let Some(window) = weak_for_first_frame.upgrade() {
            apply_expansion(&window, initial_expansion);
        }
    });

    window.run().unwrap();
}
