//! HeroForge Studio v7.3 — Native Rust Local Desktop Server (HP Victus 15 Edition).

mod autopilot;
mod db;
mod director;
mod downloader;
mod exporter;
mod hardware;
mod kobold_runtime;
mod retake;
mod rig_runtime;
mod rig_slicer;
mod voice_studio;

use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path as AxumPath, State},
    http::{header, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Json, Response},
    routing::{delete, get, post},
    Router,
};
use db::{Hero, UniverseDB};
use director::all_recipes;
use downloader::{
    download_model, find_engine_spec, find_model_spec, get_model_status, install_engine,
    portable_engines_json, MODEL_CATALOG, PORTABLE_ENGINES,
};
use hardware::{
    atomic_write_bytes, get_hardware_report, models_dir, projects_dir, vault_dir,
};
use kobold_runtime::KoboldPhaseRunner;
use retake::{reexport_movie_from_xsheet, retake_single_shot, ShotEditRequest};
use rig_slicer::auto_rig_apose_image;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tower_http::cors::CorsLayer;
use tokio_util::io::ReaderStream;
use tower_http::services::ServeDir;
use uuid::Uuid;
use voice_studio::generate_hero_voice_line;

#[derive(Debug, Clone, Serialize)]
struct DownloadState {
    running: bool,
    message: String,
    progress: i64,
    target: String,
}

impl Default for DownloadState {
    fn default() -> Self {
        Self {
            running: false,
            message: "Idle".to_string(),
            progress: 0,
            target: String::new(),
        }
    }
}

struct AppState {
    db: UniverseDB,
    download_state: Mutex<DownloadState>,
    render_busy: AtomicBool,
}

struct RenderLockGuard {
    state: Arc<AppState>,
}

impl Drop for RenderLockGuard {
    fn drop(&mut self) {
        self.state.render_busy.store(false, Ordering::SeqCst);
    }
}

#[derive(Deserialize)]
struct HeroPayload {
    hero_id: Option<String>,
    name: String,
    #[serde(default)]
    alias: String,
    #[serde(default = "default_role")]
    role: String,
    #[serde(default = "default_visual")]
    visual_prompt: String,
    #[serde(default = "default_voice")]
    voice_prompt: String,
    #[serde(default = "default_primary")]
    primary_color: String,
    #[serde(default = "default_secondary")]
    secondary_color: String,
    #[serde(default = "default_accent")]
    accent_color: String,
    #[serde(default = "default_cape")]
    cape_color: String,
    #[serde(default = "default_fx")]
    voice_fx: String,
    #[serde(default = "default_pitch")]
    pitch_hz: f64,
}

fn default_role() -> String { "hero".to_string() }
fn default_visual() -> String { "2D Western comic cel-shaded superhero, bold black ink outlines".to_string() }
fn default_voice() -> String { "Confident heroic baritone voice".to_string() }
fn default_primary() -> String { "#e11d48".to_string() }
fn default_secondary() -> String { "#1e293b".to_string() }
fn default_accent() -> String { "#fbbf24".to_string() }
fn default_cape() -> String { "#f97316".to_string() }
fn default_fx() -> String { "none".to_string() }
fn default_pitch() -> f64 { 125.0 }

#[derive(Deserialize)]
struct MovieRequest {
    story_prompt: String,
    #[serde(default = "default_minutes")]
    target_minutes: f64,
    #[serde(default = "default_aspect")]
    aspect_ratio: String,
    #[serde(default = "default_render_mode")]
    render_mode: String,
    #[serde(default = "default_true")]
    export_video: bool,
    #[serde(default)]
    use_kobold_ai: bool,
}

fn default_minutes() -> f64 { 0.75 }
fn default_aspect() -> String { "16:9".to_string() }
fn default_render_mode() -> String { "turbo".to_string() }
fn default_true() -> bool { true }

#[derive(Deserialize)]
struct VoiceAuditionRequest {
    #[serde(default = "default_sample_line")]
    sample_line: String,
}

