//! Shared 2D Rig Runtime (Full Native Rust Parity with stage/rig.js).
//! Supports articulated PNG limbs, deterministic Verlet cape physics, battle_damaged skins,
//! joint rotation around pivot anchors, smear streaks, and Rhubarb lip-sync overlay.

use crate::hardware::vault_dir;
use image::{Rgb, RgbImage, Rgba, RgbaImage};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy)]
pub struct PoseAngles {
    pub torso: f64,
    pub head: f64,
    pub arm_back: f64,
    pub arm_front: f64,
    pub leg_l: f64,
    pub leg_r: f64,
}

pub fn base_pose_for_action(action: &str) -> PoseAngles {
    match action {
        "talk" => PoseAngles { torso: 2.0, head: -4.0, arm_back: 10.0, arm_front: -25.0, leg_l: 6.0, leg_r: -6.0 },
        "hero_pose" => PoseAngles { torso: -5.0, head: -6.0, arm_back: 28.0, arm_front: -48.0, leg_l: 16.0, leg_r: -14.0 },
        "villain_loom" => PoseAngles { torso: 6.0, head: 8.0, arm_back: 35.0, arm_front: -35.0, leg_l: 12.0, leg_r: -12.0 },
        "standoff" => PoseAngles { torso: 4.0, head: -2.0, arm_back: 22.0, arm_front: -52.0, leg_l: 18.0, leg_r: -16.0 },
        "punch" => PoseAngles { torso: 14.0, head: -6.0, arm_back: 42.0, arm_front: -92.0, leg_l: 22.0, leg_r: -22.0 },
        "smash" => PoseAngles { torso: 20.0, head: 10.0, arm_back: -120.0, arm_front: -115.0, leg_l: 24.0, leg_r: -18.0 },
        "uppercut" => PoseAngles { torso: -12.0, head: -14.0, arm_back: 32.0, arm_front: -138.0, leg_l: 18.0, leg_r: -20.0 },
        "dash" => PoseAngles { torso: 22.0, head: -12.0, arm_back: 55.0, arm_front: -30.0, leg_l: 35.0, leg_r: -32.0 },
        "dodge" => PoseAngles { torso: -24.0, head: 12.0, arm_back: -40.0, arm_front: 45.0, leg_l: -25.0, leg_r: 28.0 },
        "land" => PoseAngles { torso: 26.0, head: -10.0, arm_back: 48.0, arm_front: -65.0, leg_l: 34.0, leg_r: -28.0 },
        "power_charge" => PoseAngles { torso: -10.0, head: -16.0, arm_back: 55.0, arm_front: -55.0, leg_l: 20.0, leg_r: -20.0 },
        "beam_blast" => PoseAngles { torso: 8.0, head: -4.0, arm_back: -75.0, arm_front: -88.0, leg_l: 22.0, leg_r: -20.0 },
        "damaged_stance" => PoseAngles { torso: 12.0, head: 14.0, arm_back: 18.0, arm_front: -12.0, leg_l: 14.0, leg_r: -10.0 },
        "alert_stance" => PoseAngles { torso: -6.0, head: -8.0, arm_back: 24.0, arm_front: -40.0, leg_l: 15.0, leg_r: -15.0 },
        "closeup_glare" => PoseAngles { torso: 0.0, head: 4.0, arm_back: 10.0, arm_front: -15.0, leg_l: 6.0, leg_r: -6.0 },
        "chibi_explain" => PoseAngles { torso: 0.0, head: -8.0, arm_back: 20.0, arm_front: -62.0, leg_l: 12.0, leg_r: -12.0 },
        _ => PoseAngles { torso: 0.0, head: 0.0, arm_back: 12.0, arm_front: -18.0, leg_l: 8.0, leg_r: -8.0 },
    }
}

