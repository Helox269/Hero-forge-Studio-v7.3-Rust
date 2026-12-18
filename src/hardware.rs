//! Hardware Guard, Windows Job Objects (KILL_ON_JOB_CLOSE), Wake-Lock, and HP Victus Auto-Tuning (v7.3).

use serde::Serialize;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use sysinfo::{Disks, System};

#[derive(Debug, Clone, Serialize)]
pub struct HardwareReport {
    pub os_name: String,
    pub cpu_cores_logical: usize,
    pub recommended_threads: usize,
    pub total_ram_gb: f64,
    pub free_ram_gb: f64,
    pub ram_guard_ok: bool,
    pub free_disk_gb: f64,
    pub disk_guard_ok: bool,
    pub ac_plugged_in: Option<bool>,
    pub vulkan_device_index: usize,
    pub vulkan_device_name: String,
    pub has_vega_amf: bool,
    pub recommended_encoder_turbo: String,
    pub recommended_encoder_cinema: String,
    pub engines_present: HashMap<String, bool>,
    pub warnings: Vec<String>,
}

pub fn engines_dir() -> PathBuf {
    PathBuf::from("engines")
}

pub fn models_dir() -> PathBuf {
    PathBuf::from("models")
}

pub fn vault_dir() -> PathBuf {
    PathBuf::from("vault")
}

pub fn projects_dir() -> PathBuf {
    PathBuf::from("projects")
}

/// Create a std::process::Command that never flashes a console window on Windows.
pub fn hidden_command<S: AsRef<OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Cap at 8 threads on 12-thread Ryzen 5 5600H to prevent thermal throttling.
pub fn get_recommended_threads() -> usize {
    let logical = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    if logical >= 6 {
        (logical.saturating_sub(2)).clamp(2, 8)
    } else {
        logical.saturating_sub(1).max(1)
    }
}

pub fn get_free_ram_gb() -> f64 {
    let mut sys = System::new();
    sys.refresh_memory();
    let avail = sys.available_memory() as f64 / 1_073_741_824.0;
    (avail * 100.0).round() / 100.0
}