fn default_sample_line() -> String {
    "This city is under my protection. Bring it on!".to_string()
}

// ---------- ROUTES ----------

async fn index() -> Result<Html<String>, StatusCode> {
    tokio::fs::read_to_string("stage/index.html")
        .await
        .map(Html)
        .map_err(|_| StatusCode::NOT_FOUND)
}

async fn api_health() -> Json<Value> {
    Json(json!({
        "status": "ok",
        "engine": "heroforge-rust",
        "version": "7.3.0"
    }))
}

async fn api_hardware(State(state): State<Arc<AppState>>) -> Json<Value> {
    let dl = state.download_state.lock().unwrap().clone();
    let rep = tokio::task::spawn_blocking(get_hardware_report)
        .await
        .unwrap_or_else(|_| get_hardware_report());
    let mut val = json!(rep);
    if let Some(obj) = val.as_object_mut() {
        obj.insert("portable_engines".to_string(), portable_engines_json());
        obj.insert("model_status".to_string(), get_model_status(&models_dir()));
        obj.insert(
            "ai_phases_ready".to_string(),
            KoboldPhaseRunner::default_runner().available_phases(),
        );
        obj.insert("download_state".to_string(), json!(dl));
    }
    Json(val)
}

async fn api_recipes() -> Json<Value> {
    Json(json!({ "recipes": all_recipes() }))
}

async fn api_models(State(state): State<Arc<AppState>>) -> Json<Value> {
    let dl = state.download_state.lock().unwrap().clone();
    let mut data = get_model_status(&models_dir());
    if let Some(obj) = data.as_object_mut() {
        obj.insert("download_state".to_string(), json!(dl));
        obj.insert(
            "ai_phases_ready".to_string(),
            KoboldPhaseRunner::default_runner().available_phases(),
        );
    }
    Json(data)
}

async fn api_download_model(
    State(state): State<Arc<AppState>>,
    AxumPath(model_id): AxumPath<String>,
) -> (StatusCode, Json<Value>) {
    let keys: Vec<String> = match model_id.as_str() {
        "core" => MODEL_CATALOG
            .iter()
            .filter(|m| m.group == "core")
            .map(|m| m.id.to_string())
            .collect(),
        "optional" => MODEL_CATALOG
            .iter()
            .filter(|m| m.group == "optional")
            .map(|m| m.id.to_string())
            .collect(),
        "all" => MODEL_CATALOG.iter().map(|m| m.id.to_string()).collect(),
        other => {
            if find_model_spec(other).is_some() {
                vec![other.to_string()]
            } else {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("Unknown model_id: {}", other) })),
                );
            }
        }
    };

    {
        let mut dl = state.download_state.lock().unwrap();
        if dl.running {
            return (StatusCode::OK, Json(json!(*dl)));
        }
        dl.running = true;
        dl.progress = 1;
        dl.target = model_id.clone();
        dl.message = "Checking SSD space...".to_string();
    }

    let state_bg = Arc::clone(&state);
    let keys_bg = keys.clone();
    tokio::task::spawn_blocking(move || {
        let total = keys_bg.len().max(1);
        for (idx, k) in keys_bg.iter().enumerate() {
            let res = download_model(k, |msg, pct| {
                let overall = (((idx as f64) + (pct as f64 / 100.0)) / total as f64 * 100.0) as i64;
                let mut dl = state_bg.download_state.lock().unwrap();
                dl.message = msg;
                dl.progress = overall;
                dl.target = k.clone();
            });
            if let Err(err) = res {
                let mut dl = state_bg.download_state.lock().unwrap();
                dl.running = false;
                dl.target.clear();
                dl.message = format!("Model download error: {}", err);
                return;
            }
        }
        let mut dl = state_bg.download_state.lock().unwrap();
        dl.running = false;
        dl.progress = 100;
        dl.target.clear();
        dl.message = "Model download complete!".to_string();
    });

    (
        StatusCode::OK,
        Json(json!({ "status": "started", "models": keys })),
    )
}

