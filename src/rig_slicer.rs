//! Lightweight Native Rust CPU Auto-Rigger (Zero PyTorch):
//! A-Pose Slicer + 12px Joint-Cap Bleed + 2px Comic Ink Outline + Pivot Metadata + battle_damaged Skin (v7.3).

use crate::hardware::atomic_write_json;
use image::imageops::FilterType;
use image::{ImageBuffer, ImageFormat, Rgba, RgbaImage};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// Reject corrupted, blank black/white, or flat-NaN diffusion outputs before using them.
pub fn validate_generated_png(path: &Path, min_bytes: u64, min_std: f64) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|_| "File missing".to_string())?;
    if !meta.is_file() {
        return Err("Not a file".to_string());
    }
    if meta.len() < min_bytes {
        return Err(format!("File too small ({} bytes)", meta.len()));
    }
    let file_bytes = fs::read(path).map_err(|e| format!("Failed to read image: {}", e))?;
    let img = image::load_from_memory(&file_bytes)
        .map_err(|e| format!("Corrupt image: {}", e))?
        .to_rgb8();
    let raw = img.as_raw();
    if raw.is_empty() {
        return Err("Empty image".to_string());
    }
    let n = raw.len() as f64;
    let sum: f64 = raw.iter().map(|&b| b as f64).sum();
    let mean = sum / n;
    let var: f64 = raw
        .iter()
        .map(|&b| {
            let d = b as f64 - mean;
            d * d
        })
        .sum::<f64>()
        / n;
    let std = var.sqrt();
    if std < min_std {
        return Err(format!("Blank or flat image (std={:.2})", std));
    }
    Ok(())
}

fn median_f32(vals: &mut [f32]) -> f32 {
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = vals.len() / 2;
    if vals.len() % 2 == 0 {
        (vals[mid - 1] + vals[mid]) * 0.5
    } else {
        vals[mid]
    }
}

/// Fast edge-seeded chroma/solid background cutout for A-pose hero illustrations.
fn remove_flat_background(img: &RgbaImage, tolerance: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let corners = [
        img.get_pixel(0, 0),
        img.get_pixel(w.saturating_sub(1), 0),
        img.get_pixel(0, h.saturating_sub(1)),
        img.get_pixel(w.saturating_sub(1), h.saturating_sub(1)),
    ];
    // If the uploaded PNG already has transparent corners, keep alpha intact (don't erase black ink!)
    let mut alphas = [corners[0][3] as f32, corners[1][3] as f32, corners[2][3] as f32, corners[3][3] as f32];
    if median_f32(&mut alphas) < 128.0 {
        return img.clone();
    }
    let mut rs = [corners[0][0] as f32, corners[1][0] as f32, corners[2][0] as f32, corners[3][0] as f32];
    let mut gs = [corners[0][1] as f32, corners[1][1] as f32, corners[2][1] as f32, corners[3][1] as f32];
    let mut bs = [corners[0][2] as f32, corners[1][2] as f32, corners[2][2] as f32, corners[3][2] as f32];
    let bg = [median_f32(&mut rs), median_f32(&mut gs), median_f32(&mut bs)];

    let mut out = img.clone();
    let tol_sq = tolerance * tolerance;
    for p in out.pixels_mut() {
        let dr = p[0] as f32 - bg[0];
        let dg = p[1] as f32 - bg[1];
        let db = p[2] as f32 - bg[2];
        if dr * dr + dg * dg + db * db < tol_sq {
            p[3] = 0;
        }
    }
    out
}

fn alpha_over(dst: Rgba<u8>, src: Rgba<u8>) -> Rgba<u8> {
    let sa = src[3] as f32 / 255.0;
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-5 {
        return Rgba([0, 0, 0, 0]);
    }
    let blend = |sc: u8, dc: u8| -> u8 {
        (((sc as f32 * sa) + (dc as f32 * da * (1.0 - sa))) / out_a)
            .clamp(0.0, 255.0) as u8
    };
    Rgba([
        blend(src[0], dst[0]),
        blend(src[1], dst[1]),
        blend(src[2], dst[2]),
        (out_a * 255.0).clamp(0.0, 255.0) as u8,
    ])
}

