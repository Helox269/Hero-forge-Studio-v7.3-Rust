//! 1-Click Resumable Portable Binary & Verified Hugging Face Model Downloader (v7.3).

use crate::hardware::{engines_dir, get_free_disk_gb, models_dir};
use serde::Serialize;
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
pub struct EngineSpec {
    pub key: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    pub kind: &'static str,
    pub target: &'static str,
    pub size_hint: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelSpec {
    pub id: &'static str,
    pub group: &'static str,
    pub role: &'static str,
    pub name: &'static str,
    pub filename: &'static str,
    pub url: &'static str,
    pub size_mb: u64,
    pub license: &'static str,
    pub note: &'static str,
}

pub const PORTABLE_ENGINES: &[EngineSpec] = &[
    EngineSpec {
        key: "koboldcpp",
        name: "KoboldCpp (Vulkan Unified AI)",
        url: "https://github.com/LostRuins/koboldcpp/releases/latest/download/koboldcpp-nocuda.exe",
        kind: "exe",
        target: "koboldcpp-nocuda.exe",
        size_hint: "~45 MB",
    },
    EngineSpec {
        key: "rhubarb",
        name: "Rhubarb Lip Sync v1.14.0",
        url: "https://github.com/DanielSWolf/rhubarb-lip-sync/releases/download/v1.14.0/Rhubarb-Lip-Sync-1.14.0-Windows.zip",
        kind: "zip",
        target: "rhubarb",
        size_hint: "~83 MB",
    },
    EngineSpec {
        key: "realesrgan",
        name: "Real-ESRGAN ncnn-vulkan v0.2.0",
        url: "https://github.com/xinntao/Real-ESRGAN-ncnn-vulkan/releases/download/v0.2.0/realesrgan-ncnn-vulkan-v0.2.0-windows.zip",
        kind: "zip",
        target: "realesrgan",
        size_hint: "~2 MB",
    },
    EngineSpec {
        key: "ffmpeg",
        name: "FFmpeg Static Win64 GPL",
        url: "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
        kind: "zip_bin",
        target: "ffmpeg.exe",
        size_hint: "~130 MB",
    },
];

pub const MODEL_CATALOG: &[ModelSpec] = &[
    ModelSpec {
        id: "qwen35_4b",
        group: "core",
        role: "llm",
        name: "Qwen3.5-4B Q4_K_M (Story Director)",
        filename: "Qwen3.5-4B-Q4_K_M.gguf",
        url: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/main/Qwen3.5-4B-Q4_K_M.gguf",
        size_mb: 2710,
        license: "Apache-2.0",
        note: "Fits 100% inside RX 6500M 4GB VRAM with --flashattention and enable_thinking=false",
    },
    ModelSpec {
        id: "sd15_q8",
        group: "core",
        role: "sd_base",
        name: "Stable Diffusion 1.5 Pruned Q8_0 (GGUF)",
        filename: "stable-diffusion-v1-5-pruned-emaonly-Q8_0.gguf",
        url: "https://huggingface.co/second-state/stable-diffusion-v1-5-GGUF/resolve/main/stable-diffusion-v1-5-pruned-emaonly-Q8_0.gguf",
        size_mb: 1760,
        license: "CreativeML OpenRAIL-M",
        note: "Compact 1.76 GB GGUF for comic hero A-poses & 768x432 backdrops on 4GB VRAM",
    },
    ModelSpec {
        id: "lcm_lora_sd15",
        group: "core",
        role: "sd_lora",
        name: "LCM-LoRA SD 1.5 (4-Step Turbo Speedup)",
        filename: "lcm-lora-sdv1-5.safetensors",
        url: "https://huggingface.co/latent-consistency/lcm-lora-sdv1-5/resolve/main/pytorch_lora_weights.safetensors",
        size_mb: 135,
        license: "Apache-2.0",
        note: "Cuts SD 1.5 generation from 25 steps down to 4 steps (~2-4 seconds on RX 6500M)",
    },
    ModelSpec {
        id: "taesd_sd15",
        group: "core",
        role: "sd_taesd",
        name: "TAESD Tiny AutoEncoder Decoder (SD 1.5)",
        filename: "taesd_decoder.safetensors",
        url: "https://huggingface.co/madebyollin/taesd/resolve/main/taesd_decoder.safetensors",
        size_mb: 5,
        license: "MIT",
        note: "Saves ~1.5 GB VRAM and speeds up VAE decoding by 4x on 4GB laptops",
    },
    ModelSpec {
        id: "kokoro_q4",
        group: "core",
        role: "tts_kokoro",
        name: "Kokoro TTS Q4 (Fast CPU Cast, Zero Tokenizer)",
        filename: "Kokoro_no_espeak_Q4.gguf",
        url: "https://huggingface.co/koboldcpp/tts/resolve/main/Kokoro_no_espeak_Q4.gguf",
        size_mb: 198,
        license: "Apache-2.0",
        note: "198 MB fast commercial-safe voices with zero external wavtokenizer needed",
    },
    ModelSpec {
        id: "qwen3_tts_06b",
        group: "optional",
        role: "tts_qwen",
        name: "Qwen3-TTS 0.6B Q8_0 (Optional Voice Cloner)",
        filename: "qwen3-tts-0.6b-q8_0.gguf",
        url: "https://huggingface.co/koboldcpp/tts/resolve/main/qwen3-tts-0.6b-q8_0.gguf",
        size_mb: 1340,
        license: "Apache-2.0",
        note: "Optional voice cloning + prompt-guided acting (pair with Qwen3-TTS Tokenizer)",
    },
    ModelSpec {
        id: "qwen3_tts_tok",
        group: "optional",
        role: "tts_qwen_tok",
        name: "Qwen3-TTS Tokenizer Q8_0 (Required for Qwen3-TTS)",
        filename: "qwen3-tts-tokenizer-q8_0.gguf",
        url: "https://huggingface.co/koboldcpp/tts/resolve/main/qwen3-tts-tokenizer-q8_0.gguf",
        size_mb: 273,
        license: "Apache-2.0",
        note: "Companion wavtokenizer GGUF for Qwen3-TTS 0.6B",
    },
];

pub fn find_model_spec(model_id: &str) -> Option<&'static ModelSpec> {
    MODEL_CATALOG.iter().find(|m| m.id == model_id)
}