async fn api_download_engine(
    State(state): State<Arc<AppState>>,
    AxumPath(engine_key): AxumPath<String>,
) -> (StatusCode, Json<Value>) {
    let keys: Vec<String> = if engine_key == "all" {
        PORTABLE_ENGINES.iter().map(|e| e.key.to_string()).collect()
    } else if find_engine_spec(&engine_key).is_some() {
        vec![engine_key.clone()]
    } else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Unknown engine key" })),
        );
    };

    {
        let mut dl = state.download_state.lock().unwrap();
        if dl.running {
            return (StatusCode::OK, Json(json!(*dl)));
        }
        dl.running = true;
        dl.progress = 2;
        dl.target = engine_key.clone();
        dl.message = "Starting engine download...".to_string();
    }

    let state_bg = Arc::clone(&state);
    tokio::task::spawn_blocking(move || {
        let total = keys.len().max(1);
        for (idx, k) in keys.iter().enumerate() {
            let res = install_engine(k, |msg, pct| {
                let overall = (((idx as f64) + (pct as f64 / 100.0)) / total as f64 * 100.0) as i64;
                let mut dl = state_bg.download_state.lock().unwrap();
                dl.message = msg;
                dl.progress = overall;
                dl.target = k.clone();
            });
            if let Err(err) = res {
                let mut dl = state_bg.download_state.lock().unwrap();
                dl.running = false;
                dl.target.clear();
                dl.message = format!("Download error: {}", err);
                return;
            }
        }
        let mut dl = state_bg.download_state.lock().unwrap();
        dl.running = false;
        dl.progress = 100;
        dl.target.clear();
        dl.message = "All requested engines installed!".to_string();
    });

    (StatusCode::OK, Json(json!({ "status": "started" })))
}

async fn api_list_heroes(State(state): State<Arc<AppState>>) -> Json<Value> {
    let heroes = state.db.list_heroes().unwrap_or_default();
    let canon = state.db.recent_canon_events(8).unwrap_or_default();
    Json(json!({ "heroes": heroes, "canon": canon }))
}

async fn api_save_hero(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<HeroPayload>,
) -> (StatusCode, Json<Value>) {
    let hero_id = payload
        .hero_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| payload.name.trim().to_lowercase().replace([' ', '-'], "_"));
    let hero = Hero {
        hero_id,
        name: payload.name.clone(),
        alias: if payload.alias.trim().is_empty() {
            payload.name.to_uppercase()
        } else {
            payload.alias
        },
        role: payload.role,
        visual_prompt: payload.visual_prompt,
        voice_prompt: payload.voice_prompt,
        primary_color: payload.primary_color,
        secondary_color: payload.secondary_color,
        accent_color: payload.accent_color,
        cape_color: payload.cape_color,
        voice_fx: payload.voice_fx,
        pitch_hz: payload.pitch_hz,
        locked_voice_seed: String::new(),
        rig_json: "{}".to_string(),
        active_skin: "normal".to_string(),
        created_at: 0.0,
    };
    match state.db.upsert_hero(&hero) {
        Ok(saved) => (StatusCode::OK, Json(json!({ "hero": saved }))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        ),
    }
}

async fn api_delete_hero(
    State(state): State<Arc<AppState>>,
    AxumPath(hero_id): AxumPath<String>,
) -> Json<Value> {
    let _ = state.db.delete_hero(&hero_id);
    Json(json!({ "deleted": hero_id }))
}

async fn api_audition_voice(
    State(state): State<Arc<AppState>>,
    AxumPath(hero_id): AxumPath<String>,
    Json(req): Json<VoiceAuditionRequest>,
) -> (StatusCode, Json<Value>) {
    let Ok(Some(mut hero)) = state.db.get_hero(&hero_id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "Hero not found" })));
    };
    let out_wav = vault_dir().join(format!("{}_voice.wav", hero_id));
    let line = req.sample_line;
    let hero_clone = hero.clone();
    let out_clone = out_wav.clone();

    let (_, engine_tag) = tokio::task::spawn_blocking(move || {
        generate_hero_voice_line(
            &hero_clone,
            &line,
            &out_clone,
            "confident",
            false,
            "http://127.0.0.1:5001",
        )
    })
    .await
    .unwrap_or_else(|_| (out_wav.clone(), "procedural"));

    hero.locked_voice_seed = out_wav.to_string_lossy().to_string();
    let _ = state.db.upsert_hero(&hero);

    (
        StatusCode::OK,
        Json(json!({
            "audio_url": format!("/vault/{}_voice.wav", hero_id),
            "locked_voice_seed": out_wav.to_string_lossy(),
            "engine": engine_tag,
        })),
    )
}