/// Add 12px circular joint-cap bleed (prevents torn shoulders) + crisp 2px black comic ink outline.
fn add_joint_cap_and_ink(part: &RgbaImage, joint_xy: (i32, i32), bleed_px: i32) -> RgbaImage {
    let (w, h) = part.dimensions();
    let mut rs = Vec::new();
    let mut gs = Vec::new();
    let mut bs = Vec::new();
    for p in part.pixels() {
        if p[3] > 40 {
            rs.push(p[0] as f32);
            gs.push(p[1] as f32);
            bs.push(p[2] as f32);
        }
    }

    let mut base = part.clone();
    if !rs.is_empty() {
        let sr = median_f32(&mut rs) as u8;
        let sg = median_f32(&mut gs) as u8;
        let sb = median_f32(&mut bs) as u8;
        let cap_col = Rgba([sr, sg, sb, 255]);
        let r2 = bleed_px * bleed_px;
        let (jx, jy) = joint_xy;
        for y in (jy - bleed_px).max(0)..=(jy + bleed_px).min(h as i32 - 1) {
            for x in (jx - bleed_px).max(0)..=(jx + bleed_px).min(w as i32 - 1) {
                let dx = x - jx;
                let dy = y - jy;
                if dx * dx + dy * dy <= r2 {
                    let fg = *part.get_pixel(x as u32, y as u32);
                    base.put_pixel(x as u32, y as u32, alpha_over(cap_col, fg));
                }
            }
        }
    }

    // 5x5 max-filter dilation of alpha for 2px black comic outline
    let mut outlined = ImageBuffer::from_pixel(w, h, Rgba([0u8, 0, 0, 0]));
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let mut max_a = 0u8;
            for ky in -2..=2 {
                let yy = (y + ky).clamp(0, h as i32 - 1) as u32;
                for kx in -2..=2 {
                    let xx = (x + kx).clamp(0, w as i32 - 1) as u32;
                    let a = base.get_pixel(xx, yy)[3];
                    if a > max_a {
                        max_a = a;
                    }
                }
            }
            let bg_ink = Rgba([10, 10, 14, max_a]);
            let fg = *base.get_pixel(x as u32, y as u32);
            outlined.put_pixel(x as u32, y as u32, alpha_over(bg_ink, fg));
        }
    }
    outlined
}

fn draw_thick_line_rgba(img: &mut RgbaImage, x0: f32, y0: f32, x1: f32, y1: f32, col: Rgba<u8>, radius: i32) {
    let (w, h) = img.dimensions();
    let steps = ((x1 - x0).hypot(y1 - y0).ceil() as i32).max(1);
    let r2 = radius * radius;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let cx = (x0 + (x1 - x0) * t).round() as i32;
        let cy = (y0 + (y1 - y0) * t).round() as i32;
        for dy in -radius..=radius {
            let yy = cy + dy;
            if yy < 0 || yy >= h as i32 {
                continue;
            }
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= r2 {
                    let xx = cx + dx;
                    if xx >= 0 && xx < w as i32 {
                        let dst = *img.get_pixel(xx as u32, yy as u32);
                        img.put_pixel(xx as u32, yy as u32, alpha_over(dst, col));
                    }
                }
            }
        }
    }
}

