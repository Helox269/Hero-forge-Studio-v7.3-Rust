let CURRENT_XSHEET = null;
let PLAYING = false;
let CURRENT_FRAME = 0;
let LAST_TICK = 0;
let ACTIVE_AUDIO = null;
let ACTIVE_SHOT_IDX = -1;
let HEROES_CACHE = [];
const BACKDROP_IMG_CACHE = new Map();

const canvas = document.getElementById("stageCanvas");
const ctx = canvas.getContext("2d");

function logLine(msg) {
  const box = document.getElementById("consoleLog");
  box.innerHTML = `[${new Date().toLocaleTimeString()}] ${msg}<br>` + box.innerHTML;
}

async function loadHardware() {
  const r = await fetch("/api/hardware");
  const hw = await r.json();
  const pills = document.getElementById("hwPills");
  const aiReady = hw.ai_phases_ready && (hw.ai_phases_ready.llm || hw.ai_phases_ready.sd || hw.ai_phases_ready.tts_kokoro);
  pills.innerHTML = `
    <span class="pill ok">GPU: ${hw.vulkan_device_name}</span>
    <span class="pill ${hw.ram_guard_ok ? "ok" : "warn"}">Free RAM: ${hw.free_ram_gb}/${hw.total_ram_gb} GB</span>
    <span class="pill ${hw.engines_present.ffmpeg ? "ok" : "warn"}">FFmpeg: ${hw.engines_present.ffmpeg ? "Ready" : "Missing"}</span>
    <span class="pill ${aiReady ? "ok" : ""}">Local AI: ${aiReady ? "Models Ready" : "Starter Mode"}</span>
  `;
  if (hw.warnings && hw.warnings.length) {
    hw.warnings.forEach(w => logLine("NOTE: " + w));
  }
}

async function loadHeroes() {
  const r = await fetch("/api/heroes");
  const data = await r.json();
  HEROES_CACHE = data.heroes || [];
  const list = document.getElementById("heroList");
  list.innerHTML = HEROES_CACHE.map(h => {
    const hasRig = h.rig_json && h.rig_json !== "{}";
    return `
    <div class="hero-item">
      <div>
        <span class="swatch" style="background:${h.secondary_color}"></span>
        <strong>${h.name}</strong>
        <span style="color:#94a3b8">(${h.role}${hasRig ? " · PNG Rig" : ""})</span>
      </div>
      <div style="display:flex; gap:5px;">
        <button class="secondary" style="padding:4px 7px;font-size:0.73rem" onclick="uploadHeroArt('${h.hero_id}')">Art/Rig</button>
        <button class="secondary" style="padding:4px 7px;font-size:0.73rem" onclick="auditionHero('${h.hero_id}')">Voice</button>
        <button class="secondary" style="padding:4px 7px;font-size:0.73rem;color:#fca5a5" onclick="deleteHero('${h.hero_id}')">Del</button>
      </div>
    </div>`;
  }).join("");
}

async function saveHero() {
  const name = document.getElementById("hName").value.trim();
  if (!name) return alert("Enter a hero name");
  const body = {
    name,
    alias: document.getElementById("hAlias").value.trim() || name.toUpperCase(),
    role: document.getElementById("hRole").value,
    voice_fx: document.getElementById("hVoiceFx").value,
    secondary_color: document.getElementById("hColor").value,
    accent_color: document.getElementById("hColor").value,
    voice_prompt: document.getElementById("hVoicePrompt").value.trim() || "Confident heroic voice",
  };
  await fetch("/api/heroes", { method: "POST", headers: {"Content-Type": "application/json"}, body: JSON.stringify(body) });
  document.getElementById("hName").value = "";
  logLine(`Saved ${name} to Universe Bible!`);
  loadHeroes();
}

async function auditionHero(heroId) {
  logLine(`Designing & locking voice seed for ${heroId}...`);
  const r = await fetch(`/api/heroes/${heroId}/audition-voice`, {
    method: "POST",
    headers: {"Content-Type": "application/json"},
    body: JSON.stringify({ sample_line: "This city belongs to the heroes. Stand down!" }),
  });
  const d = await r.json();
  if (d.audio_url) {
    new Audio(d.audio_url + "?t=" + Date.now()).play().catch(() => {});
    logLine(`Locked voice seed for ${heroId} (${d.engine}).`);
  }
}


