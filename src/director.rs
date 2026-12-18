//! Story-to-Movie Director with JSON Validation, 2-Retry Repair, and Zero-Model Instant Autopilot (v7.3).

use crate::db::{CanonEvent, Hero};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShotRecipe {
    pub id: String,
    pub name: String,
    pub camera: String,
    pub backdrop: String,
    pub fx: Vec<String>,
    pub action: String,
    pub hit_stop: i32,
    pub smear: bool,
    pub intro_card: bool,
    pub chibi: bool,
    pub energy: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShotPlan {
    #[serde(default)]
    pub shot_index: usize,
    pub recipe_id: String,
    pub speaker_id: String,
    #[serde(default)]
    pub other_hero_id: Option<String>,
    #[serde(default = "default_emotion")]
    pub emotion: String,
    #[serde(default)]
    pub dialogue: String,
    #[serde(default)]
    pub callout_text: String,
    #[serde(default)]
    pub skin_override: Option<String>,
    #[serde(default = "default_music")]
    pub music_mood: String,
}

fn default_emotion() -> String {
    "determined".to_string()
}

fn default_music() -> String {
    "heroic_action".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MovieStoryboard {
    pub title: String,
    #[serde(default = "default_tagline")]
    pub tagline: String,
    #[serde(default)]
    pub world_state_update: String,
    pub shots: Vec<ShotPlan>,
}

fn default_tagline() -> String {
    "A HEROFORGE UNIVERSE ORIGINAL".to_string()
}

const EMBEDDED_RECIPES_JSON: &str = include_str!("../data/shot_recipes.json");

static RECIPES_CACHE: OnceLock<Vec<ShotRecipe>> = OnceLock::new();

pub fn all_recipes() -> &'static [ShotRecipe] {
    RECIPES_CACHE.get_or_init(|| {
        let raw = fs::read_to_string("data/shot_recipes.json")
            .unwrap_or_else(|_| EMBEDDED_RECIPES_JSON.to_string());
        serde_json::from_str::<Vec<ShotRecipe>>(&raw)
            .or_else(|_| serde_json::from_str::<Vec<ShotRecipe>>(EMBEDDED_RECIPES_JSON))
            .unwrap_or_default()
    })
}

pub fn recipe_map() -> HashMap<String, ShotRecipe> {
    all_recipes()
        .iter()
        .cloned()
        .map(|r| (r.id.clone(), r))
        .collect()
}

pub fn get_recipe(id: &str) -> ShotRecipe {
    let up = id.trim().to_uppercase();
    all_recipes()
        .iter()
        .find(|r| r.id == up)
        .or_else(|| all_recipes().iter().find(|r| r.id == "ROOFTOP_PARALLAX_TALK"))
        .cloned()
        .unwrap_or(ShotRecipe {
            id: "ROOFTOP_PARALLAX_TALK".to_string(),
            name: "Night Rooftop Parallax Dialogue".to_string(),
            camera: "parallax_pan_right".to_string(),
            backdrop: "rooftop_night".to_string(),
            fx: vec!["rim_light".to_string()],
            action: "talk".to_string(),
            hit_stop: 0,
            smear: false,
            intro_card: false,
            chibi: false,
            energy: 0.35,
        })
}

fn clean_dialogue(s: &str) -> String {
    let joined: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(240).collect()
}

fn extract_json_block(text: &str) -> &str {
    let t = text.trim();
    if let Some(start) = t.find('{') {
        if let Some(end) = t.rfind('}') {
            if end > start {
                return &t[start..=end];
            }
        }
    }
    t
}

pub fn direct_with_koboldcpp(
    story_prompt: &str,
    heroes: &[Hero],
    target_minutes: f64,
    canon_events: &[CanonEvent],
    kobold_url: &str,
) -> Option<MovieStoryboard> {
    if heroes.is_empty() {
        return None;
    }
    let num_shots = ((target_minutes * 14.0) as usize).clamp(8, 60);
    let hero_summary = heroes
        .iter()
        .map(|h| format!("- {} ({}, role={}, alias={})", h.hero_id, h.name, h.role, h.alias))
        .collect::<Vec<_>>()
        .join("\n");

    let canon_text = if canon_events.is_empty() {
        "Origin launch of the universe.".to_string()
    } else {
        canon_events
            .iter()
            .take(4)
            .map(|e| e.summary.as_str())
            .collect::<Vec<_>>()
            .join("; ")
    };

    let mut recipe_ids: Vec<&str> = all_recipes().iter().map(|r| r.id.as_str()).collect();
    recipe_ids.sort_unstable();
    let recipe_list = recipe_ids.join(", ");

    let system_msg = "You are an Ultimate Spider-Man 2D superhero movie director. Output ONLY valid JSON matching the exact schema. Never include markdown outside JSON. Pick recipe_id strictly from the allowed list. Keep dialogue punchy, witty, and comic-book energetic.";
    let user_msg = format!(
        "Create a {num_shots}-shot animated superhero movie storyboard JSON.\n\
         Story prompt: {story_prompt}\n\
         Available characters:\n{hero_summary}\n\
         Universe Canon so far: {canon_text}\n\
         Allowed recipe_id values: {recipe_list}\n\n\
         Schema:\n\
         {{\"title\":\"string\",\"tagline\":\"string\",\"world_state_update\":\"short continuity summary\",\
         \"shots\":[{{\"shot_index\":0,\"recipe_id\":\"HERO_FREEZE_INTRO\",\"speaker_id\":\"{}\",\
         \"other_hero_id\":\"{}\",\"emotion\":\"confident\",\"dialogue\":\"1-2 punchy sentences\",\
         \"callout_text\":\"KRAK!\",\"skin_override\":null,\"music_mood\":\"heroic_action\"}}]}}",
        heroes[0].hero_id,
        heroes.last().unwrap().hero_id
    );

    let mut messages = vec![
        json!({"role": "system", "content": system_msg}),
        json!({"role": "user", "content": user_msg}),
    ];

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(90))
        .build()
        .ok()?;

    let valid_recipes: HashSet<&str> = all_recipes().iter().map(|r| r.id.as_str()).collect();
    let valid_heroes: HashSet<&str> = heroes.iter().map(|h| h.hero_id.as_str()).collect();

    let mut last_err = String::new();
    for attempt in 0..3 {
        if attempt > 0 && !last_err.is_empty() {
            messages.push(json!({
                "role": "user",
                "content": format!("Fix the JSON error and return ONLY valid JSON: {}", last_err)
            }));
        }
        let payload = json!({
            "messages": messages,
            "max_tokens": (num_shots * 110 + 300).min(3200),
            "temperature": 0.65,
            // CRITICAL: Disable Qwen 3.5 thinking mode to prevent infinite grammar loops
            "chat_template_kwargs": { "enable_thinking": false }
        });

        let resp = match client
            .post(format!("{}/v1/chat/completions", kobold_url))
            .json(&payload)
            .send()
        {
            Ok(r) if r.status().is_success() => r,
            _ => return None,
        };

        let val: Value = match resp.json() {
            Ok(v) => v,
            Err(e) => {
                last_err = e.to_string();
                continue;
            }
        };

        let content = val
            .pointer("/choices/0/message/content")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let block = extract_json_block(content);
        match serde_json::from_str::<MovieStoryboard>(block) {
            Ok(mut sb) if sb.shots.len() >= 3 => {
                for (i, s) in sb.shots.iter_mut().enumerate() {
                    s.shot_index = i;
                    let up = s.recipe_id.trim().to_uppercase();
                    s.recipe_id = if valid_recipes.contains(up.as_str()) {
                        up
                    } else {
                        "ROOFTOP_PARALLAX_TALK".to_string()
                    };
                    s.dialogue = clean_dialogue(&s.dialogue);
                    if !valid_heroes.contains(s.speaker_id.as_str()) {
                        s.speaker_id = heroes[0].hero_id.clone();
                    }
                    if let Some(ref oid) = s.other_hero_id {
                        if !valid_heroes.contains(oid.as_str()) {
                            s.other_hero_id = None;
                        }
                    }
                }
                return Some(sb);
            }
            Ok(_) => last_err = "Storyboard must contain at least 3 shots".to_string(),
            Err(e) => last_err = e.to_string(),
        }
    }
    None
}

