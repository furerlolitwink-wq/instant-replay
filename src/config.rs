use serde::Deserialize;
use std::{
    error::Error, fs, io::Write, os::windows::process::CommandExt, path::PathBuf, process::Command,
};

#[derive(Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub replay_seconds: u64,
    pub ffmpeg: PathBuf,
    pub output_dir: PathBuf,
    pub segment_seconds: u64,
    pub framerate: u32,
    pub bitrate: String,
    pub encoder: String,
    pub hotkey: String,
    pub dark_theme: bool,
    #[serde(default)]
    pub system_audio: bool,
    pub microphone_device: Option<String>,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            replay_seconds: 30,
            ffmpeg: PathBuf::new(),
            output_dir: "clips".into(),
            segment_seconds: 1,
            framerate: 60,
            bitrate: "20M".into(),
            encoder: "h264_amf".into(),
            hotkey: "Alt+F10".into(),
            dark_theme: true,
            system_audio: true,
            microphone_device: None,
            monitor_x: 0,
            monitor_y: 0,
            monitor_width: 0,
            monitor_height: 0,
        }
    }
}

impl Config {
    pub fn command(&self) -> Command {
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        cmd
    }
    pub fn load(path: &std::path::Path) -> Result<Self, Box<dyn Error>> {
        let mut cfg: Self = if path.try_exists()? {
            toml::from_str(&fs::read_to_string(path)?)?
        } else {
            Self::default()
        };
        if !(15..=60).contains(&cfg.replay_seconds) {
            return Err("replay_seconds must be 15..=60".into());
        }
        if !(1..=5).contains(&cfg.segment_seconds) {
            return Err("segment_seconds must be 1..=5".into());
        }
        if (cfg.monitor_width == 0) != (cfg.monitor_height == 0) {
            return Err("monitor width and height must both be zero or positive".into());
        }
        if !["h264_nvenc", "h264_amf", "h264_qsv"].contains(&cfg.encoder.as_str()) {
            return Err("unsupported encoder".into());
        }
        if cfg.output_dir.is_relative() {
            cfg.output_dir = path
                .parent()
                .ok_or("Invalid config path")?
                .join(cfg.output_dir);
        }
        Ok(cfg)
    }
    pub fn ring_dir(&self) -> PathBuf {
        self.ffmpeg
            .parent()
            .expect("session directory")
            .join("buffer")
    }
}

pub fn save_setting(
    path: &std::path::Path,
    key: &str,
    value: impl Into<toml_edit::Value>,
) -> Result<(), Box<dyn Error>> {
    let mut doc = if path.try_exists()? {
        fs::read_to_string(path)?.parse::<toml_edit::DocumentMut>()?
    } else {
        let mut doc = toml_edit::DocumentMut::new();
        doc["system_audio"] = toml_edit::value(Config::default().system_audio);
        doc
    };
    doc[key] = toml_edit::value(value);
    let tmp = path.with_extension(format!("toml.{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let written = file.write_all(doc.to_string().as_bytes());
    drop(file);
    if let Err(e) = written.and_then(|_| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(tmp);
        return Err(e.into());
    }
    Ok(())
}
