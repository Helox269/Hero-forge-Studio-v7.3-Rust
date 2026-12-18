//! High-Speed On-2s Native Rust 2D Comic Frame Renderer + In-RAM Pipe FFmpeg Chapter Exporter (v7.3).
//! Features: Explicit `-f mp4` muxer on `.mp4.tmp` atomic writes, 2-min PCM MKV chapter guardrail,
//! articulated PNG hero rigs (rig_runtime.rs), AI backdrop plates, 9:16 Viral Shorts, and single-shot previews.

use crate::hardware::{
    atomic_write_bytes, find_binary, get_hardware_report, hidden_command, ManagedSubprocess,
};
use crate::rig_runtime::{draw_rigged_hero_rgb, parse_hex_rgb};
use crate::voice_studio::{read_wav_mono, write_wav_pcm16, SAMPLE_RATE};
use image::imageops::FilterType;
use image::{ImageBuffer, ImageFormat, Rgb, RgbImage, RgbaImage};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

// ---------- ZERO-DEPENDENCY 5x7 COMIC BITMAP FONT ----------
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '?' => [0x0E, 0x11, 0x01, 0x06, 0x04, 0x00, 0x04],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x08],
        ':' => [0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x00],
        '-' | '—' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
        '#' => [0x0A, 0x1F, 0x0A, 0x0A, 0x1F, 0x0A, 0x00],
        '\'' => [0x04, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00],
        _ => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}

fn put_rgb(img: &mut RgbImage, x: i32, y: i32, col: [u8; 3]) {
    if x >= 0 && y >= 0 && x < img.width() as i32 && y < img.height() as i32 {
        img.put_pixel(x as u32, y as u32, Rgb(col));
    }
}

fn fill_rect(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, col: [u8; 3]) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let sx = x0.min(x1).max(0);
    let ex = x0.max(x1).min(w - 1);
    let sy = y0.min(y1).max(0);
    let ey = y0.max(y1).min(h - 1);
    let px = Rgb(col);
    for y in sy..=ey {
        for x in sx..=ex {
            img.put_pixel(x as u32, y as u32, px);
        }
    }
}

fn stroke_rect(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, col: [u8; 3], width: i32) {
    let t = width.max(1);
    fill_rect(img, x0, y0, x1, y0 + t - 1, col);
    fill_rect(img, x0, y1 - t + 1, x1, y1, col);
    fill_rect(img, x0, y0, x0 + t - 1, y1, col);
    fill_rect(img, x1 - t + 1, y0, x1, y1, col);
}

fn draw_line(img: &mut RgbImage, x0: f64, y0: f64, x1: f64, y1: f64, col: [u8; 3], thickness: i32) {
    let steps = ((x1 - x0).hypot(y1 - y0).ceil() as i32).max(1);
    let r = (thickness / 2).max(0);
    let r2 = r * r;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let cx = (x0 + (x1 - x0) * t).round() as i32;
        let cy = (y0 + (y1 - y0) * t).round() as i32;
        if r == 0 {
            put_rgb(img, cx, cy, col);
        } else {
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx * dx + dy * dy <= r2 {
                        put_rgb(img, cx + dx, cy + dy, col);
                    }
                }
            }
        }
    }
}

fn fill_ellipse(img: &mut RgbImage, cx: f64, cy: f64, rx: f64, ry: f64, col: [u8; 3]) {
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
                put_rgb(img, x, y, col);
            }
        }
    }
}

fn fill_polygon(img: &mut RgbImage, pts: &[(f64, f64)], col: [u8; 3], outline: Option<[u8; 3]>) {
    if pts.len() < 3 {
        return;
    }
    let min_y = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min).floor() as i32;
    let max_y = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max).ceil() as i32;
    let h = img.height() as i32;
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
            for x in (pair[0].floor() as i32)..=(pair[1].ceil() as i32) {
                put_rgb(img, x, y, col);
            }
        }
    }
    if let Some(oc) = outline {
        for i in 0..pts.len() {
            let p1 = pts[i];
            let p2 = pts[(i + 1) % pts.len()];
            draw_line(img, p1.0, p1.1, p2.0, p2.1, oc, 3);
        }
    }
}

fn draw_text(img: &mut RgbImage, x: i32, y: i32, text: &str, col: [u8; 3], scale: i32) {
    let s = scale.max(1);
    let mut cx = x;
    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    fill_rect(
                        img,
                        cx + rx * s,
                        y + ry as i32 * s,
                        cx + (rx + 1) * s - 1,
                        y + (ry as i32 + 1) * s - 1,
                        col,
                    );
                }
            }
        }
        cx += 6 * s;
        if cx >= img.width() as i32 - 8 {
            break;
        }
    }
}

fn viseme_at(shot: &Value, t_sec: f64) -> String {
    if let Some(arr) = shot.get("visemes").and_then(|v| v.as_array()) {
        for c in arr {
            let s = c.get("start").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let e = c.get("end").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if t_sec >= s && t_sec <= e {
                return c
                    .get("value")
                    .and_then(|v| v.as_str())
                    .unwrap_or("X")
                    .to_string();
            }
        }
    }
    "X".to_string()
}