async function deleteHero(heroId) {
  if (HEROES_CACHE.length <= 1) return alert("Keep at least 1 hero in the Universe Bible.");
  if (!confirm(`Delete hero "${heroId}"?`)) return;
  await fetch(`/api/heroes/${heroId}`, { method: "DELETE" });
  logLine(`Removed ${heroId} from Universe Bible.`);
  loadHeroes();
}

function auditionFirstHero() {
  if (HEROES_CACHE.length) auditionHero(HEROES_CACHE[0].hero_id);
}

async function downloadAllEngines() {
  logLine("Starting 1-click portable engine download (koboldcpp, rhubarb, realesrgan, ffmpeg)...");
  await fetch("/api/engines/download/all", { method: "POST" });
  const timer = setInterval(async () => {
    const r = await fetch("/api/hardware");
    const hw = await r.json();
    const st = hw.download_state;
    document.getElementById("phaseBadge").textContent = st.message;
    document.getElementById("progressFill").style.width = st.progress + "%";
    if (!st.running) {
      clearInterval(timer);
      loadHardware();
      logLine(st.message);
    }
  }, 1500);
}

function renderDownloadLinks(movieId, m) {
  const dl = document.getElementById("downloadLinks");
  let html = "";
  if (m.mp4_path) html += `<a href="/api/movies/${movieId}/download/mp4">Download 1080p MP4</a>`;
  if (m.srt_path) html += `<a href="/api/movies/${movieId}/download/srt">Download .SRT</a>`;
  if (m.thumbnail_path) html += `<a href="/api/movies/${movieId}/download/thumbnail">Download YouTube Thumbnail</a>`;
  const shorts = JSON.parse(m.shorts_json || "[]");
  shorts.forEach((_, idx) => {
    html += `<a href="/api/movies/${movieId}/download/short_${idx + 1}">9:16 Short #${idx + 1}</a>`;
  });
  dl.innerHTML = html;
}

async function startAutopilot() {
  const story_prompt = document.getElementById("storyPrompt").value.trim();
  if (!story_prompt) return alert("Enter a movie story prompt!");
  const btn = document.getElementById("btnGenerate");
  if (btn) { btn.disabled = true; btn.textContent = "GENERATING MOVIE..."; }
  document.getElementById("downloadLinks").innerHTML = "";
  const useAI = document.getElementById("useKoboldAI").checked;
  logLine(`Launching Autopilot Relay (${useAI ? "Local AI Sequential Mode" : "Instant Starter Mode"})...`);

  const res = await fetch("/api/movies/generate", {
    method: "POST",
    headers: {"Content-Type": "application/json"},
    body: JSON.stringify({
      story_prompt,
      target_minutes: parseFloat(document.getElementById("targetMinutes").value),
      aspect_ratio: document.getElementById("aspectRatio").value,
      render_mode: document.getElementById("renderMode").value,
      export_video: true,
      use_kobold_ai: useAI,
    }),
  });
  const genData = await res.json();
  if (!res.ok) {
    if (btn) { btn.disabled = false; btn.textContent = "AUTO-GENERATE SUPERHERO MOVIE"; }
    logLine("BUSY / ERROR: " + (genData.error || "Could not start movie generation."));
    return;
  }
  const { movie_id } = genData;
  CURRENT_MOVIE_ID = movie_id;
  let stageLoaded = false;

  const poll = setInterval(async () => {
    const mr = await fetch(`/api/movies/${movie_id}`);
    const m = await mr.json();
    document.getElementById("phaseBadge").textContent = m.phase;
    document.getElementById("progressFill").style.width = m.progress + "%";
    document.getElementById("stageTitle").textContent = m.title;

    if (m.xsheet_path && !stageLoaded) {
      stageLoaded = true;
      const xr = await fetch(`/api/movies/${movie_id}/xsheet`);
      CURRENT_XSHEET = await xr.json();
      preloadXsheetRigs(CURRENT_XSHEET);
      populateRetakeShots();
      refreshMovieSelector();
      logLine(`Live 2D Stage Ready! Streaming ${CURRENT_XSHEET.shots.length} comic shots (${CURRENT_XSHEET.total_duration_sec}s)...`);
      restartStage();
    }

    if (m.status === "completed" || m.status === "error") {
      clearInterval(poll);
      if (btn) { btn.disabled = false; btn.textContent = "AUTO-GENERATE SUPERHERO MOVIE"; }
      refreshMovieSelector();
      if (m.status === "completed") {
        logLine(`Completed "${m.title}"!`);
        renderDownloadLinks(movie_id, m);
      } else {
        logLine("ERROR: " + m.error_msg);
      }
    }
  }, 800);
}

