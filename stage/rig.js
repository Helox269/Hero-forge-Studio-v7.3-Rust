/**
 * HeroForge v7.1 Stage Rig Renderer (Parity with core/rig_runtime.py)
 * Loads layered PNG parts from /vault/{hero_id}/rig_parts/, animates articulated joints,
 * runs deterministic Verlet cape physics, and swaps normal <-> battle_damaged skins.
 */
const RIG_IMG_CACHE = new Map();

const ACTION_POSES_JS = {
  stance:         { torso: 0,   head: 0,   arm_back: 12,   arm_front: -18,  leg_l: 8,   leg_r: -8 },
  talk:           { torso: 2,   head: -4,  arm_back: 10,   arm_front: -25,  leg_l: 6,   leg_r: -6 },
  hero_pose:      { torso: -5,  head: -6,  arm_back: 28,   arm_front: -48,  leg_l: 16,  leg_r: -14 },
  villain_loom:   { torso: 6,   head: 8,   arm_back: 35,   arm_front: -35,  leg_l: 12,  leg_r: -12 },
  standoff:       { torso: 4,   head: -2,  arm_back: 22,   arm_front: -52,  leg_l: 18,  leg_r: -16 },
  punch:          { torso: 14,  head: -6,  arm_back: 42,   arm_front: -92,  leg_l: 22,  leg_r: -22 },
  smash:          { torso: 20,  head: 10,  arm_back: -120, arm_front: -115, leg_l: 24,  leg_r: -18 },
  uppercut:       { torso: -12, head: -14, arm_back: 32,   arm_front: -138, leg_l: 18,  leg_r: -20 },
  dash:           { torso: 22,  head: -12, arm_back: 55,   arm_front: -30,  leg_l: 35,  leg_r: -32 },
  dodge:          { torso: -24, head: 12,  arm_back: -40,  arm_front: 45,   leg_l: -25, leg_r: 28 },
  land:           { torso: 26,  head: -10, arm_back: 48,   arm_front: -65,  leg_l: 34,  leg_r: -28 },
  power_charge:   { torso: -10, head: -16, arm_back: 55,   arm_front: -55,  leg_l: 20,  leg_r: -20 },
  beam_blast:     { torso: 8,   head: -4,  arm_back: -75,  arm_front: -88,  leg_l: 22,  leg_r: -20 },
  damaged_stance: { torso: 12,  head: 14,  arm_back: 18,   arm_front: -12,  leg_l: 14,  leg_r: -10 },
  alert_stance:   { torso: -6,  head: -8,  arm_back: 24,   arm_front: -40,  leg_l: 15,  leg_r: -15 },
  closeup_glare:  { torso: 0,   head: 4,   arm_back: 10,   arm_front: -15,  leg_l: 6,   leg_r: -6 },
  chibi_explain:  { torso: 0,   head: -8,  arm_back: 20,   arm_front: -62,  leg_l: 12,  leg_r: -12 },
};

function getRigImage(url) {
  if (!url) return null;
  if (!RIG_IMG_CACHE.has(url)) {
    const im = new Image();
    im.src = url;
    RIG_IMG_CACHE.set(url, im);
  }
  const cached = RIG_IMG_CACHE.get(url);
  return (cached && cached.complete && cached.naturalWidth > 0) ? cached : null;
}

function preloadXsheetRigs(xsheet) {
  if (!xsheet || !xsheet.heroes) return;
  for (const h of Object.values(xsheet.heroes)) {
    const rd = h.rig_data;
    if (!rd || !rd.skin_urls) continue;
    for (const skinObj of Object.values(rd.skin_urls)) {
      for (const url of Object.values(skinObj)) {
        getRigImage(url);
      }
    }
  }
}