async fn api_upload_hero_art(
    State(state): State<Arc<AppState>>,
    AxumPath(hero_id): AxumPath<String>,
    mut multipart: Multipart,
) -> (StatusCode, Json<Value>) {
    let Ok(Some(mut hero)) = state.db.get_hero(&hero_id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "Hero not found" })));
    };

    let mut file_bytes: Option<Vec<u8>> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("file") || file_bytes.is_none() {
            if let Ok(data) = field.bytes().await {
                if !data.is_empty() {
                    file_bytes = Some(data.to_vec());
                    break;
                }
            }
        }
    }

    let Some(bytes) = file_bytes else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing image file" })),
        );
    };

    let hero_dir = vault_dir().join(&hero_id);
    let raw_path = hero_dir.join("apose_source.png");
    if let Err(e) = atomic_write_bytes(&raw_path, &bytes) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        );
    }

    let rig_dir = hero_dir.join("rig_parts");
    let hid = hero_id.clone();
    let rig_res = tokio::task::spawn_blocking(move || auto_rig_apose_image(&raw_path, &rig_dir, &hid))
        .await
        .unwrap_or_else(|e| Err(e.to_string()));

    match rig_res {
        Ok(rig) => {
            hero.rig_json = rig.to_string();
            let _ = state.db.upsert_hero(&hero);
            (StatusCode::OK, Json(json!({ "rig": rig })))
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e })),
        ),
    }
}

async fn api_list_movies(State(state): State<Arc<AppState>>) -> Json<Value> {
    let movies = state.db.list_movies().unwrap_or_default();
    Json(json!({ "movies": movies }))
}

async fn api_generate_movie(
    State(state): State<Arc<AppState>>,
    Json(req): Json<MovieRequest>,
) -> (StatusCode, Json<Value>) {
    if state
        .render_busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return (
            StatusCode::CONFLICT,
            Json(json!({ "error": "Another movie render is already in progress. Please wait for it to finish." })),
        );
    }
    let guard = RenderLockGuard {
        state: Arc::clone(&state),
    };

    let short_uuid: String = Uuid::new_v4().simple().to_string().chars().take(8).collect();
    let movie_id = format!("mov_{}", short_uuid);
    if let Err(e) = state.db.create_movie(
        &movie_id,
        "Directing New Superhero Movie...",
        &req.story_prompt,
        req.target_minutes,
        &req.aspect_ratio,
        &req.render_mode,
    ) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        );
    }

    let db_bg = state.db.clone();
    let mid_bg = movie_id.clone();
    let export_video = req.export_video;
    let use_kobold = req.use_kobold_ai;
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let _ = autopilot::run_autopilot_movie(&db_bg, &mid_bg, export_video, use_kobold);
    });

    (StatusCode::OK, Json(json!({ "movie_id": movie_id })))
}

async fn api_get_movie(
    State(state): State<Arc<AppState>>,
    AxumPath(movie_id): AxumPath<String>,
) -> (StatusCode, Json<Value>) {
    match state.db.get_movie(&movie_id) {
        Ok(Some(m)) => (StatusCode::OK, Json(json!(m))),
        Ok(None) => (StatusCode::NOT_FOUND, Json(json!({ "error": "Movie not found" }))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        ),
    }
}

