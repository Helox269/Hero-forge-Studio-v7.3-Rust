//! KoboldCpp Sequential One-Phase-At-A-Time Runtime (HP Victus 15 Tuned, v7.3).
//! Enforces strict memory swapping: LLM -> stop -> SD -> stop -> TTS -> stop,
//! all inside ManagedSubprocess (Windows Job Object KILL_ON_JOB_CLOSE).

use crate::downloader::find_model_spec;
use crate::hardware::{
    atomic_write_bytes, find_binary, get_free_ram_gb, get_recommended_threads, is_port_open,
    models_dir, ManagedSubprocess,
};
use crate::rig_slicer::validate_generated_png;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const DEFAULT_KOBOLD_HOST: &str = "127.0.0.1";
pub const DEFAULT_KOBOLD_PORT: u16 = 5001;

pub fn resolve_model(model_id: &str, dir: &Path) -> Option<PathBuf> {
    let spec = find_model_spec(model_id)?;
    let p = dir.join(spec.filename);
    if fs::metadata(&p).map(|m| m.is_file() && m.len() > 1024).unwrap_or(false) {
        Some(p)
    } else {
        None
    }
}

/// Exact HP Victus RX 6500M Vulkan flags for Qwen3.5-4B Q4_K_M.
pub fn build_llm_flags(model_path: &Path, port: u16, threads: usize) -> Vec<String> {
    vec![
        "--model".to_string(),
        model_path.to_string_lossy().to_string(),
        "--usevulkan".to_string(),
        "--gpulayers".to_string(),
        "99".to_string(),
        "--contextsize".to_string(),
        "4096".to_string(),
        "--flashattention".to_string(),
        "--threads".to_string(),
        threads.to_string(),
        "--port".to_string(),
        port.to_string(),
        "--skiplauncher".to_string(),
        "--quiet".to_string(),
    ]
}

/// Exact HP Victus 4GB VRAM flags for SD 1.5 Q8_0 + 4-step LCM-LoRA + TAESD.
pub fn build_sd_flags(
    sd_model_path: &Path,
    lora_path: Option<&Path>,
    taesd_path: Option<&Path>,
    port: u16,
    threads: usize,
) -> Vec<String> {
    let mut args = vec![
        "--sdmodel".to_string(),
        sd_model_path.to_string_lossy().to_string(),
        "--usevulkan".to_string(),
        "--sdoffloadcpu".to_string(),
        "--sdvaecpu".to_string(),
        "--sdthreads".to_string(),
        threads.to_string(),
        "--port".to_string(),
        port.to_string(),
        "--skiplauncher".to_string(),
        "--quiet".to_string(),
    ];
    if let Some(lp) = lora_path {
        if lp.is_file() {
            args.push("--sdlora".to_string());
            args.push(lp.to_string_lossy().to_string());
            args.push("--sdloramult".to_string());
            args.push("1.0".to_string());
        }
    }
    if let Some(tp) = taesd_path {
        if tp.is_file() {
            args.push("--sdvae".to_string());
            args.push(tp.to_string_lossy().to_string());
        }
    }
    args
}

/// Exact Victus CPU-safe flags for Kokoro-82M or Qwen3-TTS (zero PyTorch).
pub fn build_tts_flags(
    tts_model_path: &Path,
    wavtokenizer_path: Option<&Path>,
    tts_dir: Option<&Path>,
    port: u16,
    threads: usize,
) -> Vec<String> {
    let mut args = vec![
        "--ttsmodel".to_string(),
        tts_model_path.to_string_lossy().to_string(),
        "--threads".to_string(),
        threads.to_string(),
        "--port".to_string(),
        port.to_string(),
        "--skiplauncher".to_string(),
        "--quiet".to_string(),
    ];
    if let Some(wt) = wavtokenizer_path {
        if wt.is_file() {
            args.push("--ttswavtokenizer".to_string());
            args.push(wt.to_string_lossy().to_string());
        }
    }
    if let Some(td) = tts_dir {
        let _ = fs::create_dir_all(td);
        args.push("--ttsdir".to_string());
        args.push(td.to_string_lossy().to_string());
    }
    args
}

pub struct KoboldPhaseRunner {
    pub exe_path: Option<PathBuf>,
    pub models_dir: PathBuf,
    pub host: String,
    pub port: u16,
}