fn draw_parallax_backdrop(
    img: &mut RgbImage,
    backdrop: &str,
    cam_x: f64,
    backdrop_path: &str,
    bd_cache: &mut HashMap<String, RgbImage>,
) {
    let w = img.width() as i32;
    let h = img.height() as i32;

    if backdrop == "notebook_paper" {
        fill_rect(img, 0, 0, w, h, [248, 244, 232]);
        for y in (40..h).step_by(36) {
            fill_rect(img, 0, y, w, y + 1, [185, 210, 238]);
        }
        let mx = (w as f64 * 0.11) as i32;
        fill_rect(img, mx, 0, mx + 2, h, [235, 110, 110]);
        return;
    }

    if !backdrop_path.is_empty() && Path::new(backdrop_path).is_file() {
        let key = format!("{}|{}x{}", backdrop_path, w, h);
        if !bd_cache.contains_key(&key) {
            if let Ok(loaded) = image::open(backdrop_path) {
                let rw = ((w as f64) * 1.12).round() as u32;
                let resized = loaded.resize_exact(rw, h as u32, FilterType::Triangle).to_rgb8();
                bd_cache.insert(key.clone(), resized);
            }
        }
        if let Some(plate) = bd_cache.get(&key) {
            let pan_max = plate.width().saturating_sub(w as u32).max(1);
            let ox = ((cam_x * 0.35).abs() as u32) % pan_max;
            for y in 0..h as u32 {
                for x in 0..w as u32 {
                    img.put_pixel(x, y, *plate.get_pixel(x + ox, y));
                }
            }
            return;
        }
    }

    let (sky_top, sky_bot, bldg_col, accent) = match backdrop {
        "storm_rooftop" => ([32, 10, 22], [76, 18, 36], [24, 14, 24], [244, 63, 94]),
        "neon_street" => ([14, 14, 34], [49, 16, 78], [20, 20, 34], [6, 182, 212]),
        "city_skyline" => ([10, 28, 56], [22, 68, 116], [15, 25, 45], [56, 189, 248]),
        "hq_lab" => ([14, 26, 36], [20, 56, 74], [16, 30, 42], [34, 211, 238]),
        "energy_core" => ([28, 12, 48], [88, 24, 110], [22, 12, 36], [250, 204, 21]),
        "dawn_skyline" => ([48, 22, 52], [190, 74, 48], [34, 20, 36], [251, 191, 36]),
        "dark_vault" => ([8, 8, 12], [24, 12, 20], [12, 10, 14], [220, 38, 38]),
        _ => ([12, 18, 42], [30, 41, 82], [18, 22, 38], [249, 115, 22]),
    };

    let bands = 8;
    for b in 0..bands {
        let f = b as f64 / (bands - 1) as f64;
        let col = [
            (sky_top[0] as f64 * (1.0 - f) + sky_bot[0] as f64 * f) as u8,
            (sky_top[1] as f64 * (1.0 - f) + sky_bot[1] as f64 * f) as u8,
            (sky_top[2] as f64 * (1.0 - f) + sky_bot[2] as f64 * f) as u8,
        ];
        fill_rect(img, 0, h * b / bands, w, h * (b + 1) / bands + 1, col);
    }

    let span = (w + 220) as f64;
    for i in 0..14 {
        let bx = ((((i as f64 * 170.0 - cam_x * 0.25) % span) + span) % span - 110.0) as i32;
        let bh = (h as f64 * (0.28 + ((i * 37) % 24) as f64 / 100.0)) as i32;
        let bw = 110 + (i % 3) * 28;
        fill_rect(img, bx, h - bh, bx + bw, h, bldg_col);
        stroke_rect(img, bx, h - bh, bx + bw, h, [8, 8, 12], 3);
        let mut wy = h - bh + 18;
        while wy < h - 80 {
            let mut wx = bx + 14;
            while wx < bx + bw - 18 {
                if (wx + wy + i) % 3 == 0 {
                    fill_rect(img, wx, wy, wx + 10, wy + 14, accent);
                }
                wx += 24;
            }
            wy += 28;
        }
    }

    let ground_y = (h as f64 * 0.80) as i32;
    fill_rect(img, 0, ground_y, w, h, [16, 18, 26]);
    fill_rect(img, 0, ground_y, w, ground_y + 3, accent);
}

