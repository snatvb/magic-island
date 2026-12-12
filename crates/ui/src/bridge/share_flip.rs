use std::time::Duration;

use super::expanded::{SliceView, slices_from_sweeps};

pub const FLIP_TIME: Duration = Duration::from_millis(180);

pub fn flip_progress(elapsed: Duration) -> f64 {
    let ratio = (elapsed.as_secs_f64() / FLIP_TIME.as_secs_f64()).clamp(0.0, 1.0);
    let left = 1.0 - ratio;
    1.0 - left * left * left
}

pub fn blend_sweeps(from: &[f64], to: &[f64], progress: f64) -> Vec<f64> {
    (0..from.len().max(to.len()))
        .map(|index| {
            let start = from.get(index).copied().unwrap_or_default();
            let finish = to.get(index).copied().unwrap_or_default();
            start + (finish - start) * progress
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlipFrames {
    pub model_from: Vec<f64>,
    pub model_to: Vec<f64>,
    pub model_colours: Vec<(u8, u8, u8)>,
    pub agent_from: Vec<f64>,
    pub agent_to: Vec<f64>,
    pub agent_colours: Vec<(u8, u8, u8)>,
}

pub fn flip_frame(frames: &FlipFrames, elapsed: Duration) -> (Vec<SliceView>, Vec<SliceView>, f32) {
    let progress = flip_progress(elapsed);
    let model = swept(&frames.model_from, &frames.model_to, progress);
    let agent = swept(&frames.agent_from, &frames.agent_to, progress);
    (
        slices_from_sweeps(&model, &frames.model_colours),
        slices_from_sweeps(&agent, &frames.agent_colours),
        progress as f32,
    )
}

fn swept(from: &[f64], to: &[f64], progress: f64) -> Vec<f64> {
    if progress >= 1.0 {
        return to.to_vec();
    }
    blend_sweeps(from, to, progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::MODEL_COLOURS;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    fn frames() -> FlipFrames {
        FlipFrames {
            model_from: vec![90.0, 270.0],
            model_to: vec![270.0, 90.0],
            model_colours: vec![MODEL_COLOURS[0], MODEL_COLOURS[1]],
            agent_from: Vec::new(),
            agent_to: Vec::new(),
            agent_colours: Vec::new(),
        }
    }

    #[test]
    fn progress_is_ease_out_cubic_and_clamped() {
        assert_eq!(flip_progress(Duration::ZERO), 0.0);
        assert_eq!(flip_progress(ms(90)), 0.875);
        assert_eq!(flip_progress(ms(180)), 1.0);
        assert_eq!(flip_progress(ms(400)), 1.0);
    }

    #[test]
    fn sweeps_blend_towards_their_target_and_a_missing_side_counts_as_zero() {
        assert_eq!(
            blend_sweeps(&[90.0, 270.0], &[270.0, 90.0], 0.5),
            [180.0, 180.0]
        );
        assert_eq!(blend_sweeps(&[360.0], &[200.0, 160.0], 0.25), [320.0, 40.0]);
        assert_eq!(blend_sweeps(&[200.0, 160.0], &[360.0], 1.0), [360.0, 0.0]);
    }

    #[test]
    fn the_frame_at_each_table_moment_shows_the_blended_ring() {
        let frames = frames();
        let (model, agent, roll) = flip_frame(&frames, Duration::ZERO);
        assert_eq!(roll, 0.0);
        assert!(agent.is_empty());
        assert_eq!(
            model,
            slices_from_sweeps(&[90.0, 270.0], &frames.model_colours),
            "the frame at 0 ms must still show the sweeps that were on screen"
        );
        let (model, _, roll) = flip_frame(&frames, ms(90));
        assert_eq!(roll, 0.875);
        assert_eq!(
            model,
            slices_from_sweeps(&[247.5, 112.5], &frames.model_colours),
            "the frame at 90 ms must show the ease-out blended sweeps"
        );
        let (model, _, roll) = flip_frame(&frames, ms(180));
        assert_eq!(roll, 1.0);
        assert_eq!(
            model,
            slices_from_sweeps(&[270.0, 90.0], &frames.model_colours),
            "the frame at 180 ms must equal the target view's slices"
        );
    }
}