// ---------- LIVE ON-2S 2D COMIC CANVAS ENGINE ----------
function findShotAtFrame(frame) {
  if (!CURRENT_XSHEET) return null;
  for (const s of CURRENT_XSHEET.shots) {
    if (frame >= s.start_frame && frame < s.end_frame) return s;
  }
  return CURRENT_XSHEET.shots[CURRENT_XSHEET.shots.length - 1];
}

function visemeAt(visemes, tSec) {
  for (const c of visemes || []) {
    if (tSec >= c.start && tSec <= c.end) return c.value;
  }
  return "X";
}

function getBackdropImg(url) {
  if (!url) return null;
  if (!BACKDROP_IMG_CACHE.has(url)) {
    const im = new Image();
    im.src = url;
    BACKDROP_IMG_CACHE.set(url, im);
  }
  const im = BACKDROP_IMG_CACHE.get(url);
  return (im && im.complete && im.naturalWidth > 0) ? im : null;
}

function drawProceduralHeroCanvas(hero, cx, cy, scale, facing, stepFrame, action, viseme, damaged, chibi, smear) {
  const breath = Math.sin(stepFrame * 0.32) * 4 * scale;
  const punchExt = ["punch", "smash", "uppercut"].includes(action)
    ? ((stepFrame % 12) < 3 ? -18 : ((stepFrame % 12) < 8 ? 64 : 22))
    : 0;
  if (chibi) scale *= 0.92;

  ctx.save();
  ctx.lineWidth = 4;
  ctx.strokeStyle = "#0a0a0e";

  ctx.fillStyle = "rgba(6,8,14,0.72)";
  ctx.beginPath();
  ctx.ellipse(cx, cy + 124 * scale, 82 * scale, 19 * scale, 0, 0, Math.PI * 2);
  ctx.fill();

  const wave = Math.sin(stepFrame * 0.55) * 26 * scale;
  ctx.fillStyle = hero.cape_color || "#ea580c";
  ctx.beginPath();
  ctx.moveTo(cx - facing * 24 * scale, cy - 40 * scale + breath);
  ctx.lineTo(cx - facing * 96 * scale - wave * 0.5, cy + 18 * scale);
  ctx.lineTo(cx - facing * 122 * scale - wave, cy + 102 * scale);
  ctx.lineTo(cx - facing * 34 * scale, cy + 84 * scale);
  ctx.closePath(); ctx.fill(); ctx.stroke();

  for (const side of [-1, 1]) {
    const lx0 = cx + side * 22 * scale, ly0 = cy + 34 * scale + breath;
    const lx1 = cx + side * 38 * scale, ly1 = cy + 120 * scale;
    ctx.lineCap = "round";
    ctx.strokeStyle = "#0a0a0e"; ctx.lineWidth = 28 * scale;
    ctx.beginPath(); ctx.moveTo(lx0, ly0); ctx.lineTo(lx1, ly1); ctx.stroke();
    ctx.strokeStyle = hero.primary_color; ctx.lineWidth = 20 * scale;
    ctx.beginPath(); ctx.moveTo(lx0, ly0); ctx.lineTo(lx1, ly1); ctx.stroke();
  }

  ctx.lineWidth = 4; ctx.strokeStyle = "#0a0a0e"; ctx.fillStyle = hero.primary_color;
  ctx.beginPath();
  ctx.moveTo(cx - 46 * scale, cy - 48 * scale + breath);
  ctx.lineTo(cx + 46 * scale, cy - 48 * scale + breath);
  ctx.lineTo(cx + 28 * scale, cy + 40 * scale + breath);
  ctx.lineTo(cx - 28 * scale, cy + 40 * scale + breath);
  ctx.closePath(); ctx.fill(); ctx.stroke();

  ctx.fillStyle = hero.accent_color;
  ctx.beginPath();
  ctx.moveTo(cx, cy - 26 * scale + breath);
  ctx.lineTo(cx + 16 * scale, cy - 6 * scale + breath);
  ctx.lineTo(cx, cy + 12 * scale + breath);
  ctx.lineTo(cx - 16 * scale, cy - 6 * scale + breath);
  ctx.closePath(); ctx.fill(); ctx.stroke();

  if (damaged) {
    ctx.strokeStyle = "#0f0f12"; ctx.lineWidth = 4;
    ctx.beginPath(); ctx.moveTo(cx - 24 * scale, cy - 30 * scale); ctx.lineTo(cx + 10 * scale, cy + 6 * scale); ctx.stroke();
    ctx.strokeStyle = "#ffbe28"; ctx.lineWidth = 2;
    ctx.beginPath(); ctx.moveTo(cx - 18 * scale, cy - 24 * scale); ctx.lineTo(cx + 14 * scale, cy - 2 * scale); ctx.stroke();
  }

  const shX = cx + facing * 42 * scale, shY = cy - 36 * scale + breath;
  const hX = shX + facing * (38 + punchExt) * scale;
  const hY = shY + (14 - (action === "uppercut" ? 26 : 0)) * scale;
  if (smear && punchExt > 40) {
    ctx.fillStyle = hero.accent_color; ctx.globalAlpha = 0.72;
    ctx.beginPath();
    ctx.moveTo(shX, shY - 18 * scale); ctx.lineTo(hX + facing * 30 * scale, hY - 22 * scale);
    ctx.lineTo(hX + facing * 30 * scale, hY + 22 * scale); ctx.lineTo(shX, shY + 18 * scale);
    ctx.closePath(); ctx.fill(); ctx.globalAlpha = 1.0;
  }
  ctx.strokeStyle = "#0a0a0e"; ctx.lineWidth = 26 * scale;
  ctx.beginPath(); ctx.moveTo(shX, shY); ctx.lineTo(hX, hY); ctx.stroke();
  ctx.strokeStyle = hero.secondary_color; ctx.lineWidth = 18 * scale;
  ctx.beginPath(); ctx.moveTo(shX, shY); ctx.lineTo(hX, hY); ctx.stroke();

  const headR = (chibi ? 46 : 34) * scale;
  const hx = cx, hy = cy - (chibi ? 94 : 84) * scale + breath;
  ctx.lineWidth = 4; ctx.strokeStyle = "#0a0a0e"; ctx.fillStyle = hero.secondary_color;
  ctx.beginPath(); ctx.arc(hx, hy, headR, 0, Math.PI * 2); ctx.fill(); ctx.stroke();

  const blink = (stepFrame % 48) < 2;
  const ey = hy - 6 * scale;
  for (const off of [-12, 12]) {
    const ex = hx + (off + facing * 6) * scale;
    if (blink) {
      ctx.beginPath(); ctx.moveTo(ex - 9 * scale, ey); ctx.lineTo(ex + 9 * scale, ey); ctx.stroke();
    } else {
      ctx.fillStyle = "#fff";
      ctx.beginPath();
      ctx.moveTo(ex - 10 * scale, ey - 6 * scale); ctx.lineTo(ex + 10 * scale, ey - 2 * scale);
      ctx.lineTo(ex + 6 * scale, ey + 7 * scale); ctx.lineTo(ex - 8 * scale, ey + 5 * scale);
      ctx.closePath(); ctx.fill(); ctx.stroke();
    }
  }

  const openMap = { X: 2, A: 4, B: 7, C: 12, D: 16, E: 11, F: 8 };
  const mh = (openMap[viseme] || 6) * 0.65 * scale;
  ctx.fillStyle = "#140a0e";
  ctx.beginPath();
  ctx.ellipse(hx + facing * 4, hy + 14 * scale, 12 * scale, Math.max(2, mh), 0, 0, Math.PI * 2);
  ctx.fill(); ctx.stroke();
  ctx.restore();
}