#[allow(clippy::too_many_arguments)]
fn draw_procedural_comic_hero(
    img: &mut RgbImage,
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
) {
    let p_col = parse_hex_rgb(hero.get("primary_color").and_then(|v| v.as_str()).unwrap_or("#334155"), [51, 65, 85]);
    let s_col = parse_hex_rgb(hero.get("secondary_color").and_then(|v| v.as_str()).unwrap_or("#f97316"), [249, 115, 22]);
    let a_col = parse_hex_rgb(hero.get("accent_color").and_then(|v| v.as_str()).unwrap_or("#fbbf24"), [251, 191, 36]);
    let c_col = parse_hex_rgb(hero.get("cape_color").and_then(|v| v.as_str()).unwrap_or("#ea580c"), [234, 88, 12]);
    let ink = [10, 10, 14];

    let bob_y = (step_frame as f64 * 0.32).sin() * 4.0 * scale;
    let punch_ext = if matches!(action, "punch" | "smash" | "uppercut") {
        let phase = (step_frame.rem_euclid(12)) as f64 / 12.0;
        if phase < 0.25 {
            -18.0
        } else if phase < 0.65 {
            65.0
        } else {
            24.0
        }
    } else {
        0.0
    };
    if chibi {
        scale *= 0.92;
    }

    // Shadow
    fill_ellipse(img, cx, cy + 125.0 * scale, 84.0 * scale, 20.0 * scale, [8, 8, 14]);

    // Cape
    let cape_wave = (step_frame as f64 * 0.55).sin() * 26.0 * scale;
    let cape_pts = [
        (cx - facing * 24.0 * scale, cy - 40.0 * scale + bob_y),
        (cx - facing * 95.0 * scale - cape_wave * 0.5, cy + 18.0 * scale),
        (cx - facing * 120.0 * scale - cape_wave, cy + 102.0 * scale),
        (cx - facing * 35.0 * scale, cy + 84.0 * scale),
    ];
    fill_polygon(img, &cape_pts, c_col, Some(ink));

    // Legs
    for side in [-1.0f64, 1.0] {
        let lx0 = cx + side * 22.0 * scale;
        let ly0 = cy + 34.0 * scale + bob_y;
        let lx1 = cx + side * 38.0 * scale;
        let ly1 = cy + 122.0 * scale;
        draw_line(img, lx0, ly0, lx1, ly1, ink, (28.0 * scale) as i32);
        draw_line(img, lx0, ly0, lx1, ly1, p_col, (20.0 * scale) as i32);
        fill_ellipse(img, lx1 + 2.0 * scale, ly1, 20.0 * scale, 11.0 * scale, s_col);
    }

    // Torso
    let torso_pts = [
        (cx - 46.0 * scale, cy - 48.0 * scale + bob_y),
        (cx + 46.0 * scale, cy - 48.0 * scale + bob_y),
        (cx + 28.0 * scale, cy + 40.0 * scale + bob_y),
        (cx - 28.0 * scale, cy + 40.0 * scale + bob_y),
    ];
    fill_polygon(img, &torso_pts, p_col, Some(ink));

    // Chest emblem
    let emb = [
        (cx, cy - 26.0 * scale + bob_y),
        (cx + 16.0 * scale, cy - 6.0 * scale + bob_y),
        (cx, cy + 12.0 * scale + bob_y),
        (cx - 16.0 * scale, cy - 6.0 * scale + bob_y),
    ];
    fill_polygon(img, &emb, a_col, Some(ink));

    if damaged {
        draw_line(img, cx - 26.0 * scale, cy - 32.0 * scale, cx + 10.0 * scale, cy + 6.0 * scale, [15, 15, 18], 4);
        draw_line(img, cx - 20.0 * scale, cy - 28.0 * scale, cx + 16.0 * scale, cy - 4.0 * scale, [255, 190, 40], 2);
    }

    // Front Arm + Smear
    let sh_x = cx + facing * 42.0 * scale;
    let sh_y = cy - 36.0 * scale + bob_y;
    let hand_x = sh_x + facing * (38.0 + punch_ext) * scale;
    let hand_y = sh_y + (14.0 - if action == "uppercut" { 25.0 } else { 0.0 }) * scale;
    if smear && punch_ext > 40.0 {
        let smear_pts = [
            (sh_x, sh_y - 18.0 * scale),
            (hand_x + facing * 30.0 * scale, hand_y - 22.0 * scale),
            (hand_x + facing * 30.0 * scale, hand_y + 22.0 * scale),
            (sh_x, sh_y + 18.0 * scale),
        ];
        fill_polygon(img, &smear_pts, a_col, None);
    }
    draw_line(img, sh_x, sh_y, hand_x, hand_y, ink, (26.0 * scale) as i32);
    draw_line(img, sh_x, sh_y, hand_x, hand_y, s_col, (18.0 * scale) as i32);
    fill_ellipse(img, hand_x, hand_y, 16.0 * scale, 16.0 * scale, a_col);

    // Back Arm
    let bsh_x = cx - facing * 42.0 * scale;
    let bhand_x = bsh_x - facing * 22.0 * scale;
    let bhand_y = sh_y + 42.0 * scale;
    draw_line(img, bsh_x, sh_y, bhand_x, bhand_y, ink, (24.0 * scale) as i32);
    draw_line(img, bsh_x, sh_y, bhand_x, bhand_y, p_col, (16.0 * scale) as i32);

    // Head
    let head_r = if chibi { 46.0 } else { 34.0 } * scale;
    let hx = cx;
    let hy = cy - if chibi { 94.0 } else { 84.0 } * scale + bob_y;
    fill_ellipse(img, hx, hy, head_r + 3.0, head_r + 3.0, ink);
    fill_ellipse(img, hx, hy, head_r, head_r, s_col);

    // Eyes
    let blinking = (step_frame.rem_euclid(48)) < 2;
    let eye_y = hy - 6.0 * scale;
    for off in [-12.0f64, 12.0] {
        let ex = hx + (off + facing * 6.0) * scale;
        if blinking {
            draw_line(img, ex - 9.0 * scale, eye_y, ex + 9.0 * scale, eye_y, ink, 4);
        } else {
            let eye_pts = [
                (ex - 10.0 * scale, eye_y - 6.0 * scale),
                (ex + 10.0 * scale, eye_y - 2.0 * scale),
                (ex + 6.0 * scale, eye_y + 7.0 * scale),
                (ex - 8.0 * scale, eye_y + 5.0 * scale),
            ];
            fill_polygon(img, &eye_pts, [255, 255, 255], Some(ink));
        }
    }

    // Mouth (Rhubarb viseme)
    let open = match viseme {
        "X" => 2.0,
        "A" => 4.0,
        "B" => 7.0,
        "C" => 12.0,
        "D" => 16.0,
        "E" => 11.0,
        "F" => 8.0,
        _ => 6.0,
    };
    fill_ellipse(
        img,
        hx + facing * 4.0,
        hy + 14.0 * scale,
        12.0 * scale,
        (open * 0.65 * scale).max(2.0),
        [20, 10, 14],
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_hero_unified(
    img: &mut RgbImage,
    hero: &Value,
    cx: f64,
    cy: f64,
    scale: f64,
    facing: f64,
    step_frame: i32,
    action: &str,
    viseme: &str,
    damaged: bool,
    chibi: bool,
    smear: bool,
    part_cache: &mut HashMap<String, RgbaImage>,
) {
    if !draw_rigged_hero_rgb(
        img, hero, cx, cy, scale, facing, step_frame, action, viseme, damaged, chibi, smear, part_cache,
    ) {
        draw_procedural_comic_hero(
            img, hero, cx, cy, scale, facing, step_frame, action, viseme, damaged, chibi, smear,
        );
    }
}

pub fn render_comic_frame(
    xsheet: &Value,
    shot: &Value,
    local_frame: usize,
    width: u32,
    height: u32,
    bd_cache: &mut HashMap<String, RgbImage>,
    part_cache: &mut HashMap<String, RgbaImage>,
) -> RgbImage {
    let fps = xsheet.get("fps").and_then(|v| v.as_f64()).unwrap_or(24.0);
    let t_sec = local_frame as f64 / fps;
    let num_frames = shot.get("num_frames").and_then(|v| v.as_u64()).unwrap_or(24) as usize;
    let recipe = shot.get("recipe").unwrap_or(&Value::Null);
    let fx_list: Vec<&str> = recipe
        .get("fx")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
        .unwrap_or_default();

    let heroes_obj = xsheet.get("heroes").and_then(|v| v.as_object());
    let speaker_id = shot.get("speaker_id").and_then(|v| v.as_str()).unwrap_or("");
    let other_id = shot.get("other_hero_id").and_then(|v| v.as_str());
    let fallback_hero = json!({"hero_id": "hero", "name": "HERO", "alias": "HERO"});
    let speaker = heroes_obj
        .and_then(|m| m.get(speaker_id).or_else(|| m.values().next()))
        .unwrap_or(&fallback_hero);
    let other = other_id.and_then(|oid| heroes_obj.and_then(|m| m.get(oid)));

    let hit_stop = recipe.get("hit_stop").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let impact_frame = ((num_frames as f64) * 0.42) as usize;
    let in_impact_flash = fx_list.contains(&"impact_flash") && local_frame == impact_frame;
    let effective_frame =
        if hit_stop > 0 && local_frame >= impact_frame && local_frame < impact_frame + hit_stop {
            impact_frame
        } else {
            local_frame
        };
    let char_step = (effective_frame / 2) as i32;

    let mut img: RgbImage = ImageBuffer::from_pixel(width, height, Rgb([12, 16, 28]));
    let wf = width as f64;
    let hf = height as f64;

    if in_impact_flash {
        fill_rect(&mut img, 0, 0, width as i32, height as i32, [250, 250, 255]);
        for deg in (0..360).step_by(12) {
            let ang = (deg as f64).to_radians();
            draw_line(
                &mut img,
                wf * 0.5,
                hf * 0.5,
                wf * 0.5 + ang.cos() * wf,
                hf * 0.5 + ang.sin() * wf,
                [10, 10, 14],
                5,
            );
        }
        let callout = shot
            .get("callout_text")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("KRAK!");
        draw_text(
            &mut img,
            (wf * 0.30) as i32,
            (hf * 0.40) as i32,
            callout,
            [225, 29, 72],
            ((height / 72).max(4)) as i32,
        );
        return img;
    }

    let camera = recipe.get("camera").and_then(|v| v.as_str()).unwrap_or("");
    let shake_x = if camera.contains("shake") && (local_frame as i64 - impact_frame as i64).abs() < 8 {
        ((local_frame as f64 * 2.7).sin() * 14.0).round()
    } else {
        0.0
    };
    let cam_x = local_frame as f64 * 9.0 + shake_x;

    let backdrop = recipe.get("backdrop").and_then(|v| v.as_str()).unwrap_or("rooftop_night");
    let bd_path = shot.get("backdrop_path").and_then(|v| v.as_str()).unwrap_or("");
    draw_parallax_backdrop(&mut img, backdrop, cam_x, bd_path, bd_cache);

    if fx_list.contains(&"speed_lines") || fx_list.contains(&"red_speed_lines") {
        let col = if fx_list.contains(&"red_speed_lines") {
            [244, 63, 94]
        } else {
            [248, 250, 252]
        };
        let r0 = wf.min(hf) * 0.38;
        let r1 = wf.max(hf) * 0.85;
        for k in 0..24 {
            let ang = (((k * 15 + local_frame * 4) % 360) as f64).to_radians();
            draw_line(
                &mut img,
                wf * 0.5 + ang.cos() * r0,
                hf * 0.5 + ang.sin() * r0,
                wf * 0.5 + ang.cos() * r1,
                hf * 0.5 + ang.sin() * r1,
                col,
                3,
            );
        }
    }

    let vis = viseme_at(shot, t_sec);
    let is_chibi = recipe.get("chibi").and_then(|v| v.as_bool()).unwrap_or(false);
    let intro_card = recipe.get("intro_card").and_then(|v| v.as_bool()).unwrap_or(false);
    let smear = recipe.get("smear").and_then(|v| v.as_bool()).unwrap_or(false);
    let action = recipe.get("action").and_then(|v| v.as_str()).unwrap_or("talk");
    let damaged = shot.get("skin").and_then(|v| v.as_str()) == Some("battle_damaged");

    let base_scale = (hf / 720.0) * if width < height { 1.28 } else { 1.15 };
    let hero_y = hf * 0.62;

    let spk_hid = speaker.get("hero_id").and_then(|v| v.as_str()).unwrap_or("");
    let oth_hid = other.and_then(|o| o.get("hero_id")).and_then(|v| v.as_str()).unwrap_or("");

    let lead_x = if let Some(oth) = other {
        if oth_hid != spk_hid && !is_chibi {
            draw_hero_unified(
                &mut img,
                oth,
                wf * 0.72 + shake_x,
                hero_y,
                base_scale * 0.94,
                -1.0,
                char_step,
                "stance",
                "X",
                false,
                false,
                false,
                part_cache,
            );
            wf * 0.30 + shake_x
        } else {
            (if intro_card { wf * 0.36 } else { wf * 0.50 }) + shake_x
        }
    } else {
        (if intro_card { wf * 0.36 } else { wf * 0.50 }) + shake_x
    };

    draw_hero_unified(
        &mut img,
        speaker,
        lead_x,
        hero_y,
        base_scale,
        1.0,
        char_step,
        action,
        &vis,
        damaged,
        is_chibi,
        smear,
        part_cache,
    );

    if intro_card && local_frame >= 4 {
        let x0 = if width >= height { wf * 0.52 } else { wf * 0.08 };
        let y0 = hf * 0.14;
        let x1 = wf * 0.95;
        let y1 = hf * 0.36;
        let card_col = parse_hex_rgb(
            speaker.get("secondary_color").and_then(|v| v.as_str()).unwrap_or("#f97316"),
            [249, 115, 22],
        );
        fill_polygon(
            &mut img,
            &[(x0 + 18.0, y0), (x1, y0), (x1 - 18.0, y1), (x0, y1)],
            card_col,
            Some([10, 10, 14]),
        );
        let name = speaker.get("name").and_then(|v| v.as_str()).unwrap_or("HERO");
        let alias = speaker.get("alias").and_then(|v| v.as_str()).unwrap_or("HERO");
        let sc_t = ((height / 140).max(3)) as i32;
        let sc_s = ((height / 240).max(2)) as i32;
        draw_text(&mut img, (x0 + 28.0) as i32, (y0 + 18.0) as i32, name, [10, 10, 14], sc_t);
        draw_text(&mut img, (x0 + 28.0) as i32, (y0 + hf * 0.11) as i32, alias, [255, 255, 255], sc_s);
    }

    let callout = shot.get("callout_text").and_then(|v| v.as_str()).unwrap_or("");
    if !callout.is_empty() && !intro_card {
        let sc = ((height / 180).max(2)) as i32;
        let bx = (wf * 0.06) as i32;
        let by = (hf * 0.08) as i32;
        let bw = ((callout.len() as i32) * 6 * sc + 32).min((wf * 0.55) as i32);
        let bh = 7 * sc + 24;
        fill_rect(&mut img, bx, by, bx + bw, by + bh, [250, 204, 21]);
        stroke_rect(&mut img, bx, by, bx + bw, by + bh, [10, 10, 14], 4);
        draw_text(&mut img, bx + 16, by + 12, callout, [10, 10, 14], sc);
    }

    let dlg = shot.get("dialogue").and_then(|v| v.as_str()).unwrap_or("");
    if !dlg.is_empty() {
        let bar_y0 = (hf * 0.85) as i32;
        let bar_y1 = (hf * 0.96) as i32;
        let bar_x0 = (wf * 0.05) as i32;
        let bar_x1 = (wf * 0.95) as i32;
        let acc = parse_hex_rgb(
            speaker.get("accent_color").and_then(|v| v.as_str()).unwrap_or("#fbbf24"),
            [251, 191, 36],
        );
        fill_rect(&mut img, bar_x0, bar_y0, bar_x1, bar_y1, [10, 12, 20]);
        stroke_rect(&mut img, bar_x0, bar_y0, bar_x1, bar_y1, acc, 3);
        let name = speaker.get("name").and_then(|v| v.as_str()).unwrap_or("HERO");
        let mut caption = format!("{}: {}", name.to_uppercase(), dlg);
        if caption.chars().count() > 74 {
            let truncated: String = caption.chars().take(71).collect();
            caption = format!("{}...", truncated);
        }
        let sc = ((height / 320).max(2)) as i32;
        draw_text(&mut img, bar_x0 + 18, bar_y0 + (hf * 0.035) as i32, &caption, [248, 250, 252], sc);
    }

    img
}

pub fn write_srt_subtitles(xsheet: &Value, out_srt: &Path) -> Result<PathBuf, String> {
    let fmt = |sec: f64| -> String {
        let total_ms = (sec * 1000.0).round() as u64;
        let ms = total_ms % 1000;
        let total_s = total_ms / 1000;
        let s = total_s % 60;
        let m = (total_s / 60) % 60;
        let h = total_s / 3600;
        format!("{:02}:{:02}:{:02},{:03}", h, m, s, ms)
    };

    let fps = xsheet.get("fps").and_then(|v| v.as_f64()).unwrap_or(24.0);
    let heroes = xsheet.get("heroes");
    let shots = xsheet
        .get("shots")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut lines = Vec::new();
    for (idx, sh) in shots.iter().enumerate() {
        let t0 = sh.get("start_frame").and_then(|v| v.as_f64()).unwrap_or(0.0) / fps;
        let t1 = sh.get("end_frame").and_then(|v| v.as_f64()).unwrap_or(24.0) / fps;
        let spk_id = sh.get("speaker_id").and_then(|v| v.as_str()).unwrap_or("");
        let spk_name = heroes
            .and_then(|h| h.get(spk_id))
            .and_then(|h| h.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("HERO");
        let dlg = sh.get("dialogue").and_then(|v| v.as_str()).unwrap_or("");
        lines.push(format!("{}\n{} --> {}\n{}: {}\n", idx + 1, fmt(t0), fmt(t1), spk_name, dlg));
    }

    atomic_write_bytes(out_srt, lines.join("\n").as_bytes()).map_err(|e| e.to_string())?;
    Ok(out_srt.to_path_buf())
}

pub fn generate_youtube_thumbnail(xsheet: &Value, out_png: &Path) -> Result<PathBuf, String> {
    let shots = xsheet
        .get("shots")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "No shots for thumbnail".to_string())?;
    if shots.is_empty() {
        return Err("Empty shots".to_string());
    }
    let hero_shot = &shots[1.min(shots.len() - 1)];
    let mut bd_cache = HashMap::new();
    let mut part_cache = HashMap::new();
    let mut thumb = render_comic_frame(xsheet, hero_shot, 8, 1280, 720, &mut bd_cache, &mut part_cache);

    fill_rect(&mut thumb, 40, 28, 1240, 148, [225, 29, 72]);
    stroke_rect(&mut thumb, 40, 28, 1240, 148, [10, 10, 14], 6);
    let title: String = xsheet
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("HEROFORGE UNIVERSE")
        .chars()
        .take(30)
        .collect();
    draw_text(&mut thumb, 70, 62, &title, [255, 255, 255], 6);

    let tmp = PathBuf::from(format!("{}.tmp", out_png.display()));
    thumb
        .save_with_format(&tmp, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    if out_png.exists() {
        let _ = fs::remove_file(out_png);
    }
    fs::rename(&tmp, out_png).map_err(|e| e.to_string())?;
    Ok(out_png.to_path_buf())
}

fn mix_master_audio(xsheet: &Value, shot_slice: &[Value], out_wav: &Path) -> Result<PathBuf, String> {
    let fps = xsheet.get("fps").and_then(|v| v.as_f64()).unwrap_or(24.0);
    let total_frames: u64 = shot_slice
        .iter()
        .map(|s| s.get("num_frames").and_then(|v| v.as_u64()).unwrap_or(24))
        .sum();
    let total_samples = (((total_frames as f64 / fps) * SAMPLE_RATE as f64) as usize).max(SAMPLE_RATE as usize);
    let sr_f = SAMPLE_RATE as f64;

    let mut mix: Vec<f32> = (0..total_samples)
        .map(|i| {
            let t = i as f64 / sr_f;
            (0.08 * (2.0 * PI * 65.0 * t).sin() * (0.5 + 0.5 * (2.0 * PI * 2.0 * t).sin())) as f32
        })
        .collect();

    let mut cursor = 0usize;
    for sh in shot_slice {
        let nf = sh.get("num_frames").and_then(|v| v.as_u64()).unwrap_or(24);
        let dur_samples = ((nf as f64 / fps) * sr_f) as usize;
        if let Some(ap) = sh.get("audio_path").and_then(|v| v.as_str()) {
            if let Ok((mut arr, sr)) = read_wav_mono(Path::new(ap)) {
                if sr != SAMPLE_RATE && arr.len() > 1 {
                    let new_len = ((arr.len() as f64) * SAMPLE_RATE as f64 / sr as f64) as usize;
                    let mut resampled = Vec::with_capacity(new_len);
                    for j in 0..new_len {
                        let pos = (j as f64) * (arr.len() - 1) as f64 / new_len.max(1) as f64;
                        let idx = pos as usize;
                        let frac = (pos - idx as f64) as f32;
                        let a = arr[idx];
                        let b = arr[(idx + 1).min(arr.len() - 1)];
                        resampled.push(a + (b - a) * frac);
                    }
                    arr = resampled;
                }
                let n_copy = arr.len().min(total_samples.saturating_sub(cursor));
                for i in 0..n_copy {
                    mix[cursor + i] = mix[cursor + i] * 0.25 + arr[i] * 0.92;
                }
            }
        }

        if sh.pointer("/recipe/hit_stop").and_then(|v| v.as_i64()).unwrap_or(0) > 0 {
            let imp_s = cursor + ((dur_samples as f64) * 0.42) as usize;
            let sfx_len = ((SAMPLE_RATE as f64 * 0.22) as usize).min(total_samples.saturating_sub(imp_s));
            for i in 0..sfx_len {
                let st = i as f64 / sr_f;
                let boom = (2.0 * PI * (140.0 * (-9.0 * st).exp()) * st).sin() * (-10.0 * st).exp() * 0.55;
                mix[imp_s + i] += boom as f32;
            }
        }
        cursor += dur_samples;
    }

    for s in &mut mix {
        *s = if s.is_finite() { s.clamp(-0.98, 0.98) } else { 0.0 };
    }
    write_wav_pcm16(out_wav, &mix, SAMPLE_RATE)
}

#[allow(clippy::too_many_arguments)]
fn pipe_chapter_mkv(
    ffmpeg: &Path,
    xsheet: &Value,
    shot_slice: &[Value],
    audio_wav: &Path,
    out_mkv: &Path,
    width: u32,
    height: u32,
    threads: usize,
) -> Result<PathBuf, String> {
    let fps = xsheet.get("fps").and_then(|v| v.as_u64()).unwrap_or(24);
    let args = vec![
        "-y".to_string(),
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-f".to_string(),
        "rawvideo".to_string(),
        "-vcodec".to_string(),
        "rawvideo".to_string(),
        "-pix_fmt".to_string(),
        "rgb24".to_string(),
        "-s".to_string(),
        format!("{}x{}", width, height),
        "-r".to_string(),
        fps.to_string(),
        "-i".to_string(),
        "pipe:0".to_string(),
        "-i".to_string(),
        audio_wav.to_string_lossy().to_string(),
        "-c:v".to_string(),
        "libx264".to_string(),
        "-preset".to_string(),
        "ultrafast".to_string(),
        "-crf".to_string(),
        "16".to_string(),
        "-threads".to_string(),
        threads.to_string(),
        "-c:a".to_string(),
        "pcm_s16le".to_string(),
        "-ar".to_string(),
        SAMPLE_RATE.to_string(),
        "-af".to_string(),
        "apad".to_string(),
        "-shortest".to_string(),
        "-avoid_negative_ts".to_string(),
        "make_zero".to_string(),
        "-f".to_string(),
        "matroska".to_string(),
        out_mkv.to_string_lossy().to_string(),
    ];

    let mut mp = ManagedSubprocess::spawn(ffmpeg, &args, None, true, true)
        .map_err(|e| format!("Failed to launch FFmpeg: {}", e))?;
    let mut bd_cache = HashMap::new();
    let mut part_cache = HashMap::new();

    // Drain stderr concurrently on a background thread so Windows 4KB pipe buffers never deadlock
    let stderr_handle = mp
        .child
        .as_mut()
        .and_then(|c| c.stderr.take())
        .map(|mut err_pipe| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = err_pipe.read_to_end(&mut buf);
                buf
            })
        });

    let write_res: Result<(), String> = (|| {
        let child = mp.child.as_mut().ok_or("Missing FFmpeg child")?;
        let mut stdin = child.stdin.take().ok_or("Missing FFmpeg stdin")?;
        let mut last_key: Option<(u64, usize, usize)> = None;
        let mut last_bytes: Vec<u8> = Vec::new();

        for sh in shot_slice {
            let sidx = sh.get("shot_index").and_then(|v| v.as_u64()).unwrap_or(0);
            let nf = sh.get("num_frames").and_then(|v| v.as_u64()).unwrap_or(24) as usize;
            let has_hit = sh.pointer("/recipe/hit_stop").and_then(|v| v.as_i64()).unwrap_or(0) > 0;
            for lf in 0..nf {
                let step_key = (sidx, lf / 2, if has_hit { lf } else { lf / 2 });
                if last_key == Some(step_key) && !last_bytes.is_empty() {
                    stdin.write_all(&last_bytes).map_err(|e| e.to_string())?;
                } else {
                    let frame = render_comic_frame(
                        xsheet,
                        sh,
                        lf,
                        width,
                        height,
                        &mut bd_cache,
                        &mut part_cache,
                    );
                    last_bytes = frame.into_raw();
                    last_key = Some(step_key);
                    stdin.write_all(&last_bytes).map_err(|e| e.to_string())?;
                }
            }
        }
        let _ = stdin.flush();
        Ok(())
    })();

    let mut child = mp.child.take().ok_or("Missing FFmpeg child")?;
    let status = child.wait().map_err(|e| e.to_string())?;
    let stderr_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if let Err(e) = write_res {
        return Err(format!(
            "FFmpeg pipe write failed ({}): {}",
            e,
            String::from_utf8_lossy(&stderr_bytes)
        ));
    }
    if !status.success() {
        return Err(format!(
            "FFmpeg chapter render failed: {}",
            String::from_utf8_lossy(&stderr_bytes)
        ));
    }
    Ok(out_mkv.to_path_buf())
}

