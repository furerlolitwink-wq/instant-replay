use crate::{buffer, config::Config};
use chrono::Local;
use std::{
    error::Error,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    process::Stdio,
};

pub fn save_replay(cfg: &Config) -> Result<PathBuf, Box<dyn Error>> {
    eprintln!("Preparing replay export...");
    let mut paths = buffer::segments(cfg)?;
    paths.truncate(paths.len().saturating_sub(1));
    let count = cfg.replay_seconds.div_ceil(cfg.segment_seconds) as usize;
    let selected = paths.split_off(paths.len().saturating_sub(count));
    if selected.is_empty() {
        return Err("Буфер ещё пуст. Попробуйте через пару секунд.".into());
    }
    let list_path = cfg.ring_dir().join(format!(
        "concat_{}_{}.txt",
        std::process::id(),
        Local::now().timestamp_millis()
    ));
    let mut list = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&list_path)?;
    for path in selected {
        let name = path.file_name().ok_or("Invalid segment")?.to_string_lossy();
        writeln!(list, "file '{}'", name.replace('\'', "'\\''"))?;
        // Keep AAC packet padding from accumulating at every segment boundary.
        writeln!(list, "duration {}", cfg.segment_seconds)?;
    }
    drop(list);
    let output = cfg.output_dir.join(format!(
        "replay_{}.mp4",
        Local::now().format("%Y-%m-%d_%H-%M-%S-%3f")
    ));
    let temporary = output.with_extension("partial.mp4");
    let result = cfg
        .command()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-n",
            "-fflags",
            "+genpts",
            "-f",
            "concat",
            "-i",
        ])
        .arg(&list_path)
        .args([
            "-t",
            &cfg.replay_seconds.to_string(),
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "20",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "160k",
            "-movflags",
            "+faststart",
        ])
        .arg(&temporary)
        .output();
    let _ = fs::remove_file(list_path);
    let result = result?;
    if !result.status.success() || fs::metadata(&temporary)?.len() == 0 {
        let _ = fs::remove_file(&temporary);
        return Err(format!(
            "FFmpeg {}: {}",
            result.status,
            String::from_utf8_lossy(&result.stderr).trim()
        )
        .into());
    }
    fs::rename(&temporary, &output)?;
    Ok(output)
}