impl KoboldPhaseRunner {
    pub fn default_runner() -> Self {
        Self {
            exe_path: find_binary("koboldcpp-nocuda"),
            models_dir: models_dir(),
            host: DEFAULT_KOBOLD_HOST.to_string(),
            port: DEFAULT_KOBOLD_PORT,
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }

    pub fn available_phases(&self) -> Value {
        let has_exe = self
            .exe_path
            .as_ref()
            .map(|p| p.is_file())
            .unwrap_or(false);
        json!({
            "llm": has_exe && resolve_model("qwen35_4b", &self.models_dir).is_some(),
            "sd": has_exe && resolve_model("sd15_q8", &self.models_dir).is_some(),
            "tts_qwen": has_exe
                && resolve_model("qwen3_tts_06b", &self.models_dir).is_some()
                && resolve_model("qwen3_tts_tok", &self.models_dir).is_some(),
            "tts_kokoro": has_exe && resolve_model("kokoro_q4", &self.models_dir).is_some(),
        })
    }

    fn wait_ready(&self, mp: &mut ManagedSubprocess, timeout_sec: u64) -> bool {
        let start = Instant::now();
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .ok();
        while start.elapsed().as_secs() < timeout_sec {
            // Abort immediately if KoboldCpp exited/crashed on startup instead of waiting 45s
            if let Some(child) = mp.child.as_mut() {
                if let Ok(Some(_status)) = child.try_wait() {
                    return false;
                }
            }
            if is_port_open(&self.host, self.port, 250) {
                if let Some(ref c) = client {
                    if let Ok(r) = c.get(format!("{}/api/v1/model", self.base_url())).send() {
                        if r.status().as_u16() < 500 {
                            return true;
                        }
                    }
                } else {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        false
    }

    fn wait_port_closed(&self, timeout_sec: u64) {
        let start = Instant::now();
        while start.elapsed().as_secs() < timeout_sec {
            if !is_port_open(&self.host, self.port, 150) {
                return;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    fn build_args(&self, phase: &str, tts_dir: Option<&Path>) -> Option<Vec<String>> {
        let threads = get_recommended_threads();
        match phase {
            "llm" => {
                let m = resolve_model("qwen35_4b", &self.models_dir)?;
                Some(build_llm_flags(&m, self.port, threads))
            }
            "sd" => {
                let m = resolve_model("sd15_q8", &self.models_dir)?;
                let lora = resolve_model("lcm_lora_sd15", &self.models_dir);
                let taesd = resolve_model("taesd_sd15", &self.models_dir);
                Some(build_sd_flags(
                    &m,
                    lora.as_deref(),
                    taesd.as_deref(),
                    self.port,
                    threads,
                ))
            }
            "tts" => {
                if let (Some(qm), Some(qt)) = (
                    resolve_model("qwen3_tts_06b", &self.models_dir),
                    resolve_model("qwen3_tts_tok", &self.models_dir),
                ) {
                    Some(build_tts_flags(&qm, Some(&qt), tts_dir, self.port, threads))
                } else {
                    let km = resolve_model("kokoro_q4", &self.models_dir)?;
                    Some(build_tts_flags(&km, None, tts_dir, self.port, threads))
                }
            }
            _ => None,
        }
    }

    /// Execute closure with a single KoboldCpp phase running, strictly stopping it afterwards.
    pub fn with_phase<T, F>(&self, phase: &str, tts_dir: Option<&Path>, f: F) -> T
    where
        F: FnOnce(Option<&str>) -> T,
    {
        let base = self.base_url();
        if is_port_open(&self.host, self.port, 200) {
            return f(Some(&base));
        }

        if get_free_ram_gb() < 0.8 {
            return f(None);
        }

        let Some(ref exe) = self.exe_path else {
            return f(None);
        };
        if !exe.is_file() {
            return f(None);
        }
        let Some(args) = self.build_args(phase, tts_dir) else {
            return f(None);
        };

        // capture_stderr = false prevents Windows 4KB pipe buffer deadlocks on verbose KoboldCpp output
        let Ok(mut mp) = ManagedSubprocess::spawn(exe, &args, None, false, false) else {
            return f(None);
        };

        if !self.wait_ready(&mut mp, 45) {
            mp.stop();
            return f(None);
        }

        let out = f(Some(&base));
        mp.stop();
        self.wait_port_closed(6);
        out
    }
}

/// Generate a comic plate via KoboldCpp SD 1.5 endpoint (prompt capped <58 words),
/// rejecting blank/NaN images and retrying up to 3x.
pub fn generate_sd_image(
    kobold_url: &str,
    prompt: &str,
    out_png: &Path,
    width: u32,
    height: u32,
    steps: u32,
) -> Option<PathBuf> {
    let trimmed: String = prompt
        .split_whitespace()
        .take(58)
        .collect::<Vec<_>>()
        .join(" ");

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(90))
        .build()
        .ok()?;

    for attempt in 0..3u64 {
        let payload = json!({
            "prompt": trimmed,
            "negative_prompt": "3d render, photorealistic, blurry, watermark, text, deformed, extra limbs",
            "width": width,
            "height": height,
            "steps": steps,
            "cfg_scale": 1.5,
            "seed": 4201 + attempt * 997
        });
        let resp = match client
            .post(format!("{}/sdapi/v1/txt2img", kobold_url))
            .json(&payload)
            .send()
        {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        let data: Value = match resp.json() {
            Ok(v) => v,
            Err(_) => continue,
        };
        let Some(b64_raw) = data.pointer("/images/0").and_then(|v| v.as_str()) else {
            continue;
        };
        let b64 = b64_raw.rsplit(',').next().unwrap_or(b64_raw);
        let Ok(bytes) = STANDARD.decode(b64) else {
            continue;
        };
        if atomic_write_bytes(out_png, &bytes).is_err() {
            continue;
        }
        if validate_generated_png(out_png, 2500, 4.0).is_ok() {
            return Some(out_png.to_path_buf());
        }
        let _ = fs::remove_file(out_png);
    }
    None
}