/// Slice an A-pose superhero illustration into layered Master Rig parts (head, torso, arms, legs)
/// with 12px joint-cap bleed, 2px black comic ink outlines, pivot metadata, and battle_damaged skin.
pub fn auto_rig_apose_image(image_path: &Path, output_dir: &Path, hero_id: &str) -> Result<Value, String> {
    fs::create_dir_all(output_dir).map_err(|e| e.to_string())?;
    // Decode by magic bytes so JPEG/WebP uploads saved as apose_source.png decode cleanly
    let raw_bytes = fs::read(image_path).map_err(|e| format!("Failed to read image: {}", e))?;
    let raw = image::load_from_memory(&raw_bytes)
        .map_err(|e| format!("Failed to decode image: {}", e))?;
    let resized = raw.resize_exact(512, 768, FilterType::Lanczos3).to_rgba8();
    let cutout = remove_flat_background(&resized, 34.0);

    let (w, h) = (512.0f32, 768.0f32);
    // (part_name, (x0, y0, x1, y1), pivot_xy, attach_offset)
    let regions: [(&str, (u32, u32, u32, u32), (i32, i32), (f64, f64)); 6] = [
        ("head", ((w * 0.30) as u32, (h * 0.02) as u32, (w * 0.70) as u32, (h * 0.24) as u32), ((w * 0.20) as i32, (h * 0.20) as i32), (0.0, -56.0)),
        ("torso", ((w * 0.28) as u32, (h * 0.20) as u32, (w * 0.72) as u32, (h * 0.56) as u32), ((w * 0.22) as i32, (h * 0.18) as i32), (0.0, 0.0)),
        ("arm_left", ((w * 0.04) as u32, (h * 0.20) as u32, (w * 0.33) as u32, (h * 0.58) as u32), ((w * 0.24) as i32, (h * 0.06) as i32), (-38.0, -40.0)),
        ("arm_right", ((w * 0.67) as u32, (h * 0.20) as u32, (w * 0.96) as u32, (h * 0.58) as u32), ((w * 0.05) as i32, (h * 0.06) as i32), (38.0, -40.0)),
        ("leg_left", ((w * 0.22) as u32, (h * 0.52) as u32, (w * 0.50) as u32, (h * 0.98) as u32), ((w * 0.16) as i32, (h * 0.05) as i32), (-20.0, 38.0)),
        ("leg_right", ((w * 0.50) as u32, (h * 0.52) as u32, (w * 0.78) as u32, (h * 0.98) as u32), ((w * 0.12) as i32, (h * 0.05) as i32), (20.0, 38.0)),
    ];

    let mut parts_normal = serde_json::Map::new();
    let mut parts_damaged = serde_json::Map::new();
    let mut urls_normal = serde_json::Map::new();
    let mut urls_damaged = serde_json::Map::new();
    let mut part_meta = serde_json::Map::new();

    for (part_name, (x0, y0, x1, y1), joint_xy, attach_offset) in regions {
        let cw = x1.saturating_sub(x0).max(1);
        let ch = y1.saturating_sub(y0).max(1);
        let cropped = image::imageops::crop_imm(&cutout, x0, y0, cw, ch).to_image();
        let inked = add_joint_cap_and_ink(&cropped, joint_xy, 12);

        let norm_name = format!("{}_{}_normal.png", hero_id, part_name);
        let norm_path = output_dir.join(&norm_name);
        inked
            .save_with_format(&norm_path, ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        parts_normal.insert(part_name.to_string(), json!(norm_path.to_string_lossy()));
        urls_normal.insert(
            part_name.to_string(),
            json!(format!("/vault/{}/rig_parts/{}", hero_id, norm_name)),
        );

        let mut dmg = inked.clone();
        let (pw, ph) = dmg.dimensions();
        draw_thick_line_rgba(
            &mut dmg,
            pw as f32 * 0.25,
            ph as f32 * 0.30,
            pw as f32 * 0.65,
            ph as f32 * 0.55,
            Rgba([20, 20, 25, 220]),
            2,
        );
        draw_thick_line_rgba(
            &mut dmg,
            pw as f32 * 0.30,
            ph as f32 * 0.38,
            pw as f32 * 0.58,
            ph as f32 * 0.60,
            Rgba([255, 140, 20, 190]),
            1,
        );
        let dmg_name = format!("{}_{}_damaged.png", hero_id, part_name);
        let dmg_path = output_dir.join(&dmg_name);
        dmg.save_with_format(&dmg_path, ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        parts_damaged.insert(part_name.to_string(), json!(dmg_path.to_string_lossy()));
        urls_damaged.insert(
            part_name.to_string(),
            json!(format!("/vault/{}/rig_parts/{}", hero_id, dmg_name)),
        );

        part_meta.insert(
            part_name.to_string(),
            json!({
                "width": pw,
                "height": ph,
                "pivot": [joint_xy.0, joint_xy.1],
                "attach": [attach_offset.0, attach_offset.1],
            }),
        );
    }

    let rig_spec = json!({
        "hero_id": hero_id,
        "rig_type": "master_humanoid_v7_3_rust",
        "joint_bleed_px": 12,
        "ink_outline_px": 2,
        "part_meta": part_meta,
        "skins": {
            "normal": parts_normal,
            "battle_damaged": parts_damaged,
        },
        "skin_urls": {
            "normal": urls_normal,
            "battle_damaged": urls_damaged,
        },
        "cape_physics": {
            "enabled": true,
            "segments": 6,
            "gravity": 0.42,
            "wind": 0.35,
        }
    });

    atomic_write_json(&output_dir.join(format!("{}_rig.json", hero_id)), &rig_spec)
        .map_err(|e| e.to_string())?;
    Ok(rig_spec)
}
