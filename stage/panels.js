/**
 * HeroForge v7.1 UI Panels:
 * 1. 1-Click GGUF Model Manager Modal (~4.80 GB Core Pack + Optional Qwen3-TTS, Disk Guard)
 * 2. Edit Shot / Retake Drawer below live stage + 1-Click Re-Export MP4
 */
let RECIPES_LIST = [];
let CURRENT_MOVIE_ID = null;

async function initPanels() {
  try {
    const r = await fetch("/api/recipes");
    const d = await r.json();
    RECIPES_LIST = d.recipes || [];
    const sel = document.getElementById("editRecipe");
    if (sel) {
      sel.innerHTML = RECIPES_LIST.map(rec => `<option value="${rec.id}">${rec.id} — ${rec.name}</option>`).join("");
    }
    refreshMovieSelector();
  } catch (e) {
    console.warn("Panel init error:", e);
  }
}

async function openModelManager() {
  document.getElementById("modelModal").classList.add("open");
  await refreshModelModal();
}

function closeModelManager() {
  document.getElementById("modelModal").classList.remove("open");
}

async function refreshModelModal() {
  const r = await fetch("/api/models");
  const d = await r.json();
  document.getElementById("modalDiskInfo").textContent =
    `Free SSD: ${d.free_disk_gb} GB · Core Pack: ~${d.core_total_gb} GB · Optional Voice Cloner: ~${d.optional_total_gb} GB`;

  const list = document.getElementById("modelList");
  list.innerHTML = d.models.map(m => `
    <div class="model-row">
      <div>
        <strong>${m.name}</strong>
        <span class="pill ${m.installed ? "ok" : ""}" style="margin-left:6px">${m.installed ? `Installed (${m.actual_mb} MB)` : `~${m.size_mb} MB`}</span>
        <div style="font-size:0.75rem;color:#94a3b8;margin-top:3px">${m.note} · License: ${m.license}</div>
      </div>
      <button class="${m.installed ? "secondary" : "cyan"}" style="padding:6px 10px;white-space:nowrap"
        onclick="startModelDownload('${m.id}')" ${m.installed ? "disabled" : ""}>
        ${m.installed ? "Ready" : "Download"}
      </button>
    </div>
  `).join("");
}

async function startModelDownload(modelId) {
  document.getElementById("modelStatusText").textContent = `Starting download: ${modelId}...`;
  await fetch(`/api/models/download/${modelId}`, { method: "POST" });
  const timer = setInterval(async () => {
    const r = await fetch("/api/models");
    const d = await r.json();
    const st = d.download_state;
    document.getElementById("modelStatusText").textContent = st.message;
    document.getElementById("modelProgressFill").style.width = st.progress + "%";
    if (!st.running) {
      clearInterval(timer);
      refreshModelModal();
      if (typeof loadHardware === "function") loadHardware();
      if (typeof logLine === "function") logLine(st.message);
    }
  }, 1500);
}

async function uploadHeroArt(heroId) {
  const inp = document.createElement("input");
  inp.type = "file";
  inp.accept = "image/png,image/jpeg,image/webp";
  inp.onchange = async () => {
    if (!inp.files || !inp.files[0]) return;
    const fd = new FormData();
    fd.append("file", inp.files[0]);
    logLine(`Auto-rigging A-Pose artwork for ${heroId} (12px joint bleed + 2px ink + battle_damaged skin)...`);
    const r = await fetch(`/api/heroes/${heroId}/upload-art`, { method: "POST", body: fd });
    if (r.ok) {
      logLine(`Rig ready for ${heroId}! Articulated limbs + Verlet cape enabled.`);
      loadHeroes();
    } else {
      logLine(`Rig upload failed for ${heroId}.`);
    }
  };
  inp.click();
}

// --- EDIT SHOT / RETAKE DRAWER ---
async function refreshMovieSelector() {
  const r = await fetch("/api/movies");
  const d = await r.json();
  const sel = document.getElementById("movieSelect");
  if (!sel) return;
  const movies = d.movies || [];
  sel.innerHTML = movies.length
    ? movies.map(m => `<option value="${m.movie_id}">${m.title} (${m.status})</option>`).join("")
    : `<option value="">No movies yet</option>`;
  if (CURRENT_MOVIE_ID) sel.value = CURRENT_MOVIE_ID;
}