pub fn compute_pose_angles(action: &str, step_frame: i32) -> PoseAngles {
    let mut base = base_pose_for_action(action);
    let sf = step_frame as f64;
    let breath = (sf * 0.32).sin();
    base.torso += breath * 2.2;
    base.head += (sf * 0.24).sin() * 3.0;
    base.arm_back += breath * 4.0;

    if matches!(action, "punch" | "smash" | "uppercut" | "beam_blast") {
        let phase = ((step_frame.rem_euclid(12)) as f64) / 12.0;
        if phase < 0.25 {
            base.arm_front += 42.0;
            base.torso -= 10.0;
        } else if phase < 0.62 {
            base.arm_front -= 24.0;
            base.torso += 8.0;
        } else {
            base.arm_front -= 6.0;
        }
    } else if matches!(action, "dash" | "dodge") {
        let swing = (sf * 0.9).sin() * 24.0;
        base.leg_l += swing;
        base.leg_r -= swing;
        base.arm_front -= swing * 0.6;
    }
    base
}

/// Deterministic stateless Verlet cape chain (exact math parity with stage/rig.js).
pub fn simulate_verlet_cape(
    anchor_x: f64,
    anchor_y: f64,
    scale: f64,
    facing: f64,
    step_frame: i32,
    segments: usize,
    wind: f64,
    gravity: f64,
) -> Vec<(f64, f64)> {
    let segs = segments.max(2);
    let seg_len = 26.0 * scale;
    let mut pts: Vec<[f64; 2]> = (0..segs)
        .map(|i| {
            let fi = i as f64;
            [
                anchor_x - facing * fi * seg_len * 0.55,
                anchor_y + fi * seg_len * 0.72,
            ]
        })
        .collect();
    let mut prev = pts.clone();

    let sim_steps = 18;
    let base_t = (step_frame - sim_steps).max(0);
    for k in 0..sim_steps {
        let t = (base_t + k) as f64;
        let gust = (wind * 18.0 + (t * 0.55).sin() * 9.5 + (t * 0.23).cos() * 4.0) * scale;
        for i in 1..segs {
            let vx = (pts[i][0] - prev[i][0]) * 0.86;
            let vy = (pts[i][1] - prev[i][1]) * 0.86;
            prev[i] = pts[i];
            pts[i][0] += vx - facing * gust * (0.28 + 0.08 * i as f64);
            pts[i][1] += vy + gravity * 14.0 * scale;
        }
        for _ in 0..3 {
            pts[0] = [anchor_x, anchor_y];
            for i in 1..segs {
                let dx = pts[i][0] - pts[i - 1][0];
                let dy = pts[i][1] - pts[i - 1][1];
                let d = dx.hypot(dy).max(1e-5);
                let diff = (d - seg_len) / d;
                if i == 1 {
                    pts[i][0] -= dx * diff;
                    pts[i][1] -= dy * diff;
                } else {
                    pts[i - 1][0] += dx * diff * 0.35;
                    pts[i - 1][1] += dy * diff * 0.35;
                    pts[i][0] -= dx * diff * 0.65;
                    pts[i][1] -= dy * diff * 0.65;
                }
            }
        }
    }
    pts.into_iter()
        .map(|p| ((p[0] * 10.0).round() / 10.0, (p[1] * 10.0).round() / 10.0))
        .collect()
}

pub fn normalize_hero_rig(hero_val: &Value) -> Option<Value> {
    let mut rig: Option<Value> = None;
    if let Some(rd) = hero_val.get("rig_data") {
        if rd.get("skins").is_some() {
            rig = Some(rd.clone());
        }
    }
    if rig.is_none() {
        if let Some(rj) = hero_val.get("rig_json") {
            if rj.is_object() && rj.get("skins").is_some() {
                rig = Some(rj.clone());
            } else if let Some(s) = rj.as_str() {
                let trimmed = s.trim();
                if !trimmed.is_empty() && trimmed != "{}" {
                    if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
                        if parsed.get("skins").is_some() {
                            rig = Some(parsed);
                        }
                    }
                }
            }
        }
    }
    if rig.is_none() {
        if let Some(hid) = hero_val.get("hero_id").and_then(|v| v.as_str()) {
            let candidate = vault_dir()
                .join(hid)
                .join("rig_parts")
                .join(format!("{}_rig.json", hid));
            if candidate.is_file() {
                if let Ok(raw) = fs::read_to_string(&candidate) {
                    if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                        rig = Some(parsed);
                    }
                }
            }
        }
    }

    let r = rig?;
    let torso_path = r.pointer("/skins/normal/torso")?.as_str()?;
    if Path::new(torso_path).is_file() {
        Some(r)
    } else {
        None
    }
}

