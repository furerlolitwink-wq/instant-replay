use crate::config::Config;
use std::{
    collections::VecDeque,
    error::Error,
    io::Write,
    process::{Child, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use wasapi::*;

pub struct Capture {
    cancel: mpsc::Sender<()>,
    process: Child,
    audio: Option<thread::JoinHandle<()>>,
}

pub fn start(cfg: &Config, output: u32) -> Result<Capture, Box<dyn Error>> {
    let pattern = cfg.ring_dir().join("segment_%06d.mkv");
    let mic = cfg
        .microphone_device
        .as_deref()
        .filter(|s| !s.trim().is_empty());
    let (audio_ready_tx, audio_ready_rx) = mpsc::sync_channel(1);
    let mut cmd = cfg.command();
    cmd.args(["-hide_banner", "-loglevel", "error", "-xerror", "-y"]);
    cmd.args([
        "-f",
        "lavfi",
        "-i",
        &format!("ddagrab=output_idx={output}:framerate={}", cfg.framerate),
    ]);
    let mut next_input = 1;
    let system_input = if cfg.system_audio {
        cmd.args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-i", "pipe:0"]);
        let index = next_input;
        next_input += 1;
        Some(index)
    } else {
        None
    };
    let microphone_input = if let Some(device) = mic {
        cmd.args(["-f", "dshow", "-i", &format!("audio={device}")]);
        let index = next_input;
        Some(index)
    } else {
        None
    };
    cmd.args(["-map", "0:v:0"]);
    match (system_input, microphone_input) {
        (Some(system), Some(microphone)) => {
            cmd.args([
                "-filter_complex",
                &format!("[{system}:a][{microphone}:a]amix=inputs=2:duration=longest:dropout_transition=0[a]"),
                "-map",
                "[a]",
            ]);
        }
        (Some(input), None) | (None, Some(input)) => {
            cmd.args(["-map", &format!("{input}:a:0")]);
        }
        (None, None) => {}
    }
    let convert = if cfg.encoder == "h264_amf" {
        "vpp_amf=format=nv12:color_profile=bt709:out_color_range=studio,setparams=range=limited:colorspace=bt709"
    } else {
        "hwdownload,format=bgra,format=nv12"
    };
    cmd.args([
        "-vf",
        convert,
        "-fps_mode",
        "cfr",
        "-c:v",
        &cfg.encoder,
        "-b:v",
        &cfg.bitrate,
        "-g",
        &(cfg.framerate * cfg.segment_seconds as u32).to_string(),
        "-force_key_frames",
        &format!("expr:gte(t,n_forced*{})", cfg.segment_seconds),
    ]);
    if cfg.system_audio || mic.is_some() {
        cmd.args(["-c:a", "aac", "-b:a", "160k"]);
    }
    cmd.args([
        "-f",
        "segment",
        "-segment_time",
        &cfg.segment_seconds.to_string(),
        "-reset_timestamps",
        "1",
        "-segment_format",
        "matroska",
        "-segment_start_number",
        "0",
    ])
    .arg(pattern);
    let process = cmd
        .stdin(if cfg.system_audio {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(cfg.ring_dir().join("capture.log"))?)
        .spawn()?;
    let (cancel, shutdown) = mpsc::channel();
    let mut child = Capture {
        cancel,
        process,
        audio: None,
    };
    if cfg.system_audio {
        let Some(mut input) = child.process.stdin.take() else {
            stop(child);
            return Err("FFmpeg audio pipe unavailable".into());
        };
        let audio = thread::Builder::new()
            .name("audio-loopback".into())
            .spawn(move || {
                let result = (|| -> Result<(), Box<dyn Error + Send + Sync>> {
                    initialize_mta().ok()?;
                    struct Apartment;
                    impl Drop for Apartment {
                        fn drop(&mut self) {
                            unsafe { windows_sys::Win32::System::Com::CoUninitialize() };
                        }
                    }
                    let _apartment = Apartment;
                    let device = DeviceEnumerator::new()?.get_default_device(Direction::Render)?;
                    let mut client = device.get_iaudioclient()?;
                    let format = client.get_mixformat()?;
                    let sample_type = format.get_subformat()?;
                    let bits = format.get_bitspersample();
                    let raw = match (sample_type, bits) {
                        (SampleType::Float, 32) => "f32le",
                        (SampleType::Int, 16) => "s16le",
                        (SampleType::Int, 32) => "s32le",
                        _ => {
                            return Err(format!(
                                "unsupported WASAPI mix format: {sample_type:?}/{bits} bits"
                            )
                            .into())
                        }
                    };
                    let channels = format.get_nchannels();
                    let rate = format.get_samplespersec();
                    let (period, _) = client.get_device_period()?;
                    client.initialize_client(
                        &format,
                        Direction::Capture,
                        StreamMode::EventsShared {
                            autoconvert: false,
                            buffer_duration_hns: period,
                        },
                        None,
                    )?;
                    let capture = client.get_audiocaptureclient()?;
                    let event = client.set_get_eventhandle()?;
                    let mut samples = VecDeque::new();
                    client.start_stream()?;
                    let started = Instant::now();
                    let mut frames = 0;
                    audio_ready_tx
                        .send(Ok((raw.to_string(), rate, channels)))
                        .ok();
                    let stream_result = (|| -> Result<(), Box<dyn Error + Send + Sync>> {
                        loop {
                            if shutdown.try_recv().is_ok() {
                                return Ok(());
                            }
                            capture.read_from_device_to_deque(&mut samples)?;
                            if !samples.is_empty() {
                                let (first, second) = samples.as_slices();
                                input.write_all(first)?;
                                input.write_all(second)?;
                                frames += samples.len() as u64 / 8;
                                samples.clear();
                                continue;
                            }
                            // An idle loopback device can stop sending packets altogether.
                            if needs_silence(started.elapsed(), frames) {
                                input.write_all(&[0; 480 * 8])?;
                                frames += 480;
                                continue;
                            }
                            // Wake on each WASAPI packet instead of polling faster than timer resolution.
                            let _ = event.wait_for_event(10);
                        }
                    })();
                    let _ = client.stop_stream();
                    stream_result
                })();
                if let Err(error) = result {
                    let _ = audio_ready_tx.send(Err(error.to_string()));
                    eprintln!("WASAPI loopback stopped: {error}");
                }
            });
        child.audio = match audio {
            Ok(handle) => Some(handle),
            Err(error) => {
                stop(child);
                return Err(error.into());
            }
        };
        match audio_ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok((raw, rate, channels))) if raw == "f32le" && rate == 48000 && channels == 2 => {}
            Ok(Ok((raw, rate, channels))) => {
                stop(child);
                return Err(format!("WASAPI mix format {raw}/{rate}Hz/{channels}ch is not supported by the FFmpeg input setup").into());
            }
            Ok(Err(error)) => {
                stop(child);
                return Err(error.into());
            }
            Err(error) => {
                stop(child);
                return Err(error.into());
            }
        }
    }
    Ok(child)
}

fn needs_silence(elapsed: Duration, frames: u64) -> bool {
    // Allow 30 ms of scheduling jitter before padding a 10 ms stereo f32 packet.
    elapsed.as_millis() as u64 * 48 >= frames + 4 * 480
}

#[test]
fn silence_follows_the_clock_without_doubling_real_audio() {
    let elapsed = Duration::from_secs(1);
    assert!(!needs_silence(elapsed, 48_000));
    assert!(!needs_silence(elapsed, 47_040));
    assert!(needs_silence(elapsed, 46_080));
    assert!(!needs_silence(elapsed, 46_560));
}

pub fn is_running(child: &mut Capture) -> bool {
    matches!(child.process.try_wait(), Ok(None))
        && !child.audio.as_ref().is_some_and(|h| h.is_finished())
}

pub fn stop(mut child: Capture) {
    let _ = child.cancel.send(());
    if let Some(audio) = child.audio.take() {
        // Let WASAPI stop before disconnecting the pipe. A stalled encoder can block write_all.
        let deadline = std::time::Instant::now() + Duration::from_millis(500);
        while !audio.is_finished() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        if !audio.is_finished() {
            let _ = child.process.kill();
        }
        let _ = audio.join();
    }
    let _ = child.process.kill();
    let _ = child.process.wait();
}