async fn api_get_xsheet(AxumPath(movie_id): AxumPath<String>) -> (StatusCode, Json<Value>) {
    let p = projects_dir().join(&movie_id).join("xsheet.json");
    match tokio::fs::read_to_string(&p).await {
        Ok(raw) => match serde_json::from_str::<Value>(&raw) {
            Ok(v) => (StatusCode::OK, Json(v)),
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            ),
        },
        Err(_) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "X-Sheet still generating" })),
        ),
    }
}

async fn api_retake_shot(
    State(state): State<Arc<AppState>>,
    AxumPath((movie_id, shot_index)): AxumPath<(String, usize)>,
    Json(req): Json<ShotEditRequest>,
) -> (StatusCode, Json<Value>) {
    let db_bg = state.db.clone();
    let res = tokio::task::spawn_blocking(move || {
        retake_single_shot(&db_bg, &movie_id, shot_index, &req, &projects_dir())
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));

    match res {
        Ok(val) => (StatusCode::OK, Json(val)),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({ "error": e }))),
    }
}

async fn api_reexport_movie(
    State(state): State<Arc<AppState>>,
    AxumPath(movie_id): AxumPath<String>,
) -> (StatusCode, Json<Value>) {
    if state.db.get_movie(&movie_id).ok().flatten().is_none() {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "Movie not found" })));
    }
    if state
        .render_busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return (
            StatusCode::CONFLICT,
            Json(json!({ "error": "Another render/re-export is already running. Please wait." })),
        );
    }
    let guard = RenderLockGuard {
        state: Arc::clone(&state),
    };
    let db_bg = state.db.clone();
    let mid_bg = movie_id.clone();
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let _ = reexport_movie_from_xsheet(&db_bg, &mid_bg, &projects_dir());
    });
    (
        StatusCode::OK,
        Json(json!({ "status": "reexport_started", "movie_id": movie_id })),
    )
}