pub fn find_engine_spec(key: &str) -> Option<&'static EngineSpec> {
    PORTABLE_ENGINES.iter().find(|e| e.key == key)
}

pub fn portable_engines_json() -> Value {
    let mut map = serde_json::Map::new();
    for e in PORTABLE_ENGINES {
        map.insert(
            e.key.to_string(),
            json!({
                "name": e.name,
                "url": e.url,
                "type": e.kind,
                "target": e.target,
                "size_hint": e.size_hint,
            }),
        );
    }
    Value::Object(map)
}

pub fn get_model_status(dir: &Path) -> Value {
    let _ = fs::create_dir_all(dir);
    let mut items = Vec::new();
    let mut core_mb = 0u64;
    let mut opt_mb = 0u64;

    for spec in MODEL_CATALOG {
        let p = dir.join(spec.filename);
        let meta = fs::metadata(&p).ok();
        let installed = meta.as_ref().map(|m| m.is_file() && m.len() > 1024).unwrap_or(false);
        let actual_mb = if installed {
            let mb = meta.unwrap().len() as f64 / (1024.0 * 1024.0);
            (mb * 10.0).round() / 10.0
        } else {
            0.0
        };
        if spec.group == "core" {
            core_mb += spec.size_mb;
        } else {
            opt_mb += spec.size_mb;
        }
        items.push(json!({
            "id": spec.id,
            "group": spec.group,
            "role": spec.role,
            "name": spec.name,
            "filename": spec.filename,
            "url": spec.url,
            "size_mb": spec.size_mb,
            "license": spec.license,
            "note": spec.note,
            "installed": installed,
            "actual_mb": actual_mb,
            "local_path": p.to_string_lossy(),
        }));
    }

    let core_total_gb = ((core_mb as f64 / 1024.0) * 100.0).round() / 100.0;
    let optional_total_gb = ((opt_mb as f64 / 1024.0) * 100.0).round() / 100.0;

    json!({
        "models": items,
        "core_total_gb": core_total_gb,
        "optional_total_gb": optional_total_gb,
        "free_disk_gb": get_free_disk_gb(dir),
    })
}

pub fn check_disk_space_for_mb(required_mb: f64, target_dir: &Path, safety_gb: f64) -> Result<String, String> {
    let free_gb = get_free_disk_gb(target_dir);
    let needed_gb = (((required_mb * 1.15) / 1024.0 + safety_gb) * 100.0).round() / 100.0;
    if free_gb < needed_gb {
        Err(format!(
            "Insufficient disk space: {:.2} GB free, need at least {:.2} GB (including safety margin).",
            free_gb, needed_gb
        ))
    } else {
        Ok(format!(
            "Disk check OK ({:.2} GB free, need {:.2} GB).",
            free_gb, needed_gb
        ))
    }
}

