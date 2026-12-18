//! Prompt-to-Voice Designer, Hero Voice FX Rack, Rhubarb Lip-Sync,
//! and 24fps Voice-First X-Sheet Compiler (v7.3 Native Rust).

use crate::db::{Hero, UniverseDB};
use crate::director::{get_recipe, MovieStoryboard};
use crate::hardware::{atomic_write_bytes, atomic_write_json, find_binary, hidden_command, models_dir};
use crate::kobold_runtime::resolve_model;
use crate::rig_runtime::normalize_hero_rig;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const SAMPLE_RATE: u32 = 48_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MouthCue {
    pub start: f64,
    pub end: f64,
    pub value: String,
}

pub fn voice_fx_filter(preset: &str) -> &'static str {
    match preset {
        "helmet_comms" => "highpass=f=320,lowpass=f=3200,acompressor=threshold=-16dB:ratio=4,aecho=0.8:0.7:18:0.25",
        "robot_ai" => "asetrate=48000*0.92,aresample=48000,aecho=0.8:0.88:12|24:0.4|0.3,highpass=f=220",
        "monster_villain" => "asetrate=48000*0.78,aresample=48000,bass=g=8,aecho=0.8:0.85:45:0.35",
        "cosmic_echo" => "aecho=0.8:0.9:60|120:0.45|0.30,treble=g=4",
        _ => "anull",
    }
}

pub fn pick_kokoro_voice(hero: &Hero) -> &'static str {
    let prompt = hero.voice_prompt.to_lowercase();
    let pitch = hero.pitch_hz;
    if prompt.contains("hindi") || prompt.contains("indian") {
        return if prompt.contains("female") || pitch > 165.0 {
            "hf_alpha"
        } else {
            "hm_omega"
        };
    }
    if prompt.contains("female")
        || prompt.contains("woman")
        || prompt.contains("alto")
        || pitch > 165.0
    {
        return if prompt.contains("sarcastic") {
            "af_bella"
        } else {
            "af_heart"
        };
    }
    if hero.role == "villain" || prompt.contains("menacing") || prompt.contains("robot") {
        return "bm_george";
    }
    if pitch < 118.0 {
        "am_adam"
    } else {
        "am_michael"
    }
}

/// Audio cache hash ignores recipe/camera swaps so swapping a shot recipe reuses cached audio instantly.
pub fn compute_shot_audio_hash(
    speaker_id: &str,
    emotion: &str,
    dialogue: &str,
    voice_fx: &str,
    engine_tag: &str,
) -> String {
    let key = format!("{}|{}|{}|{}|{}", speaker_id, emotion, dialogue, voice_fx, engine_tag);
    let mut hasher = Sha256::new();
    hasher.update(key.as_bytes());
    let digest = hex::encode(hasher.finalize());
    digest.chars().take(16).collect()
}

pub fn write_wav_pcm16(path: &Path, samples: &[f32], sr: u32) -> Result<PathBuf, String> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&riff_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    buf.extend_from_slice(&1u16.to_le_bytes()); // Mono
    buf.extend_from_slice(&sr.to_le_bytes());
    buf.extend_from_slice(&(sr * 2).to_le_bytes()); // Byte rate
    buf.extend_from_slice(&2u16.to_le_bytes()); // Block align
    buf.extend_from_slice(&16u16.to_le_bytes()); // Bits per sample
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        let clamped = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
        let pcm = (clamped * 32767.0) as i16;
        buf.extend_from_slice(&pcm.to_le_bytes());
    }
    atomic_write_bytes(path, &buf).map_err(|e| e.to_string())?;
    Ok(path.to_path_buf())
}