async function loadSelectedMovie(movieId) {
  if (!movieId) return;
  CURRENT_MOVIE_ID = movieId;
  const xr = await fetch(`/api/movies/${movieId}/xsheet`);
  if (!xr.ok) return;
  CURRENT_XSHEET = await xr.json();
  preloadXsheetRigs(CURRENT_XSHEET);
  document.getElementById("stageTitle").textContent = CURRENT_XSHEET.title;
  populateRetakeShots();
  restartStage();
}

function populateRetakeShots() {
  const sel = document.getElementById("editShotIndex");
  if (!sel || !CURRENT_XSHEET) return;
  sel.innerHTML = CURRENT_XSHEET.shots.map(s =>
    `<option value="${s.shot_index}">Shot #${s.shot_index + 1} — ${s.recipe_id} (${s.speaker_id})</option>`
  ).join("");
  fillRetakeFormFromShot(0);
}

function fillRetakeFormFromShot(idx) {
  if (!CURRENT_XSHEET || !CURRENT_XSHEET.shots[idx]) return;
  const s = CURRENT_XSHEET.shots[idx];
  document.getElementById("editDialogue").value = s.dialogue || "";
  document.getElementById("editRecipe").value = s.recipe_id;
  document.getElementById("editEmotion").value = s.emotion || "confident";
  document.getElementById("editSkin").value = s.skin || "normal";
  document.getElementById("editCallout").value = s.callout_text || "";
}

async function applyShotRetake() {
  if (!CURRENT_MOVIE_ID || !CURRENT_XSHEET) return alert("Generate or load a movie first.");
  const idx = parseInt(document.getElementById("editShotIndex").value, 10);
  const body = {
    dialogue: document.getElementById("editDialogue").value,
    recipe_id: document.getElementById("editRecipe").value,
    emotion: document.getElementById("editEmotion").value,
    skin: document.getElementById("editSkin").value,
    callout_text: document.getElementById("editCallout").value,
    render_preview_clip: true,
  };
  logLine(`Retaking Shot #${idx + 1} via SQLite cache...`);
  const r = await fetch(`/api/movies/${CURRENT_MOVIE_ID}/shots/${idx}/retake`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!r.ok) {
    logLine("Retake failed.");
    return;
  }
  const d = await r.json();
  CURRENT_XSHEET = d.xsheet;
  preloadXsheetRigs(CURRENT_XSHEET);
  populateRetakeShots();
  document.getElementById("editShotIndex").value = String(idx);
  fillRetakeFormFromShot(idx);
  // Jump live stage straight to the retaken shot!
  CURRENT_FRAME = CURRENT_XSHEET.shots[idx].start_frame;
  ACTIVE_SHOT_IDX = -1;
  PLAYING = true;
  const cacheMsg = d.audio_cache_hit ? "SQLite audio cache HIT (instant!)" : "re-voiced & lip-synced";
  logLine(`Shot #${idx + 1} updated (${cacheMsg}). Click 'Re-Export Full MP4' when finished editing.`);
  document.getElementById("btnReexport").style.display = "inline-block";
  const slot = document.getElementById("retakePreviewSlot");
  if (slot) {
    slot.innerHTML = d.preview_clip_url
      ? `<a href="${d.preview_clip_url}?t=${Date.now()}" target="_blank" class="pill ok" style="text-decoration:none">Open Shot Clip</a>`
      : "";
  }
}

async function reexportEditedMovie() {
  if (!CURRENT_MOVIE_ID) return;
  logLine("Re-exporting full MP4 with 2-minute chapter guardrail...");
  const reRes = await fetch(`/api/movies/${CURRENT_MOVIE_ID}/reexport`, { method: "POST" });
  if (!reRes.ok) {
    const errData = await reRes.json().catch(() => ({}));
    logLine("BUSY / ERROR: " + (errData.error || "Could not start re-export."));
    return;
  }
  const poll = setInterval(async () => {
    const mr = await fetch(`/api/movies/${CURRENT_MOVIE_ID}`);
    const m = await mr.json();
    document.getElementById("phaseBadge").textContent = m.phase;
    document.getElementById("progressFill").style.width = m.progress + "%";
    if (m.status === "completed" || m.status === "error") {
      clearInterval(poll);
      if (m.status === "completed") {
        logLine("Full MP4 re-export finished!");
        if (typeof renderDownloadLinks === "function") renderDownloadLinks(CURRENT_MOVIE_ID, m);
      } else {
        logLine("Re-export error: " + m.error_msg);
      }
    }
  }, 1000);
}