pub fn download_file_resumable<F>(url: &str, dest: &Path, mut progress_cb: F) -> Result<PathBuf, String>
where
    F: FnMut(u64, u64),
{
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let part = PathBuf::from(format!("{}.part", dest.display()));
    let mut existing = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);

    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .user_agent("HeroForge-Studio/7.3-Rust")
        .build()
        .map_err(|e| e.to_string())?;

    let mut req = client.get(url);
    if existing > 0 {
        req = req.header("Range", format!("bytes={}-", existing));
    }

    let mut resp = req.send().map_err(|e| format!("HTTP request failed: {}", e))?;
    let status = resp.status().as_u16();
    if status == 416 {
        if dest.exists() {
            let _ = fs::remove_file(dest);
        }
        fs::rename(&part, dest).map_err(|e| e.to_string())?;
        return Ok(dest.to_path_buf());
    }
    if !(200..300).contains(&status) {
        return Err(format!("HTTP error {} downloading {}", status, url));
    }

    let append = status == 206;
    if !append {
        existing = 0;
    }

    let content_len = resp.content_length().unwrap_or(0);
    let total = if content_len > 0 {
        content_len + existing
    } else {
        0
    };

    let mut file = if append {
        OpenOptions::new().create(true).append(true).open(&part)
    } else {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&part)
    }
    .map_err(|e| e.to_string())?;

    let mut downloaded = existing;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = resp.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        downloaded += n as u64;
        progress_cb(downloaded, total);
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&part, dest).map_err(|e| e.to_string())?;
    Ok(dest.to_path_buf())
}

pub fn download_model<F>(model_id: &str, mut status_cb: F) -> Result<PathBuf, String>
where
    F: FnMut(String, i64),
{
    let spec = find_model_spec(model_id).ok_or_else(|| format!("Unknown model_id: {}", model_id))?;
    let dir = models_dir();
    check_disk_space_for_mb(spec.size_mb as f64, &dir, 1.0)?;

    let dest = dir.join(spec.filename);
    if fs::metadata(&dest).map(|m| m.is_file() && m.len() > 1024).unwrap_or(false) {
        status_cb(format!("{} already installed.", spec.name), 100);
        return Ok(dest);
    }

    let size_mb = spec.size_mb;
    let name = spec.name;
    download_file_resumable(spec.url, &dest, |done, total| {
        let denom = if total > 0 {
            total
        } else {
            size_mb * 1024 * 1024
        };
        let pct = ((done as f64 / denom.max(1) as f64) * 99.0).min(99.0) as i64;
        status_cb(
            format!("Downloading {} ({} / {} MB)...", name, done / (1024 * 1024), size_mb),
            pct,
        );
    })?;

    status_cb(format!("Installed {}", spec.name), 100);
    Ok(dest)
}

pub fn install_engine<F>(engine_key: &str, mut status_cb: F) -> Result<PathBuf, String>
where
    F: FnMut(String, i64),
{
    let spec = find_engine_spec(engine_key).ok_or_else(|| format!("Unknown engine: {}", engine_key))?;
    let dir = engines_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    check_disk_space_for_mb(250.0, &dir, 0.5)?;

    let name = spec.name;
    if spec.kind == "exe" {
        let target = dir.join(spec.target);
        download_file_resumable(spec.url, &target, |done, total| {
            let pct = if total > 0 {
                ((done as f64 / total as f64) * 95.0).min(95.0) as i64
            } else {
                50
            };
            status_cb(format!("Downloading {} ({} MB)...", name, done / (1024 * 1024)), pct);
        })?;
        status_cb(format!("Installed {}", spec.name), 100);
        return Ok(target);
    }

    let zip_path = dir.join(format!("_{}.zip", engine_key));
    download_file_resumable(spec.url, &zip_path, |done, total| {
        let pct = if total > 0 {
            ((done as f64 / total as f64) * 95.0).min(95.0) as i64
        } else {
            50
        };
        status_cb(format!("Downloading {} ({} MB)...", name, done / (1024 * 1024)), pct);
    })?;

    status_cb(format!("Extracting {}...", spec.name), 97);
    let file = fs::File::open(&zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;

    if spec.kind == "zip_bin" {
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            let base = Path::new(entry.name())
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if base == "ffmpeg.exe" || base == "ffprobe.exe" {
                let out_p = dir.join(&base);
                let mut out_f = fs::File::create(&out_p).map_err(|e| e.to_string())?;
                std::io::copy(&mut entry, &mut out_f).map_err(|e| e.to_string())?;
            }
        }
        drop(archive);
        let _ = fs::remove_file(&zip_path);
        status_cb(format!("Installed {}", spec.name), 100);
        return Ok(dir.join("ffmpeg.exe"));
    }

    let extract_dir = dir.join(spec.target);
    fs::create_dir_all(&extract_dir).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_p = extract_dir.join(rel);
        if entry.is_dir() {
            let _ = fs::create_dir_all(&out_p);
        } else {
            if let Some(parent) = out_p.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let mut out_f = fs::File::create(&out_p).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out_f).map_err(|e| e.to_string())?;
        }
    }
    drop(archive);
    let _ = fs::remove_file(&zip_path);
    status_cb(format!("Installed {}", spec.name), 100);
    Ok(extract_dir)
}
