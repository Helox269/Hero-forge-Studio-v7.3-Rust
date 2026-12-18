//! SQLite WAL Universe Bible, Multi-Movie Canon Ledger, and Crash-Resumable Shot Cache (v7.3).

use rusqlite::{params, Connection, OptionalExtension, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_ts() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hero {
    pub hero_id: String,
    pub name: String,
    pub alias: String,
    pub role: String,
    pub visual_prompt: String,
    pub voice_prompt: String,
    pub primary_color: String,
    pub secondary_color: String,
    pub accent_color: String,
    pub cape_color: String,
    pub voice_fx: String,
    pub pitch_hz: f64,
    pub locked_voice_seed: String,
    pub rig_json: String,
    pub active_skin: String,
    pub created_at: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovieRecord {
    pub movie_id: String,
    pub title: String,
    pub story_prompt: String,
    pub target_minutes: f64,
    pub aspect_ratio: String,
    pub render_mode: String,
    pub status: String,
    pub phase: String,
    pub progress: i64,
    pub xsheet_path: String,
    pub mp4_path: String,
    pub srt_path: String,
    pub thumbnail_path: String,
    pub shorts_json: String,
    pub error_msg: String,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedShot {
    pub shot_key: String,
    pub movie_id: String,
    pub shot_index: i64,
    pub content_hash: String,
    pub recipe_id: String,
    pub status: String,
    pub audio_path: String,
    pub visemes_json: String,
    pub duration_sec: f64,
    pub payload_json: String,
    pub render_clip_path: String,
    pub engine_tag: String,
    pub updated_at: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanonEvent {
    pub id: i64,
    pub movie_id: String,
    pub hero_id: String,
    pub event_type: String,
    pub summary: String,
    pub world_state_json: String,
    pub created_at: f64,
}

#[derive(Clone)]
pub struct UniverseDB {
    pub db_path: PathBuf,
}

impl UniverseDB {
    pub fn new(db_path: PathBuf) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }
        let db = Self { db_path };
        db.init_schema()?;
        db.migrate_schema()?;
        db.seed_starter_heroes()?;
        Ok(db)
    }

    pub fn open_conn(&self) -> Result<Connection> {
        let conn = Connection::open(&self.db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA busy_timeout=5000;
             PRAGMA synchronous=NORMAL;",
        )?;
        Ok(conn)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.open_conn()?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS heroes (
                hero_id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                alias TEXT DEFAULT '',
                role TEXT DEFAULT 'hero',
                visual_prompt TEXT NOT NULL,
                voice_prompt TEXT NOT NULL,
                primary_color TEXT DEFAULT '#e11d48',
                secondary_color TEXT DEFAULT '#1e293b',
                accent_color TEXT DEFAULT '#f59e0b',
                cape_color TEXT DEFAULT '#f97316',
                voice_fx TEXT DEFAULT 'none',
                pitch_hz REAL DEFAULT 125.0,
                locked_voice_seed TEXT DEFAULT '',
                rig_json TEXT DEFAULT '{}',
                active_skin TEXT DEFAULT 'normal',
                created_at REAL NOT NULL
            );

            CREATE TABLE IF NOT EXISTS movies (
                movie_id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                story_prompt TEXT NOT NULL,
                target_minutes REAL DEFAULT 1.0,
                aspect_ratio TEXT DEFAULT '16:9',
                render_mode TEXT DEFAULT 'turbo',
                status TEXT DEFAULT 'queued',
                phase TEXT DEFAULT 'init',
                progress INTEGER DEFAULT 0,
                xsheet_path TEXT DEFAULT '',
                mp4_path TEXT DEFAULT '',
                srt_path TEXT DEFAULT '',
                thumbnail_path TEXT DEFAULT '',
                shorts_json TEXT DEFAULT '[]',
                error_msg TEXT DEFAULT '',
                created_at REAL NOT NULL,
                updated_at REAL NOT NULL
            );

            CREATE TABLE IF NOT EXISTS shots (
                shot_key TEXT PRIMARY KEY,
                movie_id TEXT NOT NULL,
                shot_index INTEGER NOT NULL,
                content_hash TEXT NOT NULL,
                recipe_id TEXT NOT NULL,
                status TEXT DEFAULT 'pending',
                audio_path TEXT DEFAULT '',
                visemes_json TEXT DEFAULT '[]',
                duration_sec REAL DEFAULT 2.5,
                payload_json TEXT DEFAULT '{}',
                render_clip_path TEXT DEFAULT '',
                engine_tag TEXT DEFAULT 'starter',
                updated_at REAL NOT NULL
            );

            CREATE TABLE IF NOT EXISTS canon_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                movie_id TEXT NOT NULL,
                hero_id TEXT DEFAULT '',
                event_type TEXT NOT NULL,
                summary TEXT NOT NULL,
                world_state_json TEXT DEFAULT '{}',
                created_at REAL NOT NULL
            );",
        )?;
        Ok(())
    }


    fn migrate_schema(&self) -> Result<()> {
        let conn = self.open_conn()?;
        let mut stmt = conn.prepare("PRAGMA table_info(shots)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(|r| r.ok())
            .collect();
        if !cols.iter().any(|c| c == "render_clip_path") {
            let _ = conn.execute("ALTER TABLE shots ADD COLUMN render_clip_path TEXT DEFAULT ''", []);
        }
        if !cols.iter().any(|c| c == "engine_tag") {
            let _ = conn.execute("ALTER TABLE shots ADD COLUMN engine_tag TEXT DEFAULT 'starter'", []);
        }
        Ok(())
    }

    fn seed_starter_heroes(&self) -> Result<()> {
        if !self.list_heroes()?.is_empty() {
            return Ok(());
        }
        let starters = vec![
            Hero {
                hero_id: "aegis_9".to_string(),
                name: "Aegis-9".to_string(),
                alias: "THE ARMORED ANCHOR".to_string(),
                role: "hero".to_string(),
                visual_prompt: "2D Western comic superhero in matte gunmetal and hazard-orange modular exosuit, glowing amber visor, bold black ink outlines, cel shaded".to_string(),
                voice_prompt: "Confident mid-20s male hero, deep resonant baritone, tactical delivery, subtle armored helmet radio filter".to_string(),
                primary_color: "#334155".to_string(),
                secondary_color: "#f97316".to_string(),
                accent_color: "#fbbf24".to_string(),
                cape_color: "#ea580c".to_string(),
                voice_fx: "helmet_comms".to_string(),
                pitch_hz: 112.0,
                locked_voice_seed: String::new(),
                rig_json: "{}".to_string(),
                active_skin: "normal".to_string(),
                created_at: now_ts(),
            },
            Hero {
                hero_id: "vespera".to_string(),
                name: "Vespera".to_string(),
                alias: "SOUND & SHADOW STRIKER".to_string(),
                role: "hero".to_string(),
                visual_prompt: "2D Western comic superheroine in sleek charcoal stealth suit with glowing neon cyan acoustic gauntlets, bold black ink outlines, cel shaded".to_string(),
                voice_prompt: "Sharp sarcastic early-20s female hero, crisp energetic alto, fast witty delivery".to_string(),
                primary_color: "#1e1b4b".to_string(),
                secondary_color: "#06b6d4".to_string(),
                accent_color: "#38bdf8".to_string(),
                cape_color: "#0e7490".to_string(),
                voice_fx: "none".to_string(),
                pitch_hz: 205.0,
                locked_voice_seed: String::new(),
                rig_json: "{}".to_string(),
                active_skin: "normal".to_string(),
                created_at: now_ts() + 0.001,
            },
            Hero {
                hero_id: "choir_prime".to_string(),
                name: "Choir Prime".to_string(),
                alias: "ROGUE ORBITAL AI".to_string(),
                role: "villain".to_string(),
                visual_prompt: "2D Western comic robotic supervillain in obsidian chrome armor with crimson visor core and energy cape, bold black ink outlines, cel shaded".to_string(),
                voice_prompt: "Menacing cold robotic supervillain, deep reverberating synthetic voice with harmonic distortion".to_string(),
                primary_color: "#18181b".to_string(),
                secondary_color: "#dc2626".to_string(),
                accent_color: "#f43f5e".to_string(),
                cape_color: "#991b1b".to_string(),
                voice_fx: "monster_villain".to_string(),
                pitch_hz: 86.0,
                locked_voice_seed: String::new(),
                rig_json: "{}".to_string(),
                active_skin: "normal".to_string(),
                created_at: now_ts() + 0.002,
            },
        ];
        for h in starters {
            let _ = self.upsert_hero(&h)?;
        }
        Ok(())
    }

    fn row_to_hero(row: &rusqlite::Row) -> Result<Hero> {
        Ok(Hero {
            hero_id: row.get(0)?,
            name: row.get(1)?,
            alias: row.get(2)?,
            role: row.get(3)?,
            visual_prompt: row.get(4)?,
            voice_prompt: row.get(5)?,
            primary_color: row.get(6)?,
            secondary_color: row.get(7)?,
            accent_color: row.get(8)?,
            cape_color: row.get(9)?,
            voice_fx: row.get(10)?,
            pitch_hz: row.get(11)?,
            locked_voice_seed: row.get(12)?,
            rig_json: row.get(13)?,
            active_skin: row.get(14)?,
            created_at: row.get(15)?,
        })
    }

    pub fn list_heroes(&self) -> Result<Vec<Hero>> {
        let conn = self.open_conn()?;
        let mut stmt = conn.prepare(
            "SELECT hero_id, name, alias, role, visual_prompt, voice_prompt,
                    primary_color, secondary_color, accent_color, cape_color,
                    voice_fx, pitch_hz, locked_voice_seed, rig_json, active_skin, created_at
             FROM heroes ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], Self::row_to_hero)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_hero(&self, hero_id: &str) -> Result<Option<Hero>> {
        let conn = self.open_conn()?;
        conn.query_row(
            "SELECT hero_id, name, alias, role, visual_prompt, voice_prompt,
                    primary_color, secondary_color, accent_color, cape_color,
                    voice_fx, pitch_hz, locked_voice_seed, rig_json, active_skin, created_at
             FROM heroes WHERE hero_id = ?1",
            params![hero_id],
            Self::row_to_hero,
        )
        .optional()
    }

    pub fn upsert_hero(&self, hero: &Hero) -> Result<Hero> {
        let hero_id = hero
            .hero_id
            .trim()
            .to_lowercase()
            .replace([' ', '-'], "_");
        let now = if hero.created_at > 0.0 {
            hero.created_at
        } else {
            now_ts()
        };
        let conn = self.open_conn()?;
        conn.execute(
            "INSERT INTO heroes (
                hero_id, name, alias, role, visual_prompt, voice_prompt,
                primary_color, secondary_color, accent_color, cape_color,
                voice_fx, pitch_hz, locked_voice_seed, rig_json, active_skin, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
            ON CONFLICT(hero_id) DO UPDATE SET
                name=excluded.name,
                alias=excluded.alias,
                role=excluded.role,
                visual_prompt=excluded.visual_prompt,
                voice_prompt=excluded.voice_prompt,
                primary_color=excluded.primary_color,
                secondary_color=excluded.secondary_color,
                accent_color=excluded.accent_color,
                cape_color=excluded.cape_color,
                voice_fx=excluded.voice_fx,
                pitch_hz=excluded.pitch_hz,
                locked_voice_seed=COALESCE(NULLIF(excluded.locked_voice_seed, ''), heroes.locked_voice_seed),
                rig_json=CASE WHEN excluded.rig_json != '{}' THEN excluded.rig_json ELSE heroes.rig_json END,
                active_skin=excluded.active_skin",
            params![
                hero_id,
                hero.name,
                hero.alias,
                hero.role,
                hero.visual_prompt,
                hero.voice_prompt,
                hero.primary_color,
                hero.secondary_color,
                hero.accent_color,
                hero.cape_color,
                hero.voice_fx,
                hero.pitch_hz,
                hero.locked_voice_seed,
                hero.rig_json,
                hero.active_skin,
                now,
            ],
        )?;
        Ok(self.get_hero(&hero_id)?.unwrap_or_else(|| hero.clone()))
    }

    pub fn delete_hero(&self, hero_id: &str) -> Result<()> {
        let conn = self.open_conn()?;
        conn.execute("DELETE FROM heroes WHERE hero_id = ?1", params![hero_id])?;
        Ok(())
    }

    fn row_to_movie(row: &rusqlite::Row) -> Result<MovieRecord> {
        Ok(MovieRecord {
            movie_id: row.get(0)?,
            title: row.get(1)?,
            story_prompt: row.get(2)?,
            target_minutes: row.get(3)?,
            aspect_ratio: row.get(4)?,
            render_mode: row.get(5)?,
            status: row.get(6)?,
            phase: row.get(7)?,
            progress: row.get(8)?,
            xsheet_path: row.get(9)?,
            mp4_path: row.get(10)?,
            srt_path: row.get(11)?,
            thumbnail_path: row.get(12)?,
            shorts_json: row.get(13)?,
            error_msg: row.get(14)?,
            created_at: row.get(15)?,
            updated_at: row.get(16)?,
        })
    }

    pub fn create_movie(
        &self,
        movie_id: &str,
        title: &str,
        story_prompt: &str,
        target_minutes: f64,
        aspect_ratio: &str,
        render_mode: &str,
    ) -> Result<MovieRecord> {
        let now = now_ts();
        let conn = self.open_conn()?;
        conn.execute(
            "INSERT INTO movies (
                movie_id, title, story_prompt, target_minutes, aspect_ratio, render_mode,
                status, phase, progress, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'queued', 'init', 0, ?7, ?8)",
            params![
                movie_id,
                title,
                story_prompt,
                target_minutes,
                aspect_ratio,
                render_mode,
                now,
                now
            ],
        )?;
        Ok(self.get_movie(movie_id)?.expect("inserted movie"))
    }

    pub fn get_movie(&self, movie_id: &str) -> Result<Option<MovieRecord>> {
        let conn = self.open_conn()?;
        conn.query_row(
            "SELECT movie_id, title, story_prompt, target_minutes, aspect_ratio, render_mode,
                    status, phase, progress, xsheet_path, mp4_path, srt_path, thumbnail_path,
                    shorts_json, error_msg, created_at, updated_at
             FROM movies WHERE movie_id = ?1",
            params![movie_id],
            Self::row_to_movie,
        )
        .optional()
    }

    pub fn list_movies(&self) -> Result<Vec<MovieRecord>> {
        let conn = self.open_conn()?;
        let mut stmt = conn.prepare(
            "SELECT movie_id, title, story_prompt, target_minutes, aspect_ratio, render_mode,
                    status, phase, progress, xsheet_path, mp4_path, srt_path, thumbnail_path,
                    shorts_json, error_msg, created_at, updated_at
             FROM movies ORDER BY created_at DESC LIMIT 30",
        )?;
        let rows = stmt.query_map([], Self::row_to_movie)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn update_movie_status(
        &self,
        movie_id: &str,
        status: Option<&str>,
        phase: Option<&str>,
        progress: Option<i64>,
        title: Option<&str>,
    ) -> Result<()> {
        let conn = self.open_conn()?;
        let now = now_ts();
        if let Some(s) = status {
            conn.execute(
                "UPDATE movies SET status = ?1, updated_at = ?2 WHERE movie_id = ?3",
                params![s, now, movie_id],
            )?;
        }
        if let Some(p) = phase {
            conn.execute(
                "UPDATE movies SET phase = ?1, updated_at = ?2 WHERE movie_id = ?3",
                params![p, now, movie_id],
            )?;
        }
        if let Some(pr) = progress {
            conn.execute(
                "UPDATE movies SET progress = ?1, updated_at = ?2 WHERE movie_id = ?3",
                params![pr, now, movie_id],
            )?;
        }
        if let Some(t) = title {
            conn.execute(
                "UPDATE movies SET title = ?1, updated_at = ?2 WHERE movie_id = ?3",
                params![t, now, movie_id],
            )?;
        }
        Ok(())
    }

    pub fn update_movie_artifacts(
        &self,
        movie_id: &str,
        xsheet_path: Option<&str>,
        mp4_path: Option<&str>,
        srt_path: Option<&str>,
        thumbnail_path: Option<&str>,
        shorts_json: Option<&str>,
        error_msg: Option<&str>,
    ) -> Result<()> {
        let conn = self.open_conn()?;
        let now = now_ts();
        if let Some(v) = xsheet_path {
            conn.execute(
                "UPDATE movies SET xsheet_path = ?1, updated_at = ?2 WHERE movie_id = ?3",
                params![v, now, movie_id],
            )?;
        }
        if let Some(v) = mp4_path {
            conn.execute(
                "UPDATE movies SET mp4_path = ?1, updated_at = ?2 WHERE movie_id = ?3",
                params![v, now, movie_id],
            )?;
        }
        if let Some(v) = srt_path {
            conn.execute(
                "UPDATE movies SET srt_path = ?1, updated_at = ?2 WHERE movie_id = ?3",
                params![v, now, movie_id],
            )?;
        }
        if let Some(v) = thumbnail_path {
            conn.execute(
                "UPDATE movies SET thumbnail_path = ?1, updated_at = ?2 WHERE movie_id = ?3",
                params![v, now, movie_id],
            )?;
        }
        if let Some(v) = shorts_json {
            conn.execute(
                "UPDATE movies SET shorts_json = ?1, updated_at = ?2 WHERE movie_id = ?3",
                params![v, now, movie_id],
            )?;
        }
        if let Some(v) = error_msg {
            conn.execute(
                "UPDATE movies SET error_msg = ?1, updated_at = ?2 WHERE movie_id = ?3",
                params![v, now, movie_id],
            )?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_shot(
        &self,
        movie_id: &str,
        shot_index: usize,
        content_hash: &str,
        recipe_id: &str,
        status: &str,
        audio_path: &str,
        visemes_json: &str,
        duration_sec: f64,
        payload_json: &str,
        render_clip_path: &str,
        engine_tag: &str,
    ) -> Result<()> {
        let shot_key = format!("{}:{:04}", movie_id, shot_index);
        let conn = self.open_conn()?;
        conn.execute(
            "INSERT INTO shots (
                shot_key, movie_id, shot_index, content_hash, recipe_id,
                status, audio_path, visemes_json, duration_sec, payload_json,
                render_clip_path, engine_tag, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
            ON CONFLICT(shot_key) DO UPDATE SET
                content_hash=excluded.content_hash,
                recipe_id=excluded.recipe_id,
                status=excluded.status,
                audio_path=excluded.audio_path,
                visemes_json=excluded.visemes_json,
                duration_sec=excluded.duration_sec,
                payload_json=excluded.payload_json,
                render_clip_path=excluded.render_clip_path,
                engine_tag=excluded.engine_tag,
                updated_at=excluded.updated_at",
            params![
                shot_key,
                movie_id,
                shot_index as i64,
                content_hash,
                recipe_id,
                status,
                audio_path,
                visemes_json,
                duration_sec,
                payload_json,
                render_clip_path,
                engine_tag,
                now_ts(),
            ],
        )?;
        Ok(())
    }

    pub fn get_cached_shot(
        &self,
        movie_id: &str,
        shot_index: usize,
        content_hash: &str,
    ) -> Result<Option<CachedShot>> {
        let shot_key = format!("{}:{:04}", movie_id, shot_index);
        let conn = self.open_conn()?;
        conn.query_row(
            "SELECT shot_key, movie_id, shot_index, content_hash, recipe_id,
                    status, audio_path, visemes_json, duration_sec, payload_json,
                    render_clip_path, engine_tag, updated_at
             FROM shots WHERE shot_key = ?1 AND content_hash = ?2 AND status = 'done'",
            params![shot_key, content_hash],
            |row| {
                Ok(CachedShot {
                    shot_key: row.get(0)?,
                    movie_id: row.get(1)?,
                    shot_index: row.get(2)?,
                    content_hash: row.get(3)?,
                    recipe_id: row.get(4)?,
                    status: row.get(5)?,
                    audio_path: row.get(6)?,
                    visemes_json: row.get(7)?,
                    duration_sec: row.get(8)?,
                    payload_json: row.get(9)?,
                    render_clip_path: row.get(10)?,
                    engine_tag: row.get(11)?,
                    updated_at: row.get(12)?,
                })
            },
        )
        .optional()
    }

    pub fn add_canon_event(
        &self,
        movie_id: &str,
        event_type: &str,
        summary: &str,
        hero_id: &str,
        world_state: &Value,
    ) -> Result<()> {
        let conn = self.open_conn()?;
        conn.execute(
            "INSERT INTO canon_events (movie_id, hero_id, event_type, summary, world_state_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                movie_id,
                hero_id,
                event_type,
                summary,
                world_state.to_string(),
                now_ts(),
            ],
        )?;
        Ok(())
    }

    pub fn recent_canon_events(&self, limit: usize) -> Result<Vec<CanonEvent>> {
        let conn = self.open_conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, movie_id, hero_id, event_type, summary, world_state_json, created_at
             FROM canon_events ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(CanonEvent {
                id: row.get(0)?,
                movie_id: row.get(1)?,
                hero_id: row.get(2)?,
                event_type: row.get(3)?,
                summary: row.get(4)?,
                world_state_json: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    #[allow(dead_code)]
    pub fn path(&self) -> &Path {
        &self.db_path
    }
}

#[allow(dead_code)]
pub fn hero_to_json_map(heroes: &[Hero]) -> serde_json::Map<String, Value> {
    let mut map = serde_json::Map::new();
    for h in heroes {
        map.insert(h.hero_id.clone(), json!(h));
    }
    map
}