pub fn parse_hex_rgb(hex: &str, fallback: [u8; 3]) -> [u8; 3] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return [r, g, b];
        }
    }
    fallback
}

fn blend_pixel_rgb(canvas: &mut RgbImage, x: i32, y: i32, src: Rgba<u8>) {
    if x < 0 || y < 0 || x >= canvas.width() as i32 || y >= canvas.height() as i32 {
        return;
    }
    let sa = src[3] as f32 / 255.0;
    if sa <= 0.004 {
        return;
    }
    let p = canvas.get_pixel_mut(x as u32, y as u32);
    if sa >= 0.996 {
        *p = Rgb([src[0], src[1], src[2]]);
    } else {
        let inv = 1.0 - sa;
        p[0] = (src[0] as f32 * sa + p[0] as f32 * inv).clamp(0.0, 255.0) as u8;
        p[1] = (src[1] as f32 * sa + p[1] as f32 * inv).clamp(0.0, 255.0) as u8;
        p[2] = (src[2] as f32 * sa + p[2] as f32 * inv).clamp(0.0, 255.0) as u8;
    }
}

fn fill_ellipse_alpha(canvas: &mut RgbImage, cx: f64, cy: f64, rx: f64, ry: f64, col: Rgba<u8>) {
    if rx <= 0.5 || ry <= 0.5 {
        return;
    }
    let x0 = (cx - rx).floor() as i32;
    let x1 = (cx + rx).ceil() as i32;
    let y0 = (cy - ry).floor() as i32;
    let y1 = (cy + ry).ceil() as i32;
    for y in y0..=y1 {
        let dy = (y as f64 - cy) / ry;
        let dy2 = dy * dy;
        if dy2 > 1.0 {
            continue;
        }
        for x in x0..=x1 {
            let dx = (x as f64 - cx) / rx;
            if dx * dx + dy2 <= 1.0 {
                blend_pixel_rgb(canvas, x, y, col);
            }
        }
    }
}