async fn api_download_artifact(
    State(state): State<Arc<AppState>>,
    AxumPath((movie_id, kind)): AxumPath<(String, String)>,
) -> Response {
    let Ok(Some(m)) = state.db.get_movie(&movie_id) else {
        return (StatusCode::NOT_FOUND, "Movie not found").into_response();
    };

    let target_str = if let Some(rest) = kind.strip_prefix("short_") {
        let idx = rest.parse::<usize>().unwrap_or(0).saturating_sub(1);
        let shorts: Vec<String> = serde_json::from_str(&m.shorts_json).unwrap_or_default();
        shorts.get(idx).cloned().unwrap_or_default()
    } else {
        match kind.as_str() {
            "mp4" => m.mp4_path,
            "srt" => m.srt_path,
            "thumbnail" => m.thumbnail_path,
            _ => String::new(),
        }
    };

    let target = PathBuf::from(&target_str);
    if target_str.is_empty() || !target.is_file() {
        return (StatusCode::NOT_FOUND, format!("Artifact {} not ready", kind)).into_response();
    }

    let Ok(file) = tokio::fs::File::open(&target).await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to open artifact").into_response();
    };
    let file_len = file.metadata().await.ok().map(|m| m.len());
    let stream = ReaderStream::new(file);

    let filename = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("download.bin");
    let content_type = match target.extension().and_then(|e| e.to_str()) {
        Some("mp4") => "video/mp4",
        Some("png") => "image/png",
        Some("srt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };

    let mut resp = Response::new(Body::from_stream(stream));
    let headers = resp.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    if let Some(len) = file_len {
        if let Ok(val) = HeaderValue::from_str(&len.to_string()) {
            headers.insert(header::CONTENT_LENGTH, val);
        }
    }
    if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", filename)) {
        headers.insert(header::CONTENT_DISPOSITION, disp);
    }
    resp
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--self-test") {
        let rep = get_hardware_report();
        println!(
            "{}",
            serde_json::to_string_pretty(&rep).unwrap_or_default()
        );
        return;
    }

    let _ = fs::create_dir_all(projects_dir());
    let _ = fs::create_dir_all(vault_dir());
    let _ = fs::create_dir_all(models_dir());

    let db = UniverseDB::new(vault_dir().join("heroforge.db"))
        .expect("Failed to initialize SQLite WAL Universe Bible");

    let state = Arc::new(AppState {
        db,
        download_state: Mutex::new(DownloadState::default()),
        render_busy: AtomicBool::new(false),
    });

    let app = Router::new()
        .route("/", get(index))
        .route("/api/health", get(api_health))
        .route("/api/hardware", get(api_hardware))
        .route("/api/recipes", get(api_recipes))
        .route("/api/models", get(api_models))
        .route("/api/models/download/:model_id", post(api_download_model))
        .route("/api/engines/download/:engine_key", post(api_download_engine))
        .route("/api/heroes", get(api_list_heroes).post(api_save_hero))
        .route("/api/heroes/:hero_id", delete(api_delete_hero))
        .route("/api/heroes/:hero_id/audition-voice", post(api_audition_voice))
        .route("/api/heroes/:hero_id/upload-art", post(api_upload_hero_art).layer(DefaultBodyLimit::max(25 * 1024 * 1024)))
        .route("/api/movies", get(api_list_movies))
        .route("/api/movies/generate", post(api_generate_movie))
        .route("/api/movies/:movie_id", get(api_get_movie))
        .route("/api/movies/:movie_id/xsheet", get(api_get_xsheet))
        .route("/api/movies/:movie_id/shots/:shot_index/retake", post(api_retake_shot))
        .route("/api/movies/:movie_id/reexport", post(api_reexport_movie))
        .route("/api/movies/:movie_id/download/:kind", get(api_download_artifact))
        .nest_service("/stage", ServeDir::new("stage"))
        .nest_service("/projects", ServeDir::new(projects_dir()))
        .nest_service("/vault", ServeDir::new(vault_dir()))
        .layer(CorsLayer::permissive())
        .with_state(state);

    let addr = SocketAddr::from(([127, 0, 0, 1], 8765));
    println!("============================================================");
    println!("  HEROFORGE STUDIO v7.3 (NATIVE RUST - HP VICTUS TUNED)");
    println!("  Running at http://{}", addr);
    println!("============================================================");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind port 8765 — is another HeroForge instance running?");
    axum::serve(listener, app).await.expect("Server error");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::director::{direct_instant_autopilot, recipe_map};
    use crate::downloader::check_disk_space_for_mb;
    use crate::exporter::build_final_mp4_encode_args;
    use crate::kobold_runtime::{build_llm_flags, build_sd_flags, build_tts_flags};
    use crate::rig_runtime::simulate_verlet_cape;
    use crate::rig_slicer::validate_generated_png;
    use crate::voice_studio::{extract_visemes, synth_procedural_comic_voice};
    use image::{ImageBuffer, Rgb};
    use std::path::Path;

    #[test]
    fn test_victus_kobold_flags_exact() {
        let llm = build_llm_flags(Path::new("models/Qwen3.5-4B-Q4_K_M.gguf"), 5001, 8);
        assert!(llm.contains(&"--usevulkan".to_string()));
        assert!(llm.contains(&"--gpulayers".to_string()));
        assert!(llm.contains(&"99".to_string()));
        assert!(llm.contains(&"--flashattention".to_string()));

        let sd = build_sd_flags(Path::new("models/sd15.gguf"), None, None, 5001, 8);
        assert!(sd.contains(&"--usevulkan".to_string()));
        assert!(sd.contains(&"--sdoffloadcpu".to_string()));
        assert!(sd.contains(&"--sdvaecpu".to_string()));

        let tts = build_tts_flags(Path::new("models/Kokoro_no_espeak_Q4.gguf"), None, None, 5001, 8);
        assert!(tts.contains(&"--ttsmodel".to_string()));
        assert!(tts.contains(&"--skiplauncher".to_string()));
    }

    #[test]
    fn test_ffmpeg_explicit_mp4_muxer_fix() {
        let args = build_final_mp4_encode_args(
            Path::new("_chapters.txt"),
            Path::new("movie_final.mp4.tmp"),
            24,
            8,
            false,
        );
        let mp4_count = args
            .windows(2)
            .filter(|w| w[0] == "-f" && w[1] == "mp4")
            .count();
        assert_eq!(mp4_count, 1);
        assert!(args.last().unwrap().ends_with("movie_final.mp4.tmp"));
    }

    #[test]
    fn test_model_catalog_urls_and_disk_check() {
        let tmp = std::env::temp_dir().join("hf_rust_test_models");
        let status = get_model_status(&tmp);
        let core_gb = status["core_total_gb"].as_f64().unwrap();
        let opt_gb = status["optional_total_gb"].as_f64().unwrap();
        assert!((4.0..=5.2).contains(&core_gb));
        assert!((1.2..=2.0).contains(&opt_gb));
        for spec in MODEL_CATALOG {
            assert!(spec.url.starts_with("https://huggingface.co/"));
            assert!(spec.url.contains("/resolve/main/"));
        }
        assert!(check_disk_space_for_mb(999_999_999.0, &tmp, 1.0).is_err());
    }

    #[test]
    fn test_sqlite_wal_director_verlet_and_voice() {
        let tmp = std::env::temp_dir().join(format!("hf_rust_test_{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&tmp).unwrap();
        let db = UniverseDB::new(tmp.join("test.db")).unwrap();
        let heroes = db.list_heroes().unwrap();
        assert!(heroes.len() >= 3);

        db.upsert_shot("m1", 0, "abc123", "HERO_FREEZE_INTRO", "done", "a.wav", "[]", 2.1, "{}", "", "procedural").unwrap();
        let cached = db.get_cached_shot("m1", 0, "abc123").unwrap();
        assert!(cached.is_some());

        let sb = direct_instant_autopilot("Choir Prime attacks the city at night.", &heroes, 0.6, &[]);
        let rmap = recipe_map();
        assert!(sb.shots.len() >= 8);
        for s in &sb.shots {
            assert!(rmap.contains_key(&s.recipe_id));
        }

        // Deterministic Verlet cape check
        let c1 = simulate_verlet_cape(300.0, 200.0, 1.0, 1.0, 24, 6, 0.35, 0.42);
        let c2 = simulate_verlet_cape(300.0, 200.0, 1.0, 1.0, 24, 6, 0.35, 0.42);
        assert_eq!(c1, c2);
        assert_eq!(c1.len(), 6);

        // Blank PNG must be rejected
        let blank = tmp.join("blank.png");
        let img = ImageBuffer::from_pixel(256, 256, Rgb([0u8, 0, 0]));
        img.save(&blank).unwrap();
        assert!(validate_generated_png(&blank, 12000, 6.0).is_err());

        // Procedural WAV + visemes
        let wav = tmp.join("voice.wav");
        synth_procedural_comic_voice("HeroForge Rust engine online!", &wav, 125.0, "confident").unwrap();
        let vis = extract_visemes(&wav, "HeroForge Rust engine online!");
        assert!(!vis.is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_v73_fixes_utf8_empty_heroes_jpeg_and_transparent_png() {
        use crate::exporter::render_comic_frame;
        use crate::rig_slicer::auto_rig_apose_image;
        use crate::voice_studio::read_wav_mono;
        use image::{ImageFormat, Rgba, RgbaImage};
        use std::collections::HashMap;

        // 1. Empty hero list must not panic
        let sb_empty = direct_instant_autopilot("Night attack on the grid.", &[], 0.5, &[]);
        assert!(sb_empty.shots.len() >= 8);

        // 2. Multi-byte UTF-8 em-dash & Devanagari dialogue must not panic on caption truncation
        let long_utf8 = "यह एक सुपरहीरो डायलॉग है — Aegis-9 launches into the storm across the glowing skyline tonight!".repeat(2);
        let xs = json!({
            "fps": 24,
            "heroes": {
                "aegis_9": {
                    "hero_id": "aegis_9",
                    "name": "Aegis-9",
                    "alias": "ANCHOR",
                    "primary_color": "#334155",
                    "secondary_color": "#f97316",
                    "accent_color": "#fbbf24",
                    "cape_color": "#ea580c"
                }
            }
        });
        let shot = json!({
            "shot_index": 0,
            "speaker_id": "aegis_9",
            "dialogue": long_utf8,
            "callout_text": "KRAK!",
            "skin": "normal",
            "num_frames": 48,
            "visemes": [],
            "recipe": {
                "camera": "steady_pan",
                "backdrop": "rooftop_night",
                "fx": [],
                "action": "talk",
                "hit_stop": 0,
                "smear": false,
                "intro_card": false,
                "chibi": false
            }
        });
        let mut bd_cache = HashMap::new();
        let mut part_cache = HashMap::new();
        let frame = render_comic_frame(&xs, &shot, 4, 320, 180, &mut bd_cache, &mut part_cache);
        assert_eq!(frame.dimensions(), (320, 180));

        // 3. JPEG bytes saved to .png path + transparent PNG must both auto-rig cleanly
        let tmp = std::env::temp_dir().join(format!("hf_v73_test_{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&tmp).unwrap();

        let mut jpg_img = ImageBuffer::from_pixel(128, 192, Rgb([0u8, 255, 0]));
        for y in 20..160 {
            for x in 40..88 {
                jpg_img.put_pixel(x, y, Rgb([200, 80, 30]));
            }
        }
        let fake_png_with_jpg = tmp.join("apose_source.png");
        jpg_img.save_with_format(&fake_png_with_jpg, ImageFormat::Jpeg).unwrap();
        let rig = auto_rig_apose_image(&fake_png_with_jpg, &tmp.join("rig_jpg"), "jpg_hero").unwrap();
        assert_eq!(rig["joint_bleed_px"], 12);

        // Transparent PNG with black hero silhouette must preserve black ink (alpha > 0)
        let mut trans_img = RgbaImage::from_pixel(128, 192, Rgba([0, 0, 0, 0]));
        for y in 40..140 {
            for x in 40..88 {
                trans_img.put_pixel(x, y, Rgba([10, 10, 14, 255]));
            }
        }
        let trans_path = tmp.join("trans_hero.png");
        trans_img.save_with_format(&trans_path, ImageFormat::Png).unwrap();
        let rig_t = auto_rig_apose_image(&trans_path, &tmp.join("rig_trans"), "trans_hero").unwrap();
        let torso_p = rig_t.pointer("/skins/normal/torso").unwrap().as_str().unwrap();
        let torso_im = image::open(torso_p).unwrap().to_rgba8();
        let opaque_pixels = torso_im.pixels().filter(|p| p[3] > 200).count();
        assert!(opaque_pixels > 500, "Transparent PNG black ink should be preserved");

        // 4. Streaming WAV with 0xFFFFFFFF data size must decode without error
        let mut stream_wav = Vec::new();
        stream_wav.extend_from_slice(b"RIFF");
        stream_wav.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        stream_wav.extend_from_slice(b"WAVEfmt ");
        stream_wav.extend_from_slice(&16u32.to_le_bytes());
        stream_wav.extend_from_slice(&1u16.to_le_bytes());
        stream_wav.extend_from_slice(&1u16.to_le_bytes());
        stream_wav.extend_from_slice(&48000u32.to_le_bytes());
        stream_wav.extend_from_slice(&96000u32.to_le_bytes());
        stream_wav.extend_from_slice(&2u16.to_le_bytes());
        stream_wav.extend_from_slice(&16u16.to_le_bytes());
        stream_wav.extend_from_slice(b"data");
        stream_wav.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        for _ in 0..480 {
            stream_wav.extend_from_slice(&1000i16.to_le_bytes());
        }
        let sw_path = tmp.join("stream.wav");
        fs::write(&sw_path, &stream_wav).unwrap();
        let (samples, sr) = read_wav_mono(&sw_path).unwrap();
        assert_eq!(sr, 48000);
        assert_eq!(samples.len(), 480);

        let _ = fs::remove_dir_all(&tmp);
    }
}
