//! Single-Shot Edit & Retake Engine (SQLite Cached, Preserves 2-Minute Chapter Guardrail, v7.3).

use crate::db::UniverseDB;
use crate::director::get_recipe;
use crate::exporter::{export_full_movie_package, render_single_shot_preview, write_srt_subtitles};
use crate::hardware::atomic_write_json;
use crate::voice_studio::{attach_normalized_rigs, compile_single_shot_audio};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
pub struct ShotEditRequest {
    pub dialogue: Option<String>,
    pub recipe_id: Option<String>,
    pub emotion: Option<String>,
    pub callout_text: Option<String>,
    pub skin: Option<String>,
    pub speaker_id: Option<String>,
    #[serde(default = "default_true")]
    pub render_preview_clip: bool,
}

fn default_true() -> bool {
    true
}

pub fn retake_single_shot(
    db: &UniverseDB,
    movie_id: &str,
    shot_index: usize,
    edit: &ShotEditRequest,
    projects_dir: &Path,
) -> Result<Value, String> {
    let project_dir = projects_dir.join(movie_id);
    let xsheet_path = project_dir.join("xsheet.json");
    if !xsheet_path.is_file() {
        return Err(format!("X-Sheet not found for {}", movie_id));
    }

    let raw = fs::read_to_string(&xsheet_path).map_err(|e| e.to_string())?;
    let mut xsheet: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;

    let heroes_vec = db.list_heroes().map_err(|e| e.to_string())?;
    let enriched = attach_normalized_rigs(&heroes_vec);
    xsheet["heroes"] = Value::Object(enriched);

    let shots_len = xsheet
        .get("shots")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    if shot_index >= shots_len {
        return Err(format!("Invalid shot_index {}", shot_index));
    }

    {
        let shot = &mut xsheet["shots"][shot_index];
        if let Some(ref dlg) = edit.dialogue {
            let cleaned: String = dlg.split_whitespace().collect::<Vec<_>>().join(" ");
            shot["dialogue"] = json!(cleaned.chars().take(240).collect::<String>());
        }
        if let Some(ref rid) = edit.recipe_id {
            let rec = get_recipe(rid);
            let bd_key = rec.backdrop.clone();
            shot["recipe_id"] = json!(rec.id);
            shot["recipe"] = json!(rec);
            if bd_key == "notebook_paper" {
                shot["backdrop_path"] = json!("");
                shot["backdrop_url"] = json!("");
            } else {
                let bd_file = project_dir.join("backdrops").join(format!("{}.png", bd_key));
                if bd_file.is_file() {
                    shot["backdrop_path"] = json!(bd_file.to_string_lossy());
                    shot["backdrop_url"] = json!(format!("/projects/{}/backdrops/{}.png", movie_id, bd_key));
                } else {
                    shot["backdrop_path"] = json!("");
                    shot["backdrop_url"] = json!("");
                }
            }
        }
        if let Some(ref emo) = edit.emotion {
            shot["emotion"] = json!(emo.trim().to_lowercase());
        }
        if let Some(ref call) = edit.callout_text {
            shot["callout_text"] = json!(call.trim().chars().take(48).collect::<String>());
        }
        if let Some(ref sk) = edit.skin {
            shot["skin"] = json!(sk);
        }
        if let Some(ref sid) = edit.speaker_id {
            if heroes_vec.iter().any(|h| &h.hero_id == sid) {
                shot["speaker_id"] = json!(sid);
            }
        }
    }

    let spk_id = xsheet["shots"][shot_index]["speaker_id"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let hero = heroes_vec
        .iter()
        .find(|h| h.hero_id == spk_id)
        .or_else(|| heroes_vec.first())
        .ok_or("No heroes available")?;

    let recipe_id = xsheet["shots"][shot_index]["recipe_id"]
        .as_str()
        .unwrap_or("ROOFTOP_PARALLAX_TALK")
        .to_string();
    let emotion = xsheet["shots"][shot_index]["emotion"]
        .as_str()
        .unwrap_or("confident")
        .to_string();
    let dialogue = xsheet["shots"][shot_index]["dialogue"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let callout_text = xsheet["shots"][shot_index]["callout_text"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let skin = xsheet["shots"][shot_index]["skin"]
        .as_str()
        .unwrap_or("normal")
        .to_string();

    let payload_val = json!({
        "shot_index": shot_index,
        "recipe_id": recipe_id,
        "speaker_id": hero.hero_id,
        "emotion": emotion,
        "dialogue": dialogue,
        "callout_text": callout_text,
        "skin": skin,
    });

    let (wav_path, visemes, voice_dur, cache_hit) = compile_single_shot_audio(
        movie_id,
        shot_index,
        hero,
        &recipe_id,
        &emotion,
        &dialogue,
        &payload_val,
        &project_dir,
        db,
        false,
        "http://127.0.0.1:5001",
    );

    let fps = xsheet.get("fps").and_then(|v| v.as_u64()).unwrap_or(24) as usize;
    let shot_dur = (((voice_dur + 0.35).max(1.8)) * 1000.0).round() / 1000.0;
    let num_frames = ((shot_dur * fps as f64).round() as usize).max(fps);
    let wav_name = wav_path.file_name().and_then(|s| s.to_str()).unwrap_or("");

    {
        let shot = &mut xsheet["shots"][shot_index];
        shot["audio_path"] = json!(wav_path.to_string_lossy());
        shot["audio_url"] = json!(format!("/projects/{}/audio/{}", movie_id, wav_name));
        shot["visemes"] = json!(visemes);
        shot["voice_duration_sec"] = json!((voice_dur * 1000.0).round() / 1000.0);
        shot["num_frames"] = json!(num_frames);
        shot["duration_sec"] = json!(((num_frames as f64 / fps as f64) * 1000.0).round() / 1000.0);
    }

    // Recalculate contiguous frame cursors across timeline
    let mut cursor = 0usize;
    if let Some(arr) = xsheet["shots"].as_array_mut() {
        for s in arr.iter_mut() {
            let nf = s.get("num_frames").and_then(|v| v.as_u64()).unwrap_or(24) as usize;
            s["start_frame"] = json!(cursor);
            s["end_frame"] = json!(cursor + nf);
            cursor += nf;
        }
    }
    xsheet["total_frames"] = json!(cursor);
    xsheet["total_duration_sec"] = json!(((cursor as f64 / fps as f64) * 1000.0).round() / 1000.0);

    atomic_write_json(&xsheet_path, &xsheet).map_err(|e| e.to_string())?;
    let _ = write_srt_subtitles(&xsheet, &project_dir.join("movie.srt"));

    let preview_path = if edit.render_preview_clip {
        render_single_shot_preview(&xsheet, shot_index, &project_dir)
    } else {
        String::new()
    };
    let preview_url = if !preview_path.is_empty() {
        let fnm = Path::new(&preview_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        format!("/projects/{}/previews/{}", movie_id, fnm)
    } else {
        String::new()
    };

    let updated_shot = xsheet["shots"][shot_index].clone();
    Ok(json!({
        "movie_id": movie_id,
        "shot_index": shot_index,
        "audio_cache_hit": cache_hit,
        "preview_clip_path": preview_path,
        "preview_clip_url": preview_url,
        "needs_reexport": true,
        "shot": updated_shot,
        "xsheet": xsheet,
    }))
}

pub fn reexport_movie_from_xsheet(
    db: &UniverseDB,
    movie_id: &str,
    projects_dir: &Path,
) -> Result<(), String> {
    let movie = db
        .get_movie(movie_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Unknown movie_id: {}", movie_id))?;

    let project_dir = projects_dir.join(movie_id);
    let xsheet_path = project_dir.join("xsheet.json");
    let xsheet: Value = match fs::read_to_string(&xsheet_path)
        .map_err(|e| format!("Missing xsheet.json: {}", e))
        .and_then(|raw| serde_json::from_str::<Value>(&raw).map_err(|e| format!("Invalid xsheet.json: {}", e)))
    {
        Ok(xs) => xs,
        Err(err) => {
            let _ = db.update_movie_artifacts(movie_id, None, None, None, None, None, Some(&err));
            let _ = db.update_movie_status(
                movie_id,
                Some("error"),
                Some(&format!("Re-export Error: {}", err)),
                None,
                None,
            );
            return Err(err);
        }
    };

    let _ = db.update_movie_status(
        movie_id,
        Some("running"),
        Some("Re-exporting Edited Movie (2-Min Chapters)"),
        Some(55),
        None,
    );

    match export_full_movie_package(
        &xsheet,
        &project_dir,
        &movie.aspect_ratio,
        &movie.render_mode,
        true,
        |msg, pct| {
            let _ = db.update_movie_status(
                movie_id,
                None,
                Some(&format!("Re-export: {}", msg)),
                Some(pct),
                None,
            );
        },
    ) {
        Ok(res) => {
            let mp4 = res.get("mp4_path").and_then(|v| v.as_str()).unwrap_or("");
            let srt = res.get("srt_path").and_then(|v| v.as_str()).unwrap_or("");
            let thumb = res.get("thumbnail_path").and_then(|v| v.as_str()).unwrap_or("");
            let shorts = res
                .get("shorts")
                .map(|v| v.to_string())
                .unwrap_or_else(|| "[]".to_string());
            let _ = db.update_movie_artifacts(
                movie_id,
                None,
                Some(mp4),
                Some(srt),
                Some(thumb),
                Some(&shorts),
                Some(""),
            );
            let _ = db.update_movie_status(
                movie_id,
                Some("completed"),
                Some("Re-exported — Ready to Watch & Download"),
                Some(100),
                None,
            );
            Ok(())
        }
        Err(err) => {
            let _ = db.update_movie_artifacts(movie_id, None, None, None, None, None, Some(&err));
            let _ = db.update_movie_status(
                movie_id,
                Some("error"),
                Some(&format!("Re-export Error: {}", err)),
                None,
                None,
            );
            Err(err)
        }
    }
}
