# HeroForge Studio v7.3 — Native Rust Edition (HP Victus 15 Tuned)

Complete 100% native Rust build of HeroForge Studio — zero Python runtime, zero PyTorch, single native `.exe`, built & audited for **HP Victus 15 (Ryzen 5 5600H + RX 6500M 4 GB + 8 GB RAM)**.

## Quick Start (Windows 11)
### Option A — Build Locally
1. Install Rust once from https://rustup.rs/
2. Double-click **`build.bat`** (compiles `heroforge-studio.exe` once and launches automatically).
3. Future launches: double-click **`HeroForge-Rust.bat`** for instant startup.

### Option B — Build `.exe` in the Cloud via GitHub Actions (Zero Local Install)
1. Push this folder to a GitHub repository.
2. Open the **Actions** tab → **Build HeroForge Studio Rust (Windows)** → download `HeroForge-Studio-v7.3-Rust-Win64.zip`.
3. Extract and double-click **`HeroForge-Rust.bat`**.

## What Was Fixed in v7.3 (Full 14-Point Audit)
1. **Fixed MP4 Export Path Bug:** Resolved `ffmpeg` to an absolute path and passed relative filenames inside `project_dir` so FFmpeg never doubles paths.
2. **UTF-8 Safe Captions:** Character-based truncation prevents panics on em-dashes (`—`) and Hindi/Devanagari dialogue.
3. **Fixed `build.bat` Syntax:** Removed unescaped parentheses inside the Windows `if errorlevel 1 (...)` block.
4. **Eliminated Windows 4 KB Pipe Deadlocks:** `KoboldPhaseRunner` uses `Stdio::null()` and FFmpeg `pipe_chapter_mkv` drains `stderr` concurrently on a background thread.
5. **Magic-Byte Image Decoding:** Uploaded JPEG/WebP hero art decodes reliably even when saved as `apose_source.png`.
6. **Raised Upload Limit to 25 MB:** High-resolution hero PNGs no longer hit Axum's 2 MB default limit.
7. **Reliable Large Model Downloads:** Switched from a 10-minute total timeout to a 30s connect timeout, and dropped `ZipArchive` handles before deleting temp ZIPs on Windows.
8. **Cached Articulated Rig Limbs:** Limb PNGs are decoded once per render into a `HashMap` cache instead of re-reading from disk on every frame.
9. **Transparent PNG Preservation:** Auto-rigger keeps existing alpha channels intact instead of erasing dark armor and black comic ink outlines.
10. **Streaming MP4 Downloads:** Uses `tokio_util::io::ReaderStream` + `Body::from_stream` so long videos never spike RAM during download.
11. **Zero Console Flashes & Fast Polling:** All Windows helper commands use `CREATE_NO_WINDOW`; GPU/AMF detection is cached; `System::new()` refreshes memory only; `atomic_write_bytes` handles bare filenames safely.
12. **Eliminated Double-Click Races:** Download state locks synchronously before spawning threads, and an `AtomicBool` render lock prevents two concurrent renders on 8 GB RAM.
13. **Per-Hero Voice Seeds & Streaming WAV:** Unique `vault/{hero_id}_voice.wav` files (only passed when Qwen3-TTS is active, keeping Kokoro presets intact) + clamped streaming WAV data chunks.
14. **Edge-Case Hardening:** Empty-hero fallback in `director.rs`, early crash detection in `KoboldPhaseRunner::wait_ready`, v7.0 SQLite `ALTER TABLE` migration, and retake backdrop sync + error state handling.