pub fn get_free_disk_gb(path: &Path) -> f64 {
    let _ = fs::create_dir_all(path);
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let abs_str = abs.to_string_lossy().to_lowercase();
    let abs_norm = abs_str.strip_prefix(r"\\?\").unwrap_or(&abs_str);

    let disks = Disks::new_with_refreshed_list();
    let mut best_match: Option<(usize, u64)> = None;
    for disk in disks.list() {
        let mp = disk.mount_point().to_string_lossy().to_lowercase();
        if abs_norm.starts_with(&mp) {
            let len = mp.len();
            if best_match.map(|(bl, _)| len > bl).unwrap_or(true) {
                best_match = Some((len, disk.available_space()));
            }
        }
    }
    let bytes = best_match
        .map(|(_, b)| b)
        .or_else(|| disks.list().first().map(|d| d.available_space()))
        .unwrap_or(0);
    let gb = bytes as f64 / 1_073_741_824.0;
    (gb * 100.0).round() / 100.0
}

pub fn is_port_open(host: &str, port: u16, timeout_ms: u64) -> bool {
    let addr_str = format!("{}:{}", host, port);
    if let Ok(addr) = addr_str.parse::<SocketAddr>() {
        TcpStream::connect_timeout(&addr, Duration::from_millis(timeout_ms)).is_ok()
    } else {
        false
    }
}

fn find_recursive(dir: &Path, target_lower: &str, depth: usize) -> Option<PathBuf> {
    if depth > 4 || !dir.is_dir() {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                let lower = name.to_lowercase();
                if lower == target_lower || lower == format!("{}.exe", target_lower) {
                    return Some(p);
                }
            }
        } else if p.is_dir() {
            if let Some(found) = find_recursive(&p, target_lower, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

/// Locate portable binary inside ./engines/ first, then system PATH.
pub fn find_binary(name: &str) -> Option<PathBuf> {
    let ed = engines_dir();
    let direct = [ed.join(name), ed.join(format!("{}.exe", name))];
    for c in direct {
        if c.is_file() {
            return Some(c);
        }
    }
    if ed.exists() {
        if let Some(found) = find_recursive(&ed, &name.to_lowercase(), 0) {
            return Some(found);
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        let sep = if cfg!(windows) { ';' } else { ':' };
        for dir in path_var.split(sep) {
            let p1 = Path::new(dir).join(name);
            if p1.is_file() {
                return Some(p1);
            }
            if cfg!(windows) {
                let p2 = Path::new(dir).join(format!("{}.exe", name));
                if p2.is_file() {
                    return Some(p2);
                }
            }
        }
    }
    None
}

static GPU_CACHE: OnceLock<(usize, String)> = OnceLock::new();

pub fn detect_vulkan_gpu() -> (usize, String) {
    GPU_CACHE
        .get_or_init(|| {
            #[cfg(windows)]
            {
                if let Ok(out) = hidden_command("powershell")
                    .args([
                        "-NoProfile",
                        "-Command",
                        "(Get-CimInstance Win32_VideoController).Name",
                    ])
                    .output()
                {
                    if out.status.success() {
                        let text = String::from_utf8_lossy(&out.stdout);
                        let gpus: Vec<String> = text
                            .lines()
                            .map(|l| l.trim().to_string())
                            .filter(|l| !l.is_empty())
                            .collect();
                        for (idx, g) in gpus.iter().enumerate() {
                            let up = g.to_uppercase();
                            if up.contains("6500") || up.contains("RX ") || up.contains("RTX") {
                                return (idx, g.clone());
                            }
                        }
                        if let Some(first) = gpus.first() {
                            return (0, first.clone());
                        }
                    }
                }
            }
            (0, "Auto-Vulkan GPU (0)".to_string())
        })
        .clone()
}

static AMF_CACHE: OnceLock<Mutex<Option<(PathBuf, bool)>>> = OnceLock::new();

pub fn detect_vega_amf(ffmpeg_path: Option<&Path>) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let Some(ff) = ffmpeg_path else {
        return false;
    };
    let cache = AMF_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((ref cached_path, val)) = *guard {
            if cached_path == ff {
                return val;
            }
        }
    }
    let detected = hidden_command(ff)
        .args(["-hide_banner", "-encoders"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).contains("h264_amf"))
        .unwrap_or(false);
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((ff.to_path_buf(), detected));
    }
    detected
}

pub fn get_hardware_report() -> HardwareReport {
    // Only refresh memory (fast & light vs System::new_all() which scans every OS process)
    let mut sys = System::new();
    sys.refresh_memory();

    let logical = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let rec_threads = get_recommended_threads();
    let total_ram_gb = ((sys.total_memory() as f64 / 1_073_741_824.0) * 100.0).round() / 100.0;
    let free_ram_gb = ((sys.available_memory() as f64 / 1_073_741_824.0) * 100.0).round() / 100.0;
    let free_disk_gb = get_free_disk_gb(Path::new("."));

    let ffmpeg_bin = find_binary("ffmpeg");
    let mut engines_present = HashMap::new();
    engines_present.insert(
        "koboldcpp".to_string(),
        find_binary("koboldcpp-nocuda").is_some(),
    );
    engines_present.insert("rhubarb".to_string(), find_binary("rhubarb").is_some());
    engines_present.insert(
        "realesrgan".to_string(),
        find_binary("realesrgan-ncnn-vulkan").is_some(),
    );
    engines_present.insert("ffmpeg".to_string(), ffmpeg_bin.is_some());

    let (vk_idx, vk_name) = detect_vulkan_gpu();
    let has_amf = detect_vega_amf(ffmpeg_bin.as_deref());

    let mut warnings = Vec::new();
    if free_ram_gb < 2.0 {
        warnings.push(format!(
            "Low free RAM ({:.2} GB). Close Chrome/Edge tabs before running heavy AI phases.",
            free_ram_gb
        ));
    }
    if free_disk_gb < 15.0 {
        warnings.push(format!(
            "Low disk space ({:.2} GB free). Keep at least 15 GB free for models & movie renders.",
            free_disk_gb
        ));
    }
    if !*engines_present.get("ffmpeg").unwrap_or(&false) {
        warnings.push(
            "ffmpeg not yet installed in ./engines/. Click 'Download 4 AI Engines' for MP4 export."
                .to_string(),
        );
    }

    let os_name = format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH);

    HardwareReport {
        os_name,
        cpu_cores_logical: logical,
        recommended_threads: rec_threads,
        total_ram_gb,
        free_ram_gb,
        ram_guard_ok: free_ram_gb >= 1.5,
        free_disk_gb,
        disk_guard_ok: free_disk_gb >= 5.0,
        ac_plugged_in: Some(true),
        vulkan_device_index: vk_idx,
        vulkan_device_name: vk_name,
        has_vega_amf: has_amf,
        recommended_encoder_turbo: if has_amf {
            "h264_amf".to_string()
        } else {
            "libx264".to_string()
        },
        recommended_encoder_cinema: "libx264".to_string(),
        engines_present,
        warnings,
    }
}

