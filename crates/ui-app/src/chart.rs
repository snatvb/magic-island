use slint::{ComponentHandle, SharedString};

use crate::{AppWindow, ChartGeometry, ChartLayer, ChartTick};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartView {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartAxis {
    pub top: f64,
    pub step: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlotSize {
    pub width: f64,
    pub height: f64,
    pub line: f64,
}

const AREA_OPACITY: f64 = 0.22;
const SVG_NS: &str = concat!("http:", "/", "/www.w3.org/2000/svg");

pub fn chart_view(window: &AppWindow) -> ChartView {
    let geometry = window.global::<ChartGeometry>();
    ChartView {
        width: f64::from(geometry.get_view_width()),
        height: f64::from(geometry.get_view_height()),
    }
}

pub fn point_x(index: usize, count: usize, view: ChartView) -> f64 {
    if count < 2 {
        return 0.0;
    }
    index as f64 * view.width / (count - 1) as f64
}

pub fn level_y(value: f64, axis: &ChartAxis, view: ChartView) -> f64 {
    view.height - value / axis.top * view.height
}

pub fn hover_index(share: f64, count: usize) -> i32 {
    if count == 0 {
        return -1;
    }
    if count == 1 {
        return 0;
    }
    ((share * (count - 1) as f64).round() as i32).clamp(0, count as i32 - 1)
}

pub fn point_share(index: usize, count: usize) -> f32 {
    if count < 2 {
        return 0.0;
    }
    (index as f64 / (count - 1) as f64) as f32
}

pub fn nice_step(raw: f64) -> f64 {
    let scale = 10f64.powf(raw.log10().floor());
    let mantissa = raw / scale;
    let nice = [1.0, 2.0, 2.5, 5.0]
        .into_iter()
        .find(|nice| mantissa <= nice + 1e-9)
        .unwrap_or(10.0);
    nice * scale
}

pub fn chart_axis(peak: f64) -> ChartAxis {
    if peak <= 0.0 {
        return ChartAxis {
            top: 1.0,
            step: 1.0,
        };
    }
    let step = nice_step(peak / 3.0);
    let intervals = (peak / step - 1e-9).ceil().max(1.0);
    ChartAxis {
        top: step * intervals,
        step,
    }
}

pub fn chart_ticks(axis: &ChartAxis, label: impl Fn(f64) -> String) -> Vec<ChartTick> {
    let intervals = (axis.top / axis.step).round() as usize;
    (0..=intervals)
        .map(|index| {
            let level = index as f64 * axis.step;
            ChartTick {
                label: SharedString::from(label(level).as_str()),
                share: (level / axis.top) as f32,
            }
        })
        .collect()
}

pub fn plot_image(size: PlotSize, view: ChartView, layers: &[ChartLayer]) -> slint::Image {
    if size.width < 1.0 || size.height < 1.0 {
        return slint::Image::default();
    }
    slint::Image::load_from_svg_data(plot_svg(size, view, layers).as_bytes())
        .ok()
        .and_then(|image| image.to_rgba8_premultiplied())
        .map(slint::Image::from_rgba8_premultiplied)
        .unwrap_or_default()
}

fn plot_svg(size: PlotSize, view: ChartView, layers: &[ChartLayer]) -> String {
    let place = |x: f64, y: f64| {
        (
            size.line / 2.0 + x / view.width * (size.width - size.line),
            size.line / 2.0 + y / view.height * (size.height - size.line),
        )
    };
    let areas = layers.iter().map(|layer| {
        format!(
            r#"<path d="{}" fill="{}" fill-opacity="{AREA_OPACITY}"/>"#,
            placed_commands(&layer.fill_commands, place),
            hex(layer.colour)
        )
    });
    let lines = layers.iter().map(|layer| {
        format!(
            r#"<path d="{}" fill="none" stroke="{}" stroke-width="{}"/>"#,
            placed_commands(&layer.stroke_commands, place),
            hex(layer.colour),
            size.line
        )
    });
    format!(
        r#"<svg xmlns="{}" width="{1}" height="{2}" viewBox="0 0 {1} {2}">{3}</svg>"#,
        SVG_NS,
        size.width,
        size.height,
        areas.chain(lines).collect::<String>()
    )
}

fn placed_commands(commands: &str, place: impl Fn(f64, f64) -> (f64, f64)) -> String {
    commands
        .split_whitespace()
        .map(|token| {
            let verb_end = token
                .find(|character: char| !character.is_ascii_alphabetic())
                .unwrap_or(token.len());
            let (verb, point) = token.split_at(verb_end);
            let parsed = point
                .split_once(',')
                .and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?)));
            match parsed {
                Some((x, y)) => {
                    let (x, y) = place(x, y);
                    format!("{verb}{x:.2},{y:.2}")
                }
                None => token.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn hex(colour: slint::Color) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        colour.red(),
        colour.green(),
        colour.blue()
    )
}

pub mod curve {
    use super::ChartView;

    pub struct Outline {
        pub commands: String,
        pub left: f64,
        pub right: f64,
    }

    const LONE_POINT_HALF_WIDTH: f64 = 8.0;

    pub fn outline(run: &[(f64, f64)], view: ChartView) -> Outline {
        let (x, y) = run[0];
        if run.len() == 1 {
            let half = LONE_POINT_HALF_WIDTH.min(view.width / 2.0);
            let centre = x.clamp(half, view.width - half);
            let left = centre - half;
            let right = centre + half;
            return Outline {
                commands: format!("M{left:.1},{y:.1} L{right:.1},{y:.1}"),
                left,
                right,
            };
        }
        let tangents = monotone_tangents(run);
        let mut commands = format!("M{x:.1},{y:.1}");
        for index in 0..run.len() - 1 {
            let (x0, y0) = run[index];
            let (x1, y1) = run[index + 1];
            let third = (x1 - x0) / 3.0;
            commands.push_str(&format!(
                " C{:.1},{:.1} {:.1},{:.1} {x1:.1},{y1:.1}",
                x0 + third,
                y0 + tangents[index] * third,
                x1 - third,
                y1 - tangents[index + 1] * third
            ));
        }
        Outline {
            commands,
            left: x,
            right: run[run.len() - 1].0,
        }
    }

    fn monotone_tangents(run: &[(f64, f64)]) -> Vec<f64> {
        let last = run.len() - 1;
        let secant =
            |index: usize| (run[index + 1].1 - run[index].1) / (run[index + 1].0 - run[index].0);
        let mut tangents = vec![0.0; run.len()];
        if last == 1 {
            tangents.fill(secant(0));
            return tangents;
        }
        for index in 1..last {
            let before = secant(index - 1);
            let after = secant(index);
            if before * after <= 0.0 {
                continue;
            }
            let width_before = run[index].0 - run[index - 1].0;
            let width_after = run[index + 1].0 - run[index].0;
            let blended =
                (before * width_after + after * width_before) / (width_before + width_after);
            tangents[index] =
                2.0 * before.signum() * before.abs().min(after.abs()).min(0.5 * blended.abs());
        }
        tangents[0] = (3.0 * secant(0) - tangents[1]) / 2.0;
        tangents[last] = (3.0 * secant(last - 1) - tangents[last - 1]) / 2.0;
        tangents
    }
}

#[cfg(test)]
mod tests {
    use super::{ChartView, chart_axis, curve};

    #[test]
    fn the_axis_steps_through_the_round_mantissas() {
        let cases = [(6.0, 6.0, 2.0), (7.5, 7.5, 2.5), (15.0, 15.0, 5.0)];
        for (peak, top, step) in cases {
            let axis = chart_axis(peak);
            assert_eq!((axis.top, axis.step), (top, step), "peak {peak}");
        }
    }

    #[test]
    fn a_lone_point_never_panics_and_spans_a_narrow_view() {
        let cases = [
            (0.0, 0.0, 0.0),
            (4.0, 0.0, 4.0),
            (8.0, 0.0, 8.0),
            (15.0, 0.0, 15.0),
            (16.0, 0.0, 16.0),
            (100.0, 42.0, 58.0),
        ];
        for (width, left, right) in cases {
            let outline = curve::outline(
                &[(width / 2.0, 10.0)],
                ChartView {
                    width,
                    height: 150.0,
                },
            );
            assert_eq!(outline.left, left, "width {width}");
            assert_eq!(outline.right, right, "width {width}");
        }
    }
}
