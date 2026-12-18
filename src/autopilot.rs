//! Sequential Memory-Swapping Autopilot Orchestrator with Real KoboldCpp Phase Relay (v7.3).

use crate::db::UniverseDB;
use crate::director::{generate_storyboard, get_recipe};
use crate::exporter::export_full_movie_package;
use crate::hardware::{projects_dir, vault_dir, WakeLockGuard};
use crate::kobold_runtime::{generate_sd_image, KoboldPhaseRunner};
use crate::rig_runtime::normalize_hero_rig;
use crate::rig_slicer::auto_rig_apose_image;
use crate::voice_studio::build_voice_first_xsheet;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::fs;

/// Crash-resumable Sequential Memory-Swapping Relay (HP Victus 4GB VRAM / 8GB RAM Safe):
/// Phase 1 (LLM) -> STOP -> Phase 2 (SD) -> STOP -> Phase 3 (TTS) -> STOP -> Phase 4 (Export).
pub fn run_autopilot_movie(
    db: &UniverseDB,
    movie_id: &str,
    export_video: bool,
    use_kobold_ai: bool,
) -> Result<(), String> {
    let _wake_lock = WakeLockGuard::acquire();
    let movie = db
        .get_movie(movie_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Unknown movie_id: {}", movie_id))?;

    let project_dir = projects_dir().join(movie_id);
    fs::create_dir_all(&project_dir).map_err(|e| e.to_string())?;
    let runner = KoboldPhaseRunner::default_runner();

    let run_result: Result<(), String> = (|| {
        let mut heroes = db.list_heroes().map_err(|e| e.to_string())?;
        let canon = db.recent_canon_events(5).map_err(|e| e.to_string())?;

        // --- PHASE 1: BRAIN PASS (LLM) ---
        let _ = db.update_movie_status(
            movie_id,
            Some("running"),
            Some("1/4 Directing Story & Comic Shots"),
            Some(8),
            None,
        );
        let storyboard = if use_kobold_ai {
            runner.with_phase("llm", None, |llm_url| {
                generate_storyboard(
                    &movie.story_prompt,
                    &heroes,
                    movie.target_minutes,
                    &canon,
                    llm_url.is_some(),
                    llm_url.unwrap_or("http://127.0.0.1:5001"),
                )
            })
        } else {
            generate_storyboard(
                &movie.story_prompt,
                &heroes,
                movie.target_minutes,
                &canon,
                false,
                "http://127.0.0.1:5001",
            )
        };

        let _ = db.update_movie_status(
            movie_id,
            None,
            Some("2/4 Comic Art, Hero Rigs & Backdrops"),
            Some(22),
            Some(&storyboard.title),
        );

        // --- PHASE 2: SD 1.5 COMIC ART & AUTO-RIG PASS ---
        let mut backdrops_map: HashMap<String, String> = HashMap::new();
        if use_kobold_ai {
            let bd_dir = project_dir.join("backdrops");
            let _ = fs::create_dir_all(&bd_dir);
            let vdir = vault_dir();
            runner.with_phase("sd", None, |sd_url| {
                if let Some(url) = sd_url {
                    for h in heroes.iter_mut().take(3) {
                        let h_val = json!(h);
                        if normalize_hero_rig(&h_val).is_none() {
                            let hero_dir = vdir.join(&h.hero_id);
                            let apose_png = hero_dir.join("apose_source.png");
                            let prompt = format!(
                                "full body A-pose standing straight front view, {}, \
                                 solid bright green chroma background, flat 2D western comic cel shading, bold black ink outlines",
                                h.visual_prompt
                            );
                            if let Some(gen) = generate_sd_image(url, &prompt, &apose_png, 512, 768, 4) {
                                if let Ok(rig) = auto_rig_apose_image(&gen, &hero_dir.join("rig_parts"), &h.hero_id) {
                                    h.rig_json = rig.to_string();
                                    let _ = db.upsert_hero(h);
                                }
                            }
                        }
                    }

                    let mut unique_bds: HashSet<String> = storyboard
                        .shots
                        .iter()
                        .map(|s| get_recipe(&s.recipe_id).backdrop)
                        .collect();
                    unique_bds.remove("notebook_paper");
                    let mut sorted_bds: Vec<String> = unique_bds.into_iter().collect();
                    sorted_bds.sort();
                    for bd_key in sorted_bds {
                        let bd_png = bd_dir.join(format!("{}.png", bd_key));
                        if bd_png.is_file() {
                            backdrops_map.insert(bd_key, bd_png.to_string_lossy().to_string());
                        } else {
                            let bd_prompt = format!(
                                "{} empty comic book background, dramatic urban skyline, \
                                 flat 2D western superhero animation style, bold black ink outlines, cel shaded, no characters",
                                bd_key.replace('_', " ")
                            );
                            if let Some(gen_bd) = generate_sd_image(url, &bd_prompt, &bd_png, 768, 432, 4) {
                                backdrops_map.insert(bd_key, gen_bd.to_string_lossy().to_string());
                            }
                        }
                    }
                }
            });
        }

        // --- PHASE 3: VOICE-FIRST X-SHEET PASS (TTS + RHUBARB) ---
        let _ = db.update_movie_status(
            movie_id,
            None,
            Some("3/4 Generating Voices & 24fps X-Sheet"),
            Some(35),
            None,
        );

        let vdir = vault_dir();
        let xsheet = if use_kobold_ai {
            runner.with_phase("tts", Some(&vdir), |tts_url| {
                build_voice_first_xsheet(
                    movie_id,
                    &storyboard,
                    &heroes,
                    &project_dir,
                    db,
                    tts_url.is_some(),
                    tts_url.unwrap_or("http://127.0.0.1:5001"),
                    &backdrops_map,
                    |done, total| {
                        let pct = 35 + ((done * 20) / total.max(1)) as i64;
                        let _ = db.update_movie_status(movie_id, None, None, Some(pct), None);
                    },
                )
            })?
        } else {
            build_voice_first_xsheet(
                movie_id,
                &storyboard,
                &heroes,
                &project_dir,
                db,
                false,
                "http://127.0.0.1:5001",
                &backdrops_map,
                |done, total| {
                    let pct = 35 + ((done * 20) / total.max(1)) as i64;
                    let _ = db.update_movie_status(movie_id, None, None, Some(pct), None);
                },
            )?
        };

        let xsheet_path = project_dir.join("xsheet.json");
        let _ = db.update_movie_artifacts(
            movie_id,
            Some(&xsheet_path.to_string_lossy()),
            None,
            None,
            None,
            None,
            None,
        );
        let _ = db.update_movie_status(
            movie_id,
            None,
            Some("4/4 Live Stage Ready — Updating Canon & Exporting"),
            Some(56),
            None,
        );

        if !storyboard.world_state_update.is_empty() {
            let shot_count = xsheet
                .get("shots")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            let _ = db.add_canon_event(
                movie_id,
                "movie_finale",
                &storyboard.world_state_update,
                "",
                &json!({"title": storyboard.title, "shots": shot_count}),
            );
        }

        // --- PHASE 4: EXPORT PACKAGE ---
        if export_video {
            let res = export_full_movie_package(
                &xsheet,
                &project_dir,
                &movie.aspect_ratio,
                &movie.render_mode,
                true,
                |msg, pct| {
                    let _ = db.update_movie_status(
                        movie_id,
                        None,
                        Some(&format!("4/4 {}", msg)),
                        Some(pct),
                        None,
                    );
                },
            )?;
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
        }

        let _ = db.update_movie_status(
            movie_id,
            Some("completed"),
            Some("Completed — Ready to Watch & Export"),
            Some(100),
            None,
        );
        Ok(())
    })();

    if let Err(ref err) = run_result {
        let _ = db.update_movie_artifacts(movie_id, None, None, None, None, None, Some(err));
        let _ = db.update_movie_status(
            movie_id,
            Some("error"),
            Some(&format!("Error: {}", err)),
            None,
            None,
        );
    }

    run_result
}