pub fn read_wav_mono(path: &Path) -> Result<(Vec<f32>, u32), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Invalid WAV header".to_string());
    }
    let mut pos = 12usize;
    let mut channels = 1u16;
    let mut sample_rate = SAMPLE_RATE;
    let mut bits_per_sample = 16u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let chunk_id = &bytes[pos..pos + 4];
        let chunk_size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        pos += 8;
        if chunk_id == b"data" {
            // Clamp end to bytes.len() so streaming WAV headers (0xFFFFFFFF size) decode cleanly
            let end = pos.saturating_add(chunk_size).min(bytes.len());
            data_slice = Some(&bytes[pos..end]);
            break;
        }
        if pos.saturating_add(chunk_size) > bytes.len() {
            break;
        }
        if chunk_id == b"fmt " && chunk_size >= 16 {
            channels = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]);
            sample_rate = u32::from_le_bytes([
                bytes[pos + 4],
                bytes[pos + 5],
                bytes[pos + 6],
                bytes[pos + 7],
            ]);
            bits_per_sample = u16::from_le_bytes([bytes[pos + 14], bytes[pos + 15]]);
        }
        pos = pos.saturating_add(chunk_size).saturating_add(chunk_size % 2);
    }

    let raw = data_slice.ok_or_else(|| "Missing WAV data chunk".to_string())?;
    let ch = channels.max(1) as usize;
    let mut out = Vec::new();
    if bits_per_sample == 16 {
        let frame_bytes = 2 * ch;
        for frame in raw.chunks_exact(frame_bytes) {
            let mut sum = 0.0f32;
            for c in 0..ch {
                let s = i16::from_le_bytes([frame[c * 2], frame[c * 2 + 1]]) as f32 / 32768.0;
                sum += s;
            }
            out.push(sum / ch as f32);
        }
    } else {
        for frame in raw.chunks_exact(ch) {
            let mut sum = 0.0f32;
            for &b in frame {
                sum += (b as f32 - 128.0) / 128.0;
            }
            out.push(sum / ch as f32);
        }
    }
    Ok((out, sample_rate.max(8000)))
}

pub fn get_wav_duration(path: &Path) -> f64 {
    match read_wav_mono(path) {
        Ok((samples, sr)) => (samples.len() as f64 / sr as f64).max(0.4),
        Err(_) => 2.0,
    }
}

fn try_kobold_tts(text: &str, hero: &Hero, out_wav: &Path, kobold_url: &str) -> bool {
    // Only pass custom voice seed stem when Qwen3-TTS cloner is active; Kokoro uses speaker presets
    let mdir = models_dir();
    let qwen_tts_active =
        resolve_model("qwen3_tts_06b", &mdir).is_some() && resolve_model("qwen3_tts_tok", &mdir).is_some();
    let voice_name = if qwen_tts_active
        && !hero.locked_voice_seed.is_empty()
        && Path::new(&hero.locked_voice_seed).is_file()
    {
        Path::new(&hero.locked_voice_seed)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_else(|| pick_kokoro_voice(hero))
            .to_string()
    } else {
        pick_kokoro_voice(hero).to_string()
    };

    let payload = json!({
        "model": "tts-1",
        "input": text,
        "voice": voice_name,
        "instructions": hero.voice_prompt,
        "response_format": "wav",
    });

    let Ok(client) = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
    else {
        return false;
    };

    if let Ok(resp) = client
        .post(format!("{}/v1/audio/speech", kobold_url))
        .json(&payload)
        .send()
    {
        if resp.status().is_success() {
            if let Ok(bytes) = resp.bytes() {
                if bytes.len() > 512 && &bytes[0..4] == b"RIFF" {
                    return atomic_write_bytes(out_wav, &bytes).is_ok();
                }
            }
        }
    }
    false
}

fn try_windows_sapi_tts(text: &str, out_wav: &Path, pitch_hz: f64) -> bool {
    if !cfg!(windows) {
        return false;
    }
    if let Some(parent) = out_wav.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    let safe_txt = text.replace(['\'', '"', '`', '$'], " ");
    let rate = if pitch_hz > 170.0 { 1 } else { 0 };
    let ps = format!(
        "Add-Type -AssemblyName System.Speech; \
         $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         $s.Rate = {}; \
         $s.SetOutputToWaveFile('{}'); \
         $s.Speak('{}'); \
         $s.Dispose();",
        rate,
        out_wav.to_string_lossy().replace('\'', "''"),
        safe_txt
    );
    if let Ok(out) = hidden_command("powershell")
        .args(["-NoProfile", "-Command", &ps])
        .output()
    {
        return out.status.success()
            && fs::metadata(out_wav).map(|m| m.len() > 1000).unwrap_or(false);
    }
    false
}

