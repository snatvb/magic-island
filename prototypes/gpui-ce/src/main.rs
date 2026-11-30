use std::fs::File;
use std::io::Write;
use std::time::{Duration, Instant};

use gpui::{
    canvas, div, point, prelude::*, px, rgb, size, App, Bounds, Context, PathBuilder, Render, Task,
    Window, WindowBounds, WindowKind, WindowOptions, WindowsWindowBackground,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, RECT};
use std::ffi::c_void;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW,
    SetWindowPos, GWL_EXSTYLE, SM_CXSCREEN, SWP_NOACTIVATE, SWP_NOZORDER, WS_EX_NOACTIVATE,
};

const COLLAPSED_WIDTH: f32 = 220.0;
const COLLAPSED_HEIGHT: f32 = 36.0;
const EXPANDED_WIDTH: f32 = 420.0;
const EXPANDED_HEIGHT: f32 = 260.0;
const TOP_MARGIN: f32 = 8.0;
const ANIMATION_DURATION: Duration = Duration::from_millis(200);
const FRAME_INTERVAL: Duration = Duration::from_millis(8);
const CYCLE_INTERVAL: Duration = Duration::from_secs(1);
const RING_FRACTION: f32 = 0.63;
const RING_SEGMENTS: usize = 72;

const PILL_COLOR: u32 = 0x141417;
const TRACK_COLOR: u32 = 0x2c2c33;
const TEXT_COLOR: u32 = 0xf2f2f5;
const MUTED_COLOR: u32 = 0x9a9aa6;
const ACCENT_COLOR: u32 = 0x4ade80;
const WARNING_COLOR: u32 = 0xf87171;

struct Agent {
    name: &'static str,
    provider: &'static str,
    cost: f32,
    base_seconds: u64,
}

const AGENTS: [Agent; 3] = [
    Agent { name: "refactor-auth", provider: "Claude", cost: 4.82, base_seconds: 754 },
    Agent { name: "write-tests", provider: "Codex", cost: 2.15, base_seconds: 311 },
    Agent { name: "docs-sweep", provider: "Claude", cost: 5.37, base_seconds: 1290 },
];

struct Limit {
    label: &'static str,
    remaining_quota: f32,
    remaining_time: f32,
}

const LIMITS: [Limit; 2] = [
    Limit { label: "5h", remaining_quota: 0.58, remaining_time: 0.40 },
    Limit { label: "7d", remaining_quota: 0.30, remaining_time: 0.55 },
];

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn open_cycle_log() -> Option<File> {
    let path = std::env::current_exe().ok()?.with_file_name("cycle.log");
    File::create(path).ok()
}

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

fn format_elapsed(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn non_client_extent(hwnd: HWND) -> (f32, f32) {
    let mut window_rect = RECT::default();
    let mut client_rect = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut window_rect).ok();
        GetClientRect(hwnd, &mut client_rect).ok();
    }
    let width = window_rect.right - window_rect.left - client_rect.right;
    let height = window_rect.bottom - window_rect.top - client_rect.bottom;
    (width as f32, height as f32)
}

fn place_window(hwnd: HWND, expansion: f32) {
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32;
    let scale = dpi / 96.0;
    let width = lerp(COLLAPSED_WIDTH, EXPANDED_WIDTH, expansion) * scale;
    let height = lerp(COLLAPSED_HEIGHT, EXPANDED_HEIGHT, expansion) * scale;
    let screen_width = unsafe { GetSystemMetrics(SM_CXSCREEN) } as f32;
    let (frame_width, frame_height) = non_client_extent(hwnd);
    let left = (screen_width - width - frame_width) / 2.0;
    let top = TOP_MARGIN * scale;
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            left.round() as i32,
            top.round() as i32,
            width.round() as i32 + frame_width as i32,
            height.round() as i32 + frame_height as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .ok();
    }
}


struct Island {
    log: Option<File>,
    hwnd: HWND,
    expansion: f32,
    animation: Option<Task<()>>,
    started_at: Instant,
    expanded_target: bool,
}