fn fill_polygon_alpha(canvas: &mut RgbImage, pts: &[(f64, f64)], col: Rgba<u8>) {
    if pts.len() < 3 {
        return;
    }
    let min_y = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min).floor() as i32;
    let max_y = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max).ceil() as i32;
    let h = canvas.height() as i32;
    let mut xs = Vec::with_capacity(pts.len());
    for y in min_y.max(0)..=max_y.min(h - 1) {
        let fy = y as f64 + 0.5;
        xs.clear();
        for i in 0..pts.len() {
            let (x1, y1) = pts[i];
            let (x2, y2) = pts[(i + 1) % pts.len()];
            if (y1 <= fy && y2 > fy) || (y2 <= fy && y1 > fy) {
                let t = (fy - y1) / (y2 - y1);
                xs.push(x1 + t * (x2 - x1));
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for pair in xs.chunks_exact(2) {
            let start = pair[0].floor() as i32;
            let end = pair[1].ceil() as i32;
            for x in start..=end {
                blend_pixel_rgb(canvas, x, y, col);
            }
        }
    }
}

/// Inverse-mapped pivot-centered rotation + scale + optional horizontal flip onto RGB canvas.
fn composite_rotated_part(
    canvas: &mut RgbImage,
    part: &RgbaImage,
    pivot: (f64, f64),
    target: (f64, f64),
    angle_deg: f64,
    scale: f64,
    flip_x: bool,
) {
    if scale <= 0.01 {
        return;
    }
    let (pw, ph) = (part.width() as f64, part.height() as f64);
    let ang = (angle_deg * if flip_x { -1.0 } else { 1.0 }).to_radians();
    let cos_a = ang.cos();
    let sin_a = ang.sin();

    // Compute screen-space bounding box of the 4 corners
    let corners = [(0.0, 0.0), (pw, 0.0), (pw, ph), (0.0, ph)];
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (cx, cy) in corners {
        let lx = (cx - pivot.0) * scale * if flip_x { -1.0 } else { 1.0 };
        let ly = (cy - pivot.1) * scale;
        let rx = target.0 + lx * cos_a - ly * sin_a;
        let ry = target.1 + lx * sin_a + ly * cos_a;
        min_x = min_x.min(rx);
        max_x = max_x.max(rx);
        min_y = min_y.min(ry);
        max_y = max_y.max(ry);
    }

    let x0 = (min_x.floor() as i32).max(0);
    let x1 = (max_x.ceil() as i32).min(canvas.width() as i32 - 1);
    let y0 = (min_y.floor() as i32).max(0);
    let y1 = (max_y.ceil() as i32).min(canvas.height() as i32 - 1);
    let inv_scale = 1.0 / scale;

    for sy in y0..=y1 {
        let dy = sy as f64 - target.1;
        for sx in x0..=x1 {
            let dx = sx as f64 - target.0;
            // Inverse rotate
            let lx = dx * cos_a + dy * sin_a;
            let ly = -dx * sin_a + dy * cos_a;
            let ux = lx * inv_scale * if flip_x { -1.0 } else { 1.0 } + pivot.0;
            let uy = ly * inv_scale + pivot.1;
            if ux >= 0.0 && ux < pw && uy >= 0.0 && uy < ph {
                let px = *part.get_pixel(ux as u32, uy as u32);
                if px[3] > 2 {
                    blend_pixel_rgb(canvas, sx, sy, px);
                }
            }
        }
    }
}

/// Render an uploaded/AI-generated layered PNG hero rig onto base_rgb.
/// Returns true if a PNG rig was drawn, false if caller should fall back to procedural vector hero.
#[allow(clippy::too_many_arguments)]
pub fn draw_rigged_hero_rgb(
    canvas: &mut RgbImage,
    hero: &Value,
    cx: f64,
    cy: f64,
    mut scale: f64,
    facing: f64,
    step_frame: i32,
    action: &str,
    viseme: &str,
    damaged: bool,
    chibi: bool,
    smear: bool,
    part_cache: &mut HashMap<String, RgbaImage>,
) -> bool {
    let Some(rig) = normalize_hero_rig(hero) else {
        return false;
    };

    let skin_key = if damaged && rig.pointer("/skins/battle_damaged").is_some() {
        "battle_damaged"
    } else {
        "normal"
    };
    let Some(skin_parts) = rig.pointer(&format!("/skins/{}", skin_key)) else {
        return false;
    };
    let meta = rig.get("part_meta");

    if chibi {
        scale *= 0.88;
    }
    let part_scale = scale * 0.42;
    let angles = compute_pose_angles(action, step_frame);
    let breath_y = (step_frame as f64 * 0.32).sin() * 4.0 * scale;
    let flip_x = facing < 0.0;

    // 1. Ground contact shadow
    fill_ellipse_alpha(
        canvas,
        cx,
        cy + 125.0 * scale,
        84.0 * scale,
        20.0 * scale,
        Rgba([8, 8, 14, 190]),
    );

    // 2. Deterministic Verlet Cape behind body
    let cape_enabled = rig
        .pointer("/cape_physics/enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    if cape_enabled {
        let segs = rig
            .pointer("/cape_physics/segments")
            .and_then(|v| v.as_u64())
            .unwrap_or(6) as usize;
        let wind = rig
            .pointer("/cape_physics/wind")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.35);
        let gravity = rig
            .pointer("/cape_physics/gravity")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.42);
        let spine = simulate_verlet_cape(
            cx - facing * 16.0 * scale,
            cy - 44.0 * scale + breath_y,
            scale,
            facing,
            step_frame,
            segs,
            wind,
            gravity,
        );
        let c_rgb = parse_hex_rgb(
            hero.get("cape_color").and_then(|v| v.as_str()).unwrap_or("#ea580c"),
            [234, 88, 12],
        );
        let mut poly: Vec<(f64, f64)> = spine
            .iter()
            .enumerate()
            .map(|(i, p)| (p.0 - facing * (6.0 + i as f64 * 5.0) * scale, p.1))
            .collect();
        for (i, p) in spine.iter().enumerate().rev() {
            poly.push((
                p.0 + facing * (10.0 + i as f64 * 7.0) * scale,
                p.1 + 4.0 * scale,
            ));
        }
        fill_polygon_alpha(canvas, &poly, Rgba([c_rgb[0], c_rgb[1], c_rgb[2], 245]));
    }

    let mut draw_part = |canvas: &mut RgbImage, part_key: &str, ang: f64, extra_scale: f64| {
        let Some(p_str) = skin_parts.get(part_key).and_then(|v| v.as_str()) else {
            return;
        };
        if !part_cache.contains_key(p_str) {
            if let Ok(dyn_img) = image::open(p_str) {
                part_cache.insert(p_str.to_string(), dyn_img.to_rgba8());
            }
        }
        let Some(im) = part_cache.get(p_str) else {
            return;
        };
        let pm = meta.and_then(|m| m.get(part_key));
        let piv_x = pm
            .and_then(|m| m.pointer("/pivot/0"))
            .and_then(|v| v.as_f64())
            .unwrap_or(im.width() as f64 * 0.5);
        let piv_y = pm
            .and_then(|m| m.pointer("/pivot/1"))
            .and_then(|v| v.as_f64())
            .unwrap_or(im.height() as f64 * 0.2);
        let att_x = pm
            .and_then(|m| m.pointer("/attach/0"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let att_y = pm
            .and_then(|m| m.pointer("/attach/1"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let tx = cx + (att_x * if flip_x { -1.0 } else { 1.0 }) * scale;
        let ty = cy + att_y * scale + breath_y;
        composite_rotated_part(
            canvas,
            im,
            (piv_x, piv_y),
            (tx, ty),
            ang,
            part_scale * extra_scale,
            flip_x,
        );
    };

    let back_arm = if flip_x { "arm_right" } else { "arm_left" };
    let front_arm = if flip_x { "arm_left" } else { "arm_right" };
    draw_part(canvas, back_arm, angles.arm_back, 1.0);
    draw_part(canvas, "leg_left", angles.leg_l, 1.0);
    draw_part(canvas, "leg_right", angles.leg_r, 1.0);
    draw_part(canvas, "torso", angles.torso, 1.0);
    draw_part(canvas, "head", angles.head, if chibi { 1.35 } else { 1.0 });

    if smear
        && matches!(action, "punch" | "smash" | "uppercut")
        && matches!(step_frame.rem_euclid(12), 3..=6)
    {
        let acc = parse_hex_rgb(
            hero.get("accent_color").and_then(|v| v.as_str()).unwrap_or("#fbbf24"),
            [251, 191, 36],
        );
        let sx = cx + facing * 36.0 * scale;
        let sy = cy - 32.0 * scale + breath_y;
        let poly = [
            (sx, sy - 18.0 * scale),
            (sx + facing * 105.0 * scale, sy - 26.0 * scale),
            (sx + facing * 105.0 * scale, sy + 22.0 * scale),
            (sx, sy + 18.0 * scale),
        ];
        fill_polygon_alpha(canvas, &poly, Rgba([acc[0], acc[1], acc[2], 175]));
    }

    draw_part(canvas, front_arm, angles.arm_front, 1.0);

    if viseme != "X" {
        let open = match viseme {
            "A" => 4.0,
            "B" => 7.0,
            "C" => 12.0,
            "D" => 16.0,
            "E" => 11.0,
            "F" => 8.0,
            _ => 6.0,
        };
        let mx = cx + facing * 5.0 * scale;
        let my = cy - (if chibi { 74.0 } else { 70.0 }) * scale + breath_y;
        fill_ellipse_alpha(
            canvas,
            mx,
            my,
            11.0 * scale,
            (open * 0.55 * scale).max(2.0),
            Rgba([20, 10, 14, 240]),
        );
    }

    true
}