pub fn synth_procedural_comic_voice(
    text: &str,
    out_wav: &Path,
    pitch_hz: f64,
    emotion: &str,
) -> Result<PathBuf, String> {
    let words = text.split_whitespace().count().max(1);
    let dur = ((words as f64) * 0.28 + 0.45).clamp(1.3, 7.5);
    let n = (dur * SAMPLE_RATE as f64) as usize;

    let emo_pitch = match emotion {
        "angry" => 1.12,
        "menacing" => 0.84,
        "sarcastic" => 1.08,
        "shocked" => 1.18,
        _ => 1.0,
    };
    let f0_base = (pitch_hz * emo_pitch).clamp(75.0, 280.0) as f32;

    let syllables: usize = text
        .split_whitespace()
        .map(|w| (w.len() / 3).max(1))
        .sum::<usize>()
        .max(2);
    let mut env = vec![0.0f32; n];
    let seg = (n / syllables).max(1);
    for i in 0..syllables {
        let s0 = i * seg;
        let s1 = (s0 + ((seg as f32) * 0.78) as usize).min(n);
        if s1 > s0 {
            let w_len = (s1 - s0) as f32;
            for (k, slot) in env[s0..s1].iter_mut().enumerate() {
                let v = ((k as f32 / w_len) * PI).sin().max(0.0);
                *slot = v.powf(0.7);
            }
        }
    }

    let mut samples = vec![0.0f32; n];
    let mut phase = 0.0f32;
    let sr_f = SAMPLE_RATE as f32;
    let dur_f = dur as f32;
    for i in 0..n {
        let t = i as f32 / sr_f;
        let f0 = f0_base * (1.0 + 0.08 * (2.0 * PI * 1.4 * t).sin() - 0.06 * (t / dur_f));
        phase += 2.0 * PI * f0 / sr_f;
        let sig = 0.55 * phase.sin()
            + 0.28 * (2.0 * phase + 0.4).sin()
            + 0.14 * (3.0 * phase).sin()
            + 0.06 * (5.0 * phase).sin();
        samples[i] = sig * env[i] * 0.65;
    }

    write_wav_pcm16(out_wav, &samples, SAMPLE_RATE)
}