/// Build final MP4 FFmpeg command with explicit `-f mp4` muxer so `.mp4.tmp` atomic writes never fail.
pub fn build_final_mp4_encode_args(
    concat_list: &Path,
    tmp_mp4: &Path,
    fps: u64,
    threads: usize,
    use_amf: bool,
) -> Vec<String> {
    let mut args = vec![
        "-y".to_string(),
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-f".to_string(),
        "concat".to_string(),
        "-safe".to_string(),
        "0".to_string(),
        "-i".to_string(),
        concat_list.to_string_lossy().to_string(),
    ];
    if use_amf {
        args.extend([
            "-c:v".to_string(),
            "h264_amf".to_string(),
            "-quality".to_string(),
            "speed".to_string(),
        ]);
    } else {
        args.extend([
            "-c:v".to_string(),
            "libx264".to_string(),
            "-tune".to_string(),
            "animation".to_string(),
            "-preset".to_string(),
            "fast".to_string(),
            "-crf".to_string(),
            "19".to_string(),
            "-threads".to_string(),
            threads.to_string(),
        ]);
    }
    args.extend([
        "-pix_fmt".to_string(),
        "yuv420p".to_string(),
        "-r".to_string(),
        fps.to_string(),
        "-video_track_timescale".to_string(),
        "24000".to_string(),
        "-c:a".to_string(),
        "aac".to_string(),
        "-b:a".to_string(),
        "192k".to_string(),
        "-ar".to_string(),
        SAMPLE_RATE.to_string(),
        "-af".to_string(),
        "loudnorm=I=-14:TP=-1.5:LRA=11".to_string(),
        "-movflags".to_string(),
        "+faststart".to_string(),
        "-f".to_string(),
        "mp4".to_string(),
        tmp_mp4.to_string_lossy().to_string(),
    ]);
    args
}