impl Island {
    fn new(window: &Window, start_expanded: bool, cycle_count: Option<u32>, cx: &mut Context<Self>) -> Self {
        let hwnd = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => HWND(handle.hwnd.get() as *mut _),
            _ => HWND(std::ptr::null_mut()),
        };
        let mut island = Island {
            log: cycle_count.and_then(|_| open_cycle_log()),
            hwnd,
            expansion: 0.0,
            animation: None,
            started_at: Instant::now(),
            expanded_target: false,
        };
        island.remove_dwm_frame();
        island.make_non_activating();
        if start_expanded {
            island.expansion = 1.0;
            island.expanded_target = true;
        }
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        })
        .detach();
        if let Some(count) = cycle_count {
            cx.spawn(async move |this, cx| {
                for step in 0..count {
                    cx.background_executor().timer(CYCLE_INTERVAL).await;
                    let toggled = this.update(cx, |island, cx| island.set_expanded(step % 2 == 0, cx));
                    if toggled.is_err() {
                        return;
                    }
                }
                cx.background_executor().timer(CYCLE_INTERVAL).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
        island
    }

    fn log_frame(&mut self, viewport_width: f32, viewport_height: f32) {
        let hwnd = self.hwnd;
        let expansion = self.expansion;
        let Some(log) = self.log.as_mut() else {
            return;
        };
        let mut window_rect = RECT::default();
        let mut client_rect = RECT::default();
        unsafe {
            GetWindowRect(hwnd, &mut window_rect).ok();
            GetClientRect(hwnd, &mut client_rect).ok();
        }
        writeln!(
            log,
            "{:?} expansion={:.3} viewport={}x{} window={}x{}@{},{} client={}x{}",
            Instant::now(),
            expansion,
            viewport_width,
            viewport_height,
            window_rect.right - window_rect.left,
            window_rect.bottom - window_rect.top,
            window_rect.left,
            window_rect.top,
            client_rect.right,
            client_rect.bottom
        )
        .ok();
    }

    fn make_non_activating(&self) {
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
        }
    }

    fn remove_dwm_frame(&self) {
        let corner_preference = DWMWCP_DONOTROUND;
        let border_color = DWMWA_COLOR_NONE;
        let non_client_rendering = DWMNCRP_DISABLED;
        unsafe {
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner_preference as *const _ as *const c_void,
                std::mem::size_of_val(&corner_preference) as u32,
            )
            .ok();
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_NCRENDERING_POLICY,
                &non_client_rendering as *const _ as *const c_void,
                std::mem::size_of_val(&non_client_rendering) as u32,
            )
            .ok();
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_BORDER_COLOR,
                &border_color as *const _ as *const c_void,
                std::mem::size_of_val(&border_color) as u32,
            )
            .ok();
        }
    }

    fn set_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        if self.expanded_target == expanded {
            return;
        }
        self.expanded_target = expanded;
        let from = self.expansion;
        let to = if expanded { 1.0 } else { 0.0 };
        let started = Instant::now();
        let distance = (to - from).abs().max(0.01);
        self.animation = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(FRAME_INTERVAL).await;
            let progress = (started.elapsed().as_secs_f32()
                / (ANIMATION_DURATION.as_secs_f32() * distance))
                .min(1.0);
            let updated = this.update(cx, |island, cx| {
                island.expansion = lerp(from, to, ease_in_out(progress));
                cx.notify();
                (island.hwnd, island.expansion)
            });
            let Ok((hwnd, expansion)) = updated else {
                break;
            };
            place_window(hwnd, expansion);
            if progress >= 1.0 {
                break;
            }
        }));
    }
}

fn ring_path(
    center: gpui::Point<gpui::Pixels>,
    radius: gpui::Pixels,
    segments: usize,
) -> PathBuilder {
    let start = -std::f32::consts::FRAC_PI_2;
    let arc_point = |angle: f32| {
        point(center.x + radius * angle.cos(), center.y + radius * angle.sin())
    };
    let mut path = PathBuilder::stroke(px(3.0));
    path.move_to(arc_point(start));
    for step in 1..=segments {
        let angle = start + std::f32::consts::TAU * step as f32 / RING_SEGMENTS as f32;
        path.line_to(arc_point(angle));
    }
    path
}

fn progress_ring(fraction: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let center = bounds.center();
            let radius = bounds.size.width.min(bounds.size.height) / 2.0 - px(2.0);
            if let Ok(path) = ring_path(center, radius, RING_SEGMENTS).build() {
                window.paint_path(path, rgb(TRACK_COLOR));
            }
            let used_segments = (RING_SEGMENTS as f32 * fraction) as usize;
            if let Ok(path) = ring_path(center, radius, used_segments).build() {
                window.paint_path(path, rgb(ACCENT_COLOR));
            }
        },
    )
    .size(px(20.0))
}