pub fn apply_voice_fx_ffmpeg(in_wav: &Path, out_wav: &Path, fx_preset: &str) -> PathBuf {
    let flt = voice_fx_filter(fx_preset);
    let Some(ffmpeg) = find_binary("ffmpeg") else {
        if in_wav != out_wav {
            if let Ok(b) = fs::read(in_wav) {
                let _ = atomic_write_bytes(out_wav, &b);
            }
        }
        return out_wav.to_path_buf();
    };
    if flt == "anull" {
        if in_wav != out_wav {
            if let Ok(b) = fs::read(in_wav) {
                let _ = atomic_write_bytes(out_wav, &b);
            }
        }
        return out_wav.to_path_buf();
    }

    let tmp = out_wav.with_extension("fx.wav");
    let res = hidden_command(ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            &in_wav.to_string_lossy(),
            "-af",
            flt,
            "-ar",
            &SAMPLE_RATE.to_string(),
            "-ac",
            "1",
            &tmp.to_string_lossy(),
        ])
        .output();

    if let Ok(out) = res {
        if out.status.success() && tmp.is_file() {
            if out_wav.exists() {
                let _ = fs::remove_file(out_wav);
            }
            if fs::rename(&tmp, out_wav).is_ok() {
                return out_wav.to_path_buf();
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    if in_wav != out_wav {
        if let Ok(b) = fs::read(in_wav) {
            let _ = atomic_write_bytes(out_wav, &b);
        }
    }
    out_wav.to_path_buf()
}

pub fn generate_hero_voice_line(
    hero: &Hero,
    text: &str,
    out_wav: &Path,
    emotion: &str,
    use_kobold_tts: bool,
    kobold_url: &str,
) -> (PathBuf, &'static str) {
    let raw_wav = out_wav.with_extension("raw.wav");
    let mut engine_tag = "procedural";
    let mut ok = false;
    if use_kobold_tts {
        ok = try_kobold_tts(text, hero, &raw_wav, kobold_url);
        if ok {
            engine_tag = "kobold_tts";
        }
    }
    if !ok {
        ok = try_windows_sapi_tts(text, &raw_wav, hero.pitch_hz);
        if ok {
            engine_tag = "sapi5";
        }
    }
    if !ok {
        let _ = synth_procedural_comic_voice(text, &raw_wav, hero.pitch_hz, emotion);
    }

    let final_path = apply_voice_fx_ffmpeg(&raw_wav, out_wav, &hero.voice_fx);
    if raw_wav != final_path {
        let _ = fs::remove_file(&raw_wav);
    }
    (final_path, engine_tag)
}

pub fn extract_visemes(wav_path: &Path, dialogue_text: &str) -> Vec<MouthCue> {
    if let Some(rhubarb) = find_binary("rhubarb") {
        if wav_path.is_file() {
            let dlg_file = wav_path.with_extension("txt");
            let out_json = wav_path.with_extension("rhubarb.json");
            let _ = fs::write(&dlg_file, dialogue_text);
            let res = hidden_command(rhubarb)
                .args([
                    "-f",
                    "json",
                    "-d",
                    &dlg_file.to_string_lossy(),
                    "-o",
                    &out_json.to_string_lossy(),
                    &wav_path.to_string_lossy(),
                ])
                .output();
            let _ = fs::remove_file(&dlg_file);
            if let Ok(out) = res {
                if out.status.success() && out_json.is_file() {
                    if let Ok(raw) = fs::read_to_string(&out_json) {
                        let _ = fs::remove_file(&out_json);
                        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                            if let Some(arr) = v.get("mouthCues") {
                                if let Ok(cues) = serde_json::from_value::<Vec<MouthCue>>(arr.clone()) {
                                    if !cues.is_empty() {
                                        return cues;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let _ = fs::remove_file(&out_json);
        }
    }

    let Ok((samples, sr)) = read_wav_mono(wav_path) else {
        return vec![MouthCue {
            start: 0.0,
            end: 1.5,
            value: "X".to_string(),
        }];
    };

    let step = (sr as usize / 12).max(1);
    let shapes = ["B", "C", "D", "E", "F", "C", "B", "D"];
    let mut cues: Vec<MouthCue> = Vec::new();
    let mut idx = 0usize;

    for start_i in (0..samples.len()).step_by(step) {
        let end_i = (start_i + step).min(samples.len());
        let chunk = &samples[start_i..end_i];
        let rms = if chunk.is_empty() {
            0.0
        } else {
            let mean_sq: f32 = chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32;
            mean_sq.sqrt()
        };
        let t0 = ((start_i as f64 / sr as f64) * 1000.0).round() / 1000.0;
        let t1 = ((end_i as f64 / sr as f64) * 1000.0).round() / 1000.0;
        let val = if rms < 0.035 {
            "X"
        } else if rms < 0.12 {
            "A"
        } else if rms > 0.30 {
            "D"
        } else {
            let s = shapes[idx % shapes.len()];
            idx += 1;
            s
        };

        if let Some(last) = cues.last_mut() {
            if last.value == val {
                last.end = t1;
                continue;
            }
        }
        cues.push(MouthCue {
            start: t0,
            end: t1,
            value: val.to_string(),
        });
    }

    if cues.is_empty() {
        cues.push(MouthCue {
            start: 0.0,
            end: 1.0,
            value: "X".to_string(),
        });
    }
    cues
}

#[allow(clippy::too_many_arguments)]
pub fn compile_single_shot_audio(
    movie_id: &str,
    shot_index: usize,
    hero: &Hero,
    recipe_id: &str,
    emotion: &str,
    dialogue: &str,
    payload_val: &Value,
    project_dir: &Path,
    db: &UniverseDB,
    use_kobold_tts: bool,
    kobold_url: &str,
) -> (PathBuf, Vec<MouthCue>, f64, bool) {
    let audio_dir = project_dir.join("audio");
    let _ = fs::create_dir_all(&audio_dir);
    let desired_engine = if use_kobold_tts { "kobold_tts" } else { "starter" };
    let content_hash = compute_shot_audio_hash(
        &hero.hero_id,
        emotion,
        dialogue,
        &hero.voice_fx,
        desired_engine,
    );

    if let Ok(Some(cached)) = db.get_cached_shot(movie_id, shot_index, &content_hash) {
        let ap = PathBuf::from(&cached.audio_path);
        if ap.is_file() {
            let vis: Vec<MouthCue> =
                serde_json::from_str(&cached.visemes_json).unwrap_or_default();
            return (ap, vis, cached.duration_sec, true);
        }
    }

    let wav_path = audio_dir.join(format!("shot_{:04}.wav", shot_index));
    let spoken = if dialogue.trim().is_empty() {
        format!("{} leaps into action!", hero.name)
    } else {
        dialogue.to_string()
    };

    let (_, actual_engine) =
        generate_hero_voice_line(hero, &spoken, &wav_path, emotion, use_kobold_tts, kobold_url);
    let voice_dur = get_wav_duration(&wav_path);
    let visemes = extract_visemes(&wav_path, dialogue);
    let vis_json = serde_json::to_string(&visemes).unwrap_or_else(|_| "[]".to_string());

    let _ = db.upsert_shot(
        movie_id,
        shot_index,
        &content_hash,
        recipe_id,
        "done",
        &wav_path.to_string_lossy(),
        &vis_json,
        voice_dur,
        &payload_val.to_string(),
        "",
        actual_engine,
    );

    (wav_path, visemes, voice_dur, false)
}

pub fn attach_normalized_rigs(heroes: &[Hero]) -> serde_json::Map<String, Value> {
    let mut map = serde_json::Map::new();
    for h in heroes {
        let mut val = json!(h);
        let rig = normalize_hero_rig(&val);
        if let Some(obj) = val.as_object_mut() {
            obj.insert("rig_data".to_string(), rig.unwrap_or(Value::Null));
        }
        map.insert(h.hero_id.clone(), val);
    }
    map
}

#[allow(clippy::too_many_arguments)]
pub fn build_voice_first_xsheet<F>(
    movie_id: &str,
    storyboard: &MovieStoryboard,
    heroes: &[Hero],
    project_dir: &Path,
    db: &UniverseDB,
    use_kobold_tts: bool,
    kobold_url: &str,
    backdrops_map: &HashMap<String, String>,
    mut progress_cb: F,
) -> Result<Value, String>
where
    F: FnMut(usize, usize),
{
    let fps = 24usize;
    let mut cursor_frame = 0usize;
    let mut xsheet_shots: Vec<Value> = Vec::new();
    let total = storyboard.shots.len();
    let enriched_heroes = attach_normalized_rigs(heroes);
    let hero_lookup: HashMap<&str, &Hero> = heroes.iter().map(|h| (h.hero_id.as_str(), h)).collect();
    let fallback_hero = heroes
        .first()
        .ok_or_else(|| "No heroes available in Universe Bible".to_string())?;

    for (i, shot) in storyboard.shots.iter().enumerate() {
        let hero = hero_lookup
            .get(shot.speaker_id.as_str())
            .copied()
            .unwrap_or(fallback_hero);
        let recipe = get_recipe(&shot.recipe_id);
        let payload_val = json!(shot);

        let (wav_path, visemes, voice_dur, _) = compile_single_shot_audio(
            movie_id,
            i,
            hero,
            &shot.recipe_id,
            &shot.emotion,
            &shot.dialogue,
            &payload_val,
            project_dir,
            db,
            use_kobold_tts,
            kobold_url,
        );

        let shot_dur = (((voice_dur + 0.35).max(1.8)) * 1000.0).round() / 1000.0;
        let num_frames = ((shot_dur * fps as f64).round() as usize).max(fps);
        let start_frame = cursor_frame;
        let end_frame = cursor_frame + num_frames;
        cursor_frame = end_frame;

        let bd_path = backdrops_map
            .get(&recipe.backdrop)
            .cloned()
            .unwrap_or_default();
        let bd_url = if !bd_path.is_empty() {
            let fname = Path::new(&bd_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            format!("/projects/{}/backdrops/{}", movie_id, fname)
        } else {
            String::new()
        };
        let wav_fname = wav_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let skin = shot
            .skin_override
            .clone()
            .unwrap_or_else(|| hero.active_skin.clone());

        xsheet_shots.push(json!({
            "shot_index": i,
            "recipe_id": shot.recipe_id,
            "recipe": recipe,
            "speaker_id": hero.hero_id,
            "other_hero_id": shot.other_hero_id,
            "emotion": shot.emotion,
            "dialogue": shot.dialogue,
            "callout_text": shot.callout_text,
            "skin": skin,
            "music_mood": shot.music_mood,
            "audio_path": wav_path.to_string_lossy(),
            "audio_url": format!("/projects/{}/audio/{}", movie_id, wav_fname),
            "backdrop_path": bd_path,
            "backdrop_url": bd_url,
            "voice_duration_sec": (voice_dur * 1000.0).round() / 1000.0,
            "duration_sec": ((num_frames as f64 / fps as f64) * 1000.0).round() / 1000.0,
            "start_frame": start_frame,
            "end_frame": end_frame,
            "num_frames": num_frames,
            "visemes": visemes,
        }));

        progress_cb(i + 1, total);
    }

    let xsheet = json!({
        "movie_id": movie_id,
        "title": storyboard.title,
        "tagline": storyboard.tagline,
        "world_state_update": storyboard.world_state_update,
        "fps": fps,
        "total_frames": cursor_frame,
        "total_duration_sec": ((cursor_frame as f64 / fps as f64) * 1000.0).round() / 1000.0,
        "heroes": Value::Object(enriched_heroes),
        "shots": xsheet_shots,
    });

    atomic_write_json(&project_dir.join("xsheet.json"), &xsheet).map_err(|e| e.to_string())?;
    Ok(xsheet)
}