/// Atomic file write via .tmp -> rename so crashes never corrupt assets.
pub fn atomic_write_bytes(target: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let tmp = PathBuf::from(format!("{}.tmp", target.display()));
    fs::write(&tmp, data)?;
    if target.exists() {
        let _ = fs::remove_file(target);
    }
    fs::rename(&tmp, target)?;
    Ok(())
}

pub fn atomic_write_json<T: Serialize>(target: &Path, obj: &T) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(obj)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    atomic_write_bytes(target, &bytes)
}

/// RAII Guard to prevent Windows sleep during long renders.
pub struct WakeLockGuard;

impl WakeLockGuard {
    pub fn acquire() -> Self {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Power::{
                SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
            };
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        }
        Self
    }
}

impl Drop for WakeLockGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS};
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}

/// Wraps a child process in a Windows Job Object (KILL_ON_JOB_CLOSE) to prevent VRAM zombie leaks.
pub struct ManagedSubprocess {
    pub child: Option<Child>,
    #[cfg(windows)]
    job_handle: isize,
}

impl ManagedSubprocess {
    /// Spawns a managed subprocess. Uses Stdio::null() for stdout and optionally stderr
    /// to prevent Windows 4KB pipe-buffer deadlocks on verbose children (KoboldCpp / FFmpeg).
    pub fn spawn(
        program: &Path,
        args: &[String],
        cwd: Option<&Path>,
        pipe_stdin: bool,
        capture_stderr: bool,
    ) -> std::io::Result<Self> {
        let mut cmd = hidden_command(program);
        cmd.args(args)
            .stdout(Stdio::null())
            .stderr(if capture_stderr {
                Stdio::piped()
            } else {
                Stdio::null()
            });
        if pipe_stdin {
            cmd.stdin(Stdio::piped());
        } else {
            cmd.stdin(Stdio::null());
        }
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }

        let child = cmd.spawn()?;

        #[cfg(windows)]
        let job_handle = Self::assign_job_object(&child);

        Ok(Self {
            child: Some(child),
            #[cfg(windows)]
            job_handle,
        })
    }

    #[cfg(windows)]
    fn assign_job_object(child: &Child) -> isize {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job == 0 {
                return 0;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const std::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            let proc_handle = child.as_raw_handle() as isize;
            AssignProcessToJobObject(job, proc_handle);
            job
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        #[cfg(windows)]
        if self.job_handle != 0 {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.job_handle);
            }
            self.job_handle = 0;
        }
    }
}

impl Drop for ManagedSubprocess {
    fn drop(&mut self) {
        self.stop();
    }
}
