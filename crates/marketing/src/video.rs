use std::error::Error;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::backdrop::{SCENE_HEIGHT, SCENE_WIDTH, backdrop, place_island};
use super::invented::{self, STILL_AGENTS, STILL_NOW, VIDEO_AGENTS, at};
use super::png::write_rgb;
use super::stage::Stage;
use super::timeline::{frame_count, frame_time, moment_at};

const SCALE: f32 = 2.0;
const FRAME_WIDTH: u32 = 1920;
const FRAME_HEIGHT: u32 = 1080;
const GIF_WIDTH: u32 = 800;
const GIF_FRAME_RATE: u32 = 15;
const FFMPEG_CANDIDATES: [&str; 2] = ["ffmpeg", "/opt/homebrew/bin/ffmpeg"];

pub fn render(dir: &Path) -> Result<(), Box<dyn Error>> {
    let prices = invented::prices();
    let stage = Stage::new(SCALE);
    let still_now = at(STILL_NOW);
    let frame = stage.frame_size(
        &invented::snapshot(still_now, &STILL_AGENTS, &prices),
        still_now,
    );
    let background = backdrop(SCENE_WIDTH, SCENE_HEIGHT, SCALE);
    let frames = FrameDir::create()?;
    for index in 0..frame_count() {
        let elapsed = frame_time(index);
        let moment = moment_at(elapsed);
        let snapshot = invented::snapshot(moment.wall, &VIDEO_AGENTS, &prices);
        stage.present(&snapshot, moment.wall, moment.expansion, elapsed);
        let mut picture = background.clone();
        place_island(&mut picture, &stage.render(frame), SCALE);
        write_rgb(&frames.path(index), &picture)?;
    }
    let ffmpeg = find_ffmpeg()?;
    let mp4 = dir.join("demo.mp4");
    run_ffmpeg(&ffmpeg, &mp4_args(&frames.pattern(), &mp4))?;
    run_ffmpeg(&ffmpeg, &gif_args(&mp4, &dir.join("demo.gif")))?;
    Ok(())
}

struct FrameDir {
    path: PathBuf,
}

impl FrameDir {
    fn create() -> Result<FrameDir, std::io::Error> {
        let path = std::env::temp_dir().join(format!("magic-island-frames-{}", std::process::id()));
        std::fs::create_dir_all(&path)?;
        Ok(FrameDir { path })
    }

    fn path(&self, index: u32) -> PathBuf {
        self.path.join(format!("frame{index:04}.png"))
    }

    fn pattern(&self) -> PathBuf {
        self.path.join("frame%04d.png")
    }
}

impl Drop for FrameDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn find_ffmpeg() -> Result<String, Box<dyn Error>> {
    FFMPEG_CANDIDATES
        .into_iter()
        .find(|candidate| Command::new(candidate).arg("-version").output().is_ok())
        .map(str::to_string)
        .ok_or_else(|| "ffmpeg not found: install it or put it on PATH".into())
}

fn run_ffmpeg(program: &str, args: &[OsString]) -> Result<(), Box<dyn Error>> {
    let output = Command::new(program).args(args).output()?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(format!("ffmpeg failed: {}", stderr.trim_end()).into())
}

fn mp4_args(pattern: &Path, output: &Path) -> Vec<OsString> {
    ["-y", "-framerate", "60", "-start_number", "0", "-i"]
        .into_iter()
        .map(OsString::from)
        .chain([
            pattern.into(),
            "-c:v".into(),
            "libx264".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
            "-s".into(),
            format!("{FRAME_WIDTH}x{FRAME_HEIGHT}").into(),
            output.into(),
        ])
        .collect()
}

fn gif_args(input: &Path, output: &Path) -> Vec<OsString> {
    let filter = format!(
        "[0:v]fps={GIF_FRAME_RATE},scale={GIF_WIDTH}:-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse"
    );
    ["-y", "-i"]
        .into_iter()
        .map(OsString::from)
        .chain([
            input.into(),
            "-filter_complex".into(),
            filter.into(),
            output.into(),
        ])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn mp4_is_h264_yuv420p_at_full_hd() {
        let args = text(&mp4_args(Path::new("f%04d.png"), Path::new("demo.mp4")));
        assert!(args.windows(2).any(|pair| pair == ["-c:v", "libx264"]));
        assert!(args.windows(2).any(|pair| pair == ["-pix_fmt", "yuv420p"]));
        assert!(args.windows(2).any(|pair| pair == ["-s", "1920x1080"]));
    }

    #[test]
    fn gif_is_scaled_to_800_pixels_with_a_palette() {
        let args = text(&gif_args(Path::new("demo.mp4"), Path::new("demo.gif")));
        let filter = args
            .iter()
            .find(|arg| arg.contains("palettegen"))
            .expect("filter");
        assert!(filter.contains("scale=800:-1"), "{filter}");
        assert!(filter.contains("paletteuse"), "{filter}");
    }
}
