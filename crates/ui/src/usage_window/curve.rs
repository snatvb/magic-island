use super::ChartView;

pub(super) struct Outline {
    pub(super) commands: String,
    pub(super) left: f64,
    pub(super) right: f64,
}

const LONE_POINT_HALF_WIDTH: f64 = 8.0;

pub(super) fn outline(run: &[(f64, f64)], view: ChartView) -> Outline {
    let (x, y) = run[0];
    if run.len() == 1 {
        let centre = x.clamp(LONE_POINT_HALF_WIDTH, view.width - LONE_POINT_HALF_WIDTH);
        let left = centre - LONE_POINT_HALF_WIDTH;
        let right = centre + LONE_POINT_HALF_WIDTH;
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
        let blended = (before * width_after + after * width_before) / (width_before + width_after);
        tangents[index] =
            2.0 * before.signum() * before.abs().min(after.abs()).min(0.5 * blended.abs());
    }
    tangents[0] = (3.0 * secant(0) - tangents[1]) / 2.0;
    tangents[last] = (3.0 * secant(last - 1) - tangents[last - 1]) / 2.0;
    tangents
}