function drawHeroUnifiedCanvas(hero, cx, cy, scale, facing, stepFrame, action, viseme, damaged, chibi, smear) {
  if (typeof drawRiggedHeroCanvas === "function") {
    const drew = drawRiggedHeroCanvas(ctx, hero, cx, cy, scale, facing, stepFrame, action, viseme, damaged, chibi, smear);
    if (drew) return;
  }
  drawProceduralHeroCanvas(hero, cx, cy, scale, facing, stepFrame, action, viseme, damaged, chibi, smear);
}

function drawFrame(frame) {
  if (!CURRENT_XSHEET) return;
  const shot = findShotAtFrame(frame);
  if (!shot) return;
  const w = canvas.width, h = canvas.height;
  const lf = Math.max(0, frame - shot.start_frame);
  const tSec = lf / CURRENT_XSHEET.fps;
  const rec = shot.recipe;
  const fx = rec.fx || [];
  const speaker = CURRENT_XSHEET.heroes[shot.speaker_id];
  const other = shot.other_hero_id ? CURRENT_XSHEET.heroes[shot.other_hero_id] : null;

  document.getElementById("shotInfo").textContent = `Shot ${shot.shot_index + 1}/${CURRENT_XSHEET.shots.length} · ${shot.recipe_id}`;

  if (PLAYING && ACTIVE_SHOT_IDX !== shot.shot_index) {
    ACTIVE_SHOT_IDX = shot.shot_index;
    if (ACTIVE_AUDIO) ACTIVE_AUDIO.pause();
    if (shot.audio_url) {
      ACTIVE_AUDIO = new Audio(shot.audio_url + "?t=" + Date.now());
      ACTIVE_AUDIO.play().catch(() => {});
    }
  }

  const impactFrame = Math.floor(shot.num_frames * 0.42);
  if (fx.includes("impact_flash") && lf === impactFrame) {
    ctx.fillStyle = "#fff"; ctx.fillRect(0, 0, w, h);
    ctx.strokeStyle = "#0a0a0e"; ctx.lineWidth = 6;
    for (let deg = 0; deg < 360; deg += 12) {
      const a = deg * Math.PI / 180;
      ctx.beginPath(); ctx.moveTo(w / 2, h / 2); ctx.lineTo(w / 2 + Math.cos(a) * w, h / 2 + Math.sin(a) * w); ctx.stroke();
    }
    ctx.fillStyle = "#e11d48"; ctx.font = "900 110px Impact, sans-serif";
    ctx.fillText(shot.callout_text || "KRAK!", w * 0.36, h * 0.54);
    return;
  }

  const hitStop = rec.hit_stop || 0;
  const effFrame = (hitStop > 0 && lf >= impactFrame && lf < impactFrame + hitStop) ? impactFrame : lf;
  const charStep = Math.floor(effFrame / 2);
  const shakeX = (rec.camera.includes("shake") && Math.abs(lf - impactFrame) < 8) ? Math.sin(lf * 2.7) * 14 : 0;

  const bdImg = getBackdropImg(shot.backdrop_url);
  if (rec.backdrop === "notebook_paper") {
    ctx.fillStyle = "#f8f4e8"; ctx.fillRect(0, 0, w, h);
    ctx.strokeStyle = "#b9d2ee"; ctx.lineWidth = 2;
    for (let y = 40; y < h; y += 36) { ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(w, y); ctx.stroke(); }
    ctx.strokeStyle = "#eb6e6e"; ctx.lineWidth = 3;
    ctx.beginPath(); ctx.moveTo(w * 0.11, 0); ctx.lineTo(w * 0.11, h); ctx.stroke();
  } else if (bdImg) {
    const pan = (lf * 3) % Math.max(1, Math.floor(w * 0.1));
    ctx.drawImage(bdImg, -pan, 0, w * 1.12, h);
  } else {
    const grad = ctx.createLinearGradient(0, 0, 0, h);
    grad.addColorStop(0, "#0c122a"); grad.addColorStop(1, "#2a1945");
    ctx.fillStyle = grad; ctx.fillRect(0, 0, w, h);
    const camX = lf * 9 + shakeX;
    for (let i = 0; i < 14; i++) {
      const bx = (((i * 170 - camX * 0.25) % (w + 220)) + (w + 220)) % (w + 220) - 110;
      const bh = h * (0.28 + ((i * 37) % 24) / 100);
      ctx.fillStyle = "#121626"; ctx.strokeStyle = "#08080c"; ctx.lineWidth = 3;
      ctx.fillRect(bx, h - bh, 120, bh); ctx.strokeRect(bx, h - bh, 120, bh);
    }
    ctx.fillStyle = "#10121a"; ctx.fillRect(0, h * 0.80, w, h * 0.20);
  }

  if (fx.includes("speed_lines") || fx.includes("red_speed_lines")) {
    ctx.strokeStyle = fx.includes("red_speed_lines") ? "#f43f5e" : "rgba(255,255,255,0.65)";
    ctx.lineWidth = 3;
    for (let k = 0; k < 24; k++) {
      const a = ((k * 15 + lf * 4) % 360) * Math.PI / 180;
      ctx.beginPath();
      ctx.moveTo(w / 2 + Math.cos(a) * 280, h / 2 + Math.sin(a) * 280);
      ctx.lineTo(w / 2 + Math.cos(a) * 900, h / 2 + Math.sin(a) * 900);
      ctx.stroke();
    }
  }

  const vis = visemeAt(shot.visemes, tSec);
  if (other && other.hero_id !== speaker.hero_id && !rec.chibi) {
    drawHeroUnifiedCanvas(other, w * 0.72 + shakeX, h * 0.62, 1.05, -1, charStep, "stance", "X", false, false, false);
    drawHeroUnifiedCanvas(speaker, w * 0.30 + shakeX, h * 0.62, 1.12, 1, charStep, rec.action, vis, shot.skin === "battle_damaged", false, rec.smear);
  } else {
    drawHeroUnifiedCanvas(speaker, (rec.intro_card ? w * 0.34 : w * 0.50) + shakeX, h * 0.62, 1.15, 1, charStep, rec.action, vis, shot.skin === "battle_damaged", rec.chibi, rec.smear);
  }

  if (rec.intro_card && lf >= 4) {
    ctx.fillStyle = speaker.secondary_color; ctx.strokeStyle = "#0a0a0e"; ctx.lineWidth = 5;
    ctx.beginPath();
    ctx.moveTo(w * 0.54, h * 0.14); ctx.lineTo(w * 0.95, h * 0.14);
    ctx.lineTo(w * 0.93, h * 0.35); ctx.lineTo(w * 0.52, h * 0.35);
    ctx.closePath(); ctx.fill(); ctx.stroke();
    ctx.fillStyle = "#0a0a0e"; ctx.font = "900 48px Impact, sans-serif";
    ctx.fillText(speaker.name.toUpperCase(), w * 0.56, h * 0.24);
    ctx.fillStyle = "#fff"; ctx.font = "700 22px Segoe UI, sans-serif";
    ctx.fillText(speaker.alias || "HERO", w * 0.56, h * 0.30);
  }

  if (shot.dialogue) {
    ctx.fillStyle = "rgba(10,12,20,0.92)"; ctx.strokeStyle = speaker.accent_color; ctx.lineWidth = 3;
    ctx.fillRect(w * 0.05, h * 0.85, w * 0.90, h * 0.11);
    ctx.strokeRect(w * 0.05, h * 0.85, w * 0.90, h * 0.11);
    ctx.fillStyle = "#f8fafc"; ctx.font = "700 22px Segoe UI, sans-serif";
    ctx.fillText(`${speaker.name.toUpperCase()}: ${shot.dialogue.slice(0, 86)}`, w * 0.07, h * 0.918);
  }
}

function loop(ts) {
  if (PLAYING && CURRENT_XSHEET) {
    if (ts - LAST_TICK >= 1000 / CURRENT_XSHEET.fps) {
      LAST_TICK = ts;
      drawFrame(CURRENT_FRAME);
      CURRENT_FRAME++;
      if (CURRENT_FRAME >= CURRENT_XSHEET.total_frames) {
        PLAYING = false;
      }
    }
  }
  requestAnimationFrame(loop);
}

function playStage() { if (CURRENT_XSHEET) PLAYING = true; }
function pauseStage() { PLAYING = false; if (ACTIVE_AUDIO) ACTIVE_AUDIO.pause(); }
function restartStage() { CURRENT_FRAME = 0; ACTIVE_SHOT_IDX = -1; PLAYING = true; }

loadHardware();
loadHeroes();
initPanels();
requestAnimationFrame(loop);