fn agent_row(agent: &Agent, elapsed_seconds: u64) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(30.0))
        .child(
            div()
                .flex()
                .flex_col()
                .child(div().text_size(px(13.0)).text_color(rgb(TEXT_COLOR)).child(agent.name))
                .child(div().text_size(px(10.0)).text_color(rgb(MUTED_COLOR)).child(agent.provider)),
        )
        .child(
            div()
                .flex()
                .gap(px(14.0))
                .text_size(px(12.0))
                .text_color(rgb(TEXT_COLOR))
                .child(format!("${:.2}", agent.cost))
                .child(
                    div()
                        .w(px(44.0))
                        .text_color(rgb(MUTED_COLOR))
                        .child(format_elapsed(agent.base_seconds + elapsed_seconds)),
                ),
        )
}

fn limit_bar(limit: &Limit) -> impl IntoElement {
    let will_run_out = limit.remaining_quota < limit.remaining_time;
    let fill_color = if will_run_out { WARNING_COLOR } else { ACCENT_COLOR };
    let track_width = 320.0;
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .w(px(24.0))
                .text_size(px(12.0))
                .text_color(rgb(MUTED_COLOR))
                .child(limit.label),
        )
        .child(
            div()
                .relative()
                .w(px(track_width))
                .h(px(8.0))
                .rounded(px(4.0))
                .bg(rgb(TRACK_COLOR))
                .child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(0.0))
                        .h(px(8.0))
                        .w(px(track_width * limit.remaining_quota))
                        .rounded(px(4.0))
                        .bg(rgb(fill_color)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(track_width * limit.remaining_time - 1.0))
                        .top(px(-3.0))
                        .w(px(2.0))
                        .h(px(14.0))
                        .bg(rgb(TEXT_COLOR)),
                ),
        )
}

impl Render for Island {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        self.log_frame(viewport.width.into(), viewport.height.into());
        let radius = lerp(COLLAPSED_HEIGHT / 2.0, 26.0, self.expansion);
        let elapsed_seconds = self.started_at.elapsed().as_secs();
        let details_opacity = ((self.expansion - 0.4) / 0.6).clamp(0.0, 1.0);
        let island = cx.entity();
        div()
            .id("island")
            .relative()
            .w(viewport.width)
            .h(viewport.height)
            .overflow_hidden()
            .rounded(px(radius))
            .bg(rgb(PILL_COLOR))
            .text_color(rgb(TEXT_COLOR))
            .on_hover(move |hovered, _window, cx| {
                island.update(cx, |island, cx| island.set_expanded(*hovered, cx));
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .w(px(COLLAPSED_WIDTH))
                    .h(px(COLLAPSED_HEIGHT))
                    .px(px(16.0))
                    .child(div().text_size(px(15.0)).child("$12.34"))
                    .child(progress_ring(RING_FRACTION)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(COLLAPSED_HEIGHT))
                    .left(px(0.0))
                    .w(px(EXPANDED_WIDTH))
                    .px(px(20.0))
                    .pt(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .opacity(details_opacity)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .children(AGENTS.iter().map(|agent| agent_row(agent, elapsed_seconds))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .pt(px(8.0))
                            .children(LIMITS.iter().map(limit_bar)),
                    ),
            )
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let start_expanded = arguments.iter().any(|argument| argument == "--expanded");
    let cycle_count = arguments
        .iter()
        .position(|argument| argument == "--cycle")
        .and_then(|position| arguments.get(position + 1))
        .and_then(|count| count.parse::<u32>().ok());
    gpui_platform::application().run(move |cx: &mut App| {
        let display_width = cx
            .primary_display()
            .map(|display| display.bounds().size.width)
            .unwrap_or(px(1920.0));
        let initial_width = if start_expanded { EXPANDED_WIDTH } else { COLLAPSED_WIDTH };
        let initial_height = if start_expanded { EXPANDED_HEIGHT } else { COLLAPSED_HEIGHT };
        let bounds = Bounds::new(
            point((display_width - px(initial_width)) / 2.0, px(TOP_MARGIN)),
            size(px(initial_width), px(initial_height)),
        );
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: false,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            windows_window_background: WindowsWindowBackground::Transparent,
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            cx.new(|cx| Island::new(window, start_expanded, cycle_count, cx))
        })
        .unwrap_or_else(|error| {
            eprintln!("open_window failed: {error:?}");
            std::process::exit(2)
        });
    });
}