function computePoseAnglesJS(action, stepFrame) {
  const base = { ...(ACTION_POSES_JS[action] || ACTION_POSES_JS.stance) };
  const breath = Math.sin(stepFrame * 0.32);
  base.torso += breath * 2.2;
  base.head += Math.sin(stepFrame * 0.24) * 3.0;
  base.arm_back += breath * 4.0;
  if (["punch", "smash", "uppercut", "beam_blast"].includes(action)) {
    const phase = (stepFrame % 12) / 12.0;
    if (phase < 0.25) { base.arm_front += 42.0; base.torso -= 10.0; }
    else if (phase < 0.62) { base.arm_front -= 24.0; base.torso += 8.0; }
    else { base.arm_front -= 6.0; }
  } else if (["dash", "dodge"].includes(action)) {
    const swing = Math.sin(stepFrame * 0.9) * 24.0;
    base.leg_l += swing; base.leg_r -= swing; base.arm_front -= swing * 0.6;
  }
  return base;
}

function simulateVerletCapeJS(anchorX, anchorY, scale, facing, stepFrame, segments = 6, wind = 0.35, gravity = 0.42) {
  const segLen = 26.0 * scale;
  const pts = [];
  const prev = [];
  for (let i = 0; i < segments; i++) {
    const x = anchorX - facing * i * segLen * 0.55;
    const y = anchorY + i * segLen * 0.72;
    pts.push([x, y]);
    prev.push([x, y]);
  }
  const simSteps = 18;
  const baseT = Math.max(0, stepFrame - simSteps);
  for (let k = 0; k < simSteps; k++) {
    const t = baseT + k;
    const gust = (wind * 18.0 + Math.sin(t * 0.55) * 9.5 + Math.cos(t * 0.23) * 4.0) * scale;
    for (let i = 1; i < segments; i++) {
      const vx = (pts[i][0] - prev[i][0]) * 0.86;
      const vy = (pts[i][1] - prev[i][1]) * 0.86;
      prev[i][0] = pts[i][0]; prev[i][1] = pts[i][1];
      pts[i][0] += vx - facing * gust * (0.28 + 0.08 * i);
      pts[i][1] += vy + gravity * 14.0 * scale;
    }
    for (let iter = 0; iter < 3; iter++) {
      pts[0][0] = anchorX; pts[0][1] = anchorY;
      for (let i = 1; i < segments; i++) {
        const dx = pts[i][0] - pts[i - 1][0];
        const dy = pts[i][1] - pts[i - 1][1];
        const d = Math.hypot(dx, dy) || 1e-5;
        const diff = (d - segLen) / d;
        if (i === 1) {
          pts[i][0] -= dx * diff; pts[i][1] -= dy * diff;
        } else {
          pts[i - 1][0] += dx * diff * 0.35; pts[i - 1][1] += dy * diff * 0.35;
          pts[i][0] -= dx * diff * 0.65; pts[i][1] -= dy * diff * 0.65;
        }
      }
    }
  }
  return pts;
}

