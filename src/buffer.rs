use crate::config::Config;
use std::{
    fs, io,
    path::PathBuf,
    time::{Duration, SystemTime},
};

pub fn segments(cfg: &Config) -> io::Result<Vec<PathBuf>> {
    let mut files: Vec<_> = fs::read_dir(cfg.ring_dir())?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|x| x == "mkv")
                && p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("segment_"))
        })
        .collect();
    files.sort_by_key(|p| p.file_name().map(|n| n.to_os_string()));
    Ok(files)
}

pub fn ready_seconds(cfg: &Config, count: usize) -> u64 {
    // FFmpeg is still writing the last segment.
    (count.saturating_sub(1) as u64 * cfg.segment_seconds).min(cfg.replay_seconds)
}

pub fn prune(cfg: &Config) -> io::Result<u64> {
    let files = segments(cfg)?;
    let mut count = files.len();
    let keep_after =
        SystemTime::now() - Duration::from_secs(cfg.replay_seconds + cfg.segment_seconds * 3);
    let cutoff = files.len().saturating_sub(2);
    for path in files.into_iter().take(cutoff) {
        if fs::metadata(&path)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t < keep_after)
        {
            if fs::remove_file(path).is_ok() {
                count -= 1;
            }
        }
    }
    Ok(ready_seconds(cfg, count))
}

#[cfg(test)]
#[test]
fn buffer_progress_only_counts_finished_segments() {
    let cfg = Config {
        segment_seconds: 4,
        replay_seconds: 15,
        ..Config::default()
    };
    assert_eq!(ready_seconds(&cfg, 0), 0);
    assert_eq!(ready_seconds(&cfg, 1), 0);
    assert_eq!(ready_seconds(&cfg, 4), 12);
    assert_eq!(ready_seconds(&cfg, 5), 15);
}