/// Zero-model deterministic comic director (<1ms execution in Rust).
pub fn direct_instant_autopilot(
    story_prompt: &str,
    heroes: &[Hero],
    target_minutes: f64,
    canon_events: &[CanonEvent],
) -> MovieStoryboard {
    let fallback_hero = Hero {
        hero_id: "hero_one".to_string(),
        name: "Aegis-9".to_string(),
        alias: "THE ARMORED ANCHOR".to_string(),
        role: "hero".to_string(),
        visual_prompt: "2D Western comic superhero".to_string(),
        voice_prompt: "Confident heroic baritone".to_string(),
        primary_color: "#334155".to_string(),
        secondary_color: "#f97316".to_string(),
        accent_color: "#fbbf24".to_string(),
        cape_color: "#ea580c".to_string(),
        voice_fx: "none".to_string(),
        pitch_hz: 120.0,
        locked_voice_seed: String::new(),
        rig_json: "{}".to_string(),
        active_skin: "normal".to_string(),
        created_at: 0.0,
    };
    let effective: Vec<&Hero> = if heroes.is_empty() {
        vec![&fallback_hero]
    } else {
        heroes.iter().collect()
    };

    let good_heroes: Vec<&Hero> = {
        let v: Vec<&Hero> = effective.iter().copied().filter(|h| h.role != "villain").collect();
        if v.is_empty() {
            effective.clone()
        } else {
            v
        }
    };
    let villains: Vec<&Hero> = {
        let v: Vec<&Hero> = effective.iter().copied().filter(|h| h.role == "villain").collect();
        if v.is_empty() {
            vec![*effective.last().unwrap()]
        } else {
            v
        }
    };

    let lead = good_heroes[0];
    let ally = if good_heroes.len() > 1 {
        good_heroes[1]
    } else {
        lead
    };
    let boss = villains[0];

    let clean_words: Vec<String> = story_prompt
        .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'')
        .filter(|w| w.len() > 2)
        .take(4)
        .map(|w| w.to_uppercase())
        .collect();
    let title_core = if clean_words.is_empty() {
        format!("{} RISING", lead.name.to_uppercase())
    } else {
        clean_words.join(" ")
    };
    let title = format!("{}: UNIVERSE CHRONICLES", title_core);

    let sentences: Vec<String> = story_prompt
        .split(['.', '!', '?', '\n'])
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() > 6)
        .collect();
    let hook_line = sentences
        .first()
        .cloned()
        .unwrap_or_else(|| format!("The city grid is under siege by {}.", boss.name));
    let mid_line = sentences
        .get(1)
        .cloned()
        .unwrap_or_else(|| format!("We hit {} before the orbital relay locks on!", boss.name));
    let climax_line = if sentences.len() > 2 {
        sentences.last().unwrap().clone()
    } else {
        "Time to finish this—together!".to_string()
    };

    let mut shots: Vec<ShotPlan> = Vec::new();
    #[allow(clippy::too_many_arguments)]
    fn push_shot(
        shots: &mut Vec<ShotPlan>,
        recipe_id: &str,
        speaker: &Hero,
        dialogue: String,
        other: Option<&Hero>,
        emotion: &str,
        callout: String,
        skin: Option<&str>,
        mood: &str,
    ) {
        let idx = shots.len();
        shots.push(ShotPlan {
            shot_index: idx,
            recipe_id: recipe_id.to_string(),
            speaker_id: speaker.hero_id.clone(),
            other_hero_id: other.map(|o| o.hero_id.clone()),
            emotion: emotion.to_string(),
            dialogue: clean_dialogue(&dialogue),
            callout_text: callout,
            skin_override: skin.map(|s| s.to_string()),
            music_mood: mood.to_string(),
        });
    }

    if let Some(ev) = canon_events.first() {
        push_shot(&mut shots, 
            "PREVIOUSLY_ON_RECAP",
            lead,
            format!("Previously in our universe: {}", ev.summary),
            Some(ally),
            "serious",
            "PREVIOUSLY ON...".to_string(),
            None,
            "tense_synth",
        );
    }

    push_shot(&mut shots, 
        "HERO_FREEZE_INTRO",
        lead,
        format!(
            "Yeah, that is me—{}. Normal nights are overrated anyway. {}",
            lead.name, hook_line
        ),
        None,
        "confident",
        format!("{} // {}", lead.name.to_uppercase(), lead.alias),
        None,
        "heroic_action",
    );
    push_shot(&mut shots, 
        "CHIBI_4TH_WALL_CUTAWAY",
        lead,
        "Quick rule of superheroing: if the sky turns red, stretch your hamstrings and mute the villain's monologue.".to_string(),
        None,
        "sarcastic",
        "HERO RULE #1".to_string(),
        None,
        "comedy_chibi",
    );
    if ally.hero_id != lead.hero_id {
        push_shot(&mut shots, 
            "HERO_FREEZE_INTRO",
            ally,
            format!(
                "Try focusing, {}. Sensors just spiked downtown—{}",
                lead.name, mid_line
            ),
            Some(lead),
            "sarcastic",
            format!("{} // {}", ally.name.to_uppercase(), ally.alias),
            None,
            "heroic_action",
        );
    }
    push_shot(&mut shots, 
        "VILLAIN_FREEZE_INTRO",
        boss,
        format!(
            "Look up, little heroes. {} has already rewritten the city grid—and tonight you fall!",
            boss.name
        ),
        Some(lead),
        "menacing",
        format!("{} // {}", boss.name.to_uppercase(), boss.alias),
        None,
        "tense_synth",
    );

    let desired_total = ((target_minutes * 14.0) as usize).clamp(9, 90);
    let templates: Vec<(&str, &Hero, &Hero, String, &str, &str, Option<&str>, &str)> = vec![
        ("CITY_SWING_CHASE", lead, ally, "Closing in fast! Stay on my wing and watch the rooftops!".to_string(), "determined", "WHOOSH!", None, "heroic_action"),
        ("CITY_STREET_STANDOFF", boss, lead, "You brought street tricks to a war machine. Pathetic!".to_string(), "menacing", "", None, "tense_synth"),
        ("WHIP_PAN_PUNCH", lead, boss, "Call it a street trick after you eat this kinetic punch!".to_string(), "angry", "KRAK!", None, "heroic_action"),
        ("DODGE_ACROBAT_ARC", ally, boss, "Too slow! Redirecting your shockwave right back at you!".to_string(), "sarcastic", "ZIP!", None, "heroic_action"),
        ("ENERGY_BEAM_CLASH", boss, lead, "Full power discharge! Let us see your armor survive this!".to_string(), "angry", "KSSHH!", None, "epic_finale"),
        ("ARMOR_DAMAGE_REVEAL", lead, ally, "Okay, that cracked my shoulder plate. Definitely felt that one.".to_string(), "serious", "SPARK!", Some("battle_damaged"), "tense_synth"),
        ("COMIC_BANTER_TWO_SHOT", ally, lead, "Your suit is smoking, boss. Ready for Plan B?".to_string(), "sarcastic", "", Some("battle_damaged"), "heroic_action"),
        ("POWER_CHARGE_AURA", lead, ally, format!("Always! Overcharging core power—{}", climax_line), "determined", "ZZZT!", Some("battle_damaged"), "epic_finale"),
    ];

    let mut loop_i = 0usize;
    while shots.len() < desired_total.saturating_sub(3) {
        let (rec, spk, oth, ref dlg, emo, call, skin, mood) = templates[loop_i % templates.len()];
        push_shot(&mut shots, rec, spk, dlg.clone(), Some(oth), emo, call.to_string(), skin, mood);
        loop_i += 1;
    }

    push_shot(&mut shots, 
        "FINAL_FINISHER_COMBO",
        lead,
        format!("Team strike—NOW! Shutting down {} for good!", boss.name),
        Some(boss),
        "angry",
        "KABOOM!".to_string(),
        Some("battle_damaged"),
        "epic_finale",
    );
    push_shot(&mut shots, 
        "VICTORY_SUNRISE_POSE",
        lead,
        "City is still standing, and this universe is just getting started.".to_string(),
        Some(ally),
        "confident",
        "VICTORY".to_string(),
        None,
        "heroic_action",
    );
    push_shot(&mut shots, 
        "POST_CREDIT_TEASER",
        boss,
        "Phase One failed... good. Activate Protocol Two. They have no idea what is coming next.".to_string(),
        None,
        "menacing",
        "TO BE CONTINUED...".to_string(),
        None,
        "tense_synth",
    );

    MovieStoryboard {
        title,
        tagline: format!("STARRING {} & {}", lead.name.to_uppercase(), ally.name.to_uppercase()),
        world_state_update: format!(
            "{} and {} repelled {}; {}'s armor took battle damage; Protocol Two teased.",
            lead.name, ally.name, boss.name, lead.name
        ),
        shots,
    }
}

pub fn generate_storyboard(
    story_prompt: &str,
    heroes: &[Hero],
    target_minutes: f64,
    canon_events: &[CanonEvent],
    use_kobold_ai: bool,
    kobold_url: &str,
) -> MovieStoryboard {
    if use_kobold_ai {
        if let Some(sb) = direct_with_koboldcpp(story_prompt, heroes, target_minutes, canon_events, kobold_url) {
            return sb;
        }
    }
    direct_instant_autopilot(story_prompt, heroes, target_minutes, canon_events)
}