function drawRiggedHeroCanvas(ctx, hero, cx, cy, scale, facing, stepFrame, action, viseme, damaged, chibi, smear) {
  const rd = hero && hero.rig_data;
  if (!rd || !rd.skin_urls) return false;
  const skinKey = (damaged && rd.skin_urls.battle_damaged) ? "battle_damaged" : "normal";
  const urls = rd.skin_urls[skinKey] || rd.skin_urls.normal;
  const torsoImg = getRigImage(urls.torso);
  if (!torsoImg) return false;

  if (chibi) scale *= 0.88;
  const partScale = scale * 0.42;
  const angles = computePoseAnglesJS(action, stepFrame);
  const breathY = Math.sin(stepFrame * 0.32) * 4.0 * scale;
  const flipX = facing < 0;
  const meta = rd.part_meta || {};

  ctx.save();
  // Ground shadow
  ctx.fillStyle = "rgba(6,8,14,0.72)";
  ctx.beginPath();
  ctx.ellipse(cx, cy + 124 * scale, 82 * scale, 19 * scale, 0, 0, Math.PI * 2);
  ctx.fill();

  // Deterministic Verlet Cape
  const capeCfg = rd.cape_physics || {};
  if (capeCfg.enabled !== false) {
    const spine = simulateVerletCapeJS(
      cx - facing * 16 * scale, cy - 44 * scale + breathY, scale, facing, stepFrame,
      capeCfg.segments || 6, capeCfg.wind || 0.35, capeCfg.gravity || 0.42
    );
    ctx.fillStyle = hero.cape_color || "#ea580c";
    ctx.strokeStyle = "#0a0a0e"; ctx.lineWidth = 4;
    ctx.beginPath();
    spine.forEach((p, i) => {
      const lx = p[0] - facing * (6 + i * 5) * scale;
      if (i === 0) ctx.moveTo(lx, p[1]); else ctx.lineTo(lx, p[1]);
    });
    for (let i = spine.length - 1; i >= 0; i--) {
      const rx = spine[i][0] + facing * (10 + i * 7) * scale;
      ctx.lineTo(rx, spine[i][1] + 4 * scale);
    }
    ctx.closePath(); ctx.fill(); ctx.stroke();
  }

  function drawPart(partKey, angleDeg, extraScale = 1.0) {
    const im = getRigImage(urls[partKey]);
    if (!im) return;
    const pm = meta[partKey] || {};
    const piv = pm.pivot || [im.naturalWidth * 0.5, im.naturalHeight * 0.2];
    const att = pm.attach || [0, 0];
    const tx = cx + (att[0] * (flipX ? -1 : 1)) * scale;
    const ty = cy + att[1] * scale + breathY;
    const s = partScale * extraScale;
    ctx.save();
    ctx.translate(tx, ty);
    ctx.rotate((angleDeg * (flipX ? -1 : 1)) * Math.PI / 180);
    if (flipX) ctx.scale(-1, 1);
    ctx.drawImage(im, -piv[0] * s, -piv[1] * s, im.naturalWidth * s, im.naturalHeight * s);
    ctx.restore();
  }

  const backArm = flipX ? "arm_right" : "arm_left";
  const frontArm = flipX ? "arm_left" : "arm_right";
  drawPart(backArm, angles.arm_back);
  drawPart("leg_left", angles.leg_l);
  drawPart("leg_right", angles.leg_r);
  drawPart("torso", angles.torso);
  drawPart("head", angles.head, chibi ? 1.35 : 1.0);

  if (smear && ["punch", "smash", "uppercut"].includes(action) && [3, 4, 5, 6].includes(stepFrame % 12)) {
    ctx.fillStyle = hero.accent_color || "#fbbf24";
    ctx.globalAlpha = 0.72;
    const sx = cx + facing * 36 * scale, sy = cy - 32 * scale + breathY;
    ctx.beginPath();
    ctx.moveTo(sx, sy - 18 * scale); ctx.lineTo(sx + facing * 105 * scale, sy - 26 * scale);
    ctx.lineTo(sx + facing * 105 * scale, sy + 22 * scale); ctx.lineTo(sx, sy + 18 * scale);
    ctx.closePath(); ctx.fill();
    ctx.globalAlpha = 1.0;
  }

  drawPart(frontArm, angles.arm_front);

  if (viseme !== "X") {
    const openMap = { A: 4, B: 7, C: 12, D: 16, E: 11, F: 8 };
    const mh = Math.max(2, (openMap[viseme] || 6) * 0.55 * scale);
    ctx.fillStyle = "#140a0e"; ctx.strokeStyle = "rgba(255,255,255,0.7)"; ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.ellipse(cx + facing * 5 * scale, cy - (chibi ? 74 : 70) * scale + breathY, 11 * scale, mh, 0, 0, Math.PI * 2);
    ctx.fill(); ctx.stroke();
  }
  ctx.restore();
  return true;
}