pub fn render_single_shot_preview(xsheet: &Value, shot_index: usize, project_dir: &Path) -> String {
    let Some(ffmpeg) = find_binary("ffmpeg") else {
        return String::new();
    };
    let Some(shot) = xsheet.pointer(&format!("/shots/{}", shot_index)).cloned() else {
        return String::new();
    };
    let hw = get_hardware_report();
    let previews_dir = project_dir.join("previews");
    let _ = fs::create_dir_all(&previews_dir);
    let pwav = previews_dir.join(format!("_shot_{:04}.wav", shot_index));
    let pmkv = previews_dir.join(format!("_shot_{:04}.mkv", shot_index));
    let pmp4 = previews_dir.join(format!("shot_{:04}_preview.mp4", shot_index));
    let tmp_mp4 = previews_dir.join(format!("shot_{:04}_preview.mp4.tmp", shot_index));

    if mix_master_audio(xsheet, &[shot.clone()], &pwav).is_err() {
        return String::new();
    }
    if pipe_chapter_mkv(&ffmpeg, xsheet, &[shot], &pwav, &pmkv, 854, 480, hw.recommended_threads).is_err() {
        let _ = fs::remove_file(&pwav);
        return String::new();
    }

    let res = hidden_command(&ffmpeg)
        .args([
            "-y", "-hide_banner", "-loglevel", "error",
            "-i", &pmkv.to_string_lossy(),
            "-c:v", "libx264", "-tune", "animation", "-preset", "veryfast", "-crf", "21",
            "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "128k",
            "-movflags", "+faststart", "-f", "mp4",
            &tmp_mp4.to_string_lossy(),
        ])
        .output();

    let _ = fs::remove_file(&pwav);
    let _ = fs::remove_file(&pmkv);
    if let Ok(out) = res {
        if out.status.success() && tmp_mp4.is_file() {
            if pmp4.exists() {
                let _ = fs::remove_file(&pmp4);
            }
            if fs::rename(&tmp_mp4, &pmp4).is_ok() {
                return pmp4.to_string_lossy().to_string();
            }
        }
    }
    let _ = fs::remove_file(&tmp_mp4);
    String::new()
}

pub fn export_full_movie_package<F>(
    xsheet: &Value,
    project_dir: &Path,
    aspect_ratio: &str,
    render_mode: &str,
    generate_shorts: bool,
    mut progress_cb: F,
) -> Result<Value, String>
where
    F: FnMut(String, i64),
{
    let srt_path = write_srt_subtitles(xsheet, &project_dir.join("movie.srt"))?;
    let thumb_path = generate_youtube_thumbnail(xsheet, &project_dir.join("thumbnail_1280x720.png"))?;

    let Some(ffmpeg) = find_binary("ffmpeg") else {
        return Ok(json!({
            "mp4_path": "",
            "srt_path": srt_path.to_string_lossy(),
            "thumbnail_path": thumb_path.to_string_lossy(),
            "shorts": [],
            "note": "FFmpeg not installed in ./engines/ yet. Live Stage Preview, SRT, and Thumbnail are ready."
        }));
    };

    let hw = get_hardware_report();
    let (width, height) = if aspect_ratio == "9:16" {
        (1080u32, 1920u32)
    } else if render_mode == "cinema" {
        (1920u32, 1080u32)
    } else {
        (1280u32, 720u32)
    };

    let shots = xsheet
        .get("shots")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    // Memory-safe ~2-minute chapters (2880 frames each)
    let mut chapters: Vec<Vec<Value>> = Vec::new();
    let mut cur: Vec<Value> = Vec::new();
    let mut cur_frames = 0u64;
    for sh in &shots {
        cur.push(sh.clone());
        cur_frames += sh.get("num_frames").and_then(|v| v.as_u64()).unwrap_or(24);
        if cur_frames >= 2880 {
            chapters.push(std::mem::take(&mut cur));
            cur_frames = 0;
        }
    }
    if !cur.is_empty() {
        chapters.push(cur);
    }

    let mut mkv_files = Vec::new();
    let mut temp_wavs = Vec::new();
    let total_ch = chapters.len().max(1);
    for (idx, ch_shots) in chapters.iter().enumerate() {
        progress_cb(
            format!("Rendering chapter {}/{} (Native Rust in-RAM pipe)...", idx + 1, total_ch),
            55 + ((idx * 28) / total_ch) as i64,
        );
        let ch_wav = project_dir.join(format!("_chap_{:03}.wav", idx));
        let ch_mkv = project_dir.join(format!("_chap_{:03}.mkv", idx));
        mix_master_audio(xsheet, ch_shots, &ch_wav)?;
        pipe_chapter_mkv(&ffmpeg, xsheet, ch_shots, &ch_wav, &ch_mkv, width, height, hw.recommended_threads)?;
        mkv_files.push(ch_mkv);
        temp_wavs.push(ch_wav);
    }

    progress_cb("Encoding final master MP4 (-14 LUFS audio)...".to_string(), 85);
    let concat_list = project_dir.join("_chapters.txt");
    let concat_body = mkv_files
        .iter()
        .filter_map(|p| p.file_name().and_then(|n| n.to_str()))
        .map(|n| format!("file '{}'", n))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&concat_list, concat_body).map_err(|e| e.to_string())?;

    let final_mp4 = project_dir.join("movie_final.mp4");
    let tmp_mp4 = project_dir.join("movie_final.mp4.tmp");
    let fps = xsheet.get("fps").and_then(|v| v.as_u64()).unwrap_or(24);

    // Resolve ffmpeg to an absolute path before changing current_dir to project_dir,
    // and pass local filenames so paths are never doubled (projects/id/projects/id/...).
    let ffmpeg_abs = fs::canonicalize(&ffmpeg).unwrap_or_else(|_| ffmpeg.clone());
    let rel_concat = Path::new("_chapters.txt");
    let rel_tmp_mp4 = Path::new("movie_final.mp4.tmp");

    let use_amf = render_mode == "turbo" && hw.has_vega_amf;
    let args = build_final_mp4_encode_args(rel_concat, rel_tmp_mp4, fps, hw.recommended_threads, use_amf);
    let mut out = hidden_command(&ffmpeg_abs)
        .args(&args)
        .current_dir(project_dir)
        .output()
        .map_err(|e| e.to_string())?;

    if !out.status.success() && use_amf {
        let fallback_args =
            build_final_mp4_encode_args(rel_concat, rel_tmp_mp4, fps, hw.recommended_threads, false);
        out = hidden_command(&ffmpeg_abs)
            .args(&fallback_args)
            .current_dir(project_dir)
            .output()
            .map_err(|e| e.to_string())?;
    }
    if !out.status.success() {
        return Err(format!(
            "Final MP4 encode failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    if final_mp4.exists() {
        let _ = fs::remove_file(&final_mp4);
    }
    fs::rename(&tmp_mp4, &final_mp4).map_err(|e| e.to_string())?;

    for f in mkv_files.iter().chain(temp_wavs.iter()) {
        let _ = fs::remove_file(f);
    }
    let _ = fs::remove_file(&concat_list);

    let mut shorts_out: Vec<String> = Vec::new();
    if generate_shorts && aspect_ratio == "16:9" && !shots.is_empty() {
        progress_cb("Extracting native 9:16 Viral Shorts...".to_string(), 93);
        let mut ranked = shots.clone();
        ranked.sort_by(|a, b| {
            let ea = a.pointer("/recipe/energy").and_then(|v| v.as_f64()).unwrap_or(0.5);
            let eb = b.pointer("/recipe/energy").and_then(|v| v.as_f64()).unwrap_or(0.5);
            eb.partial_cmp(&ea).unwrap_or(std::cmp::Ordering::Equal)
        });
        for (si, peak) in ranked.iter().take(2).enumerate() {
            let s_idx = peak.get("shot_index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let end_idx = (s_idx + 2).min(shots.len());
            let clip_shots = &shots[s_idx..end_idx];
            let swav = project_dir.join(format!("_short_{}.wav", si));
            let smkv = project_dir.join(format!("_short_{}.mkv", si));
            let smp4 = project_dir.join(format!("short_{}_9x16.mp4", si + 1));
            let stmp = project_dir.join(format!("short_{}_9x16.mp4.tmp", si + 1));

            if mix_master_audio(xsheet, clip_shots, &swav).is_ok()
                && pipe_chapter_mkv(&ffmpeg, xsheet, clip_shots, &swav, &smkv, 540, 960, hw.recommended_threads).is_ok()
            {
                let sres = hidden_command(&ffmpeg)
                    .args([
                        "-y", "-hide_banner", "-loglevel", "error",
                        "-i", &smkv.to_string_lossy(),
                        "-c:v", "libx264", "-tune", "animation", "-preset", "veryfast", "-crf", "20",
                        "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "160k",
                        "-movflags", "+faststart", "-f", "mp4",
                        &stmp.to_string_lossy(),
                    ])
                    .output();
                if let Ok(so) = sres {
                    if so.status.success() && stmp.is_file() {
                        if smp4.exists() {
                            let _ = fs::remove_file(&smp4);
                        }
                        if fs::rename(&stmp, &smp4).is_ok() {
                            shorts_out.push(smp4.to_string_lossy().to_string());
                        }
                    }
                }
            }
            let _ = fs::remove_file(&swav);
            let _ = fs::remove_file(&smkv);
            let _ = fs::remove_file(&stmp);
        }
    }

    progress_cb("Movie export complete!".to_string(), 100);
    Ok(json!({
        "mp4_path": final_mp4.to_string_lossy(),
        "srt_path": srt_path.to_string_lossy(),
        "thumbnail_path": thumb_path.to_string_lossy(),
        "shorts": shorts_out,
    }))
}
