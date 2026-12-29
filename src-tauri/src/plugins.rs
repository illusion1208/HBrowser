//! Automation Hub: discovers HBrowser plugins & local AI skill scripts,
//! imports .zip/folder plugins, creates starter templates, runs actions with
//! live streaming logs, and fires scheduled runs in the background.

use anyhow::{bail, Context, Result};
use chrono::{Datelike, Local, NaiveTime, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;

const STATE_FILE_NAME: &str = "automation_plugins_state.json";
const MAX_HISTORY_RUNS: usize = 40;
const MAX_LOG_LINES_PER_RUN: usize = 600;
const MAX_DOC_BYTES: u64 = 512 * 1024;
const MAX_IMPORT_BYTES: u64 = 50 * 1024 * 1024;
const SCHEDULER_TICK_SECS: u64 = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginArgSpec {
    pub name: String,
    #[serde(default)]
    pub flag: String,
    pub label: String,
    #[serde(default = "default_arg_kind")]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub default_value: String,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub help: String,
}

fn default_arg_kind() -> String {
    "text".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginActionSpec {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub subcommand: Option<String>,
    #[serde(default)]
    pub uses_profile: bool,
    #[serde(default)]
    pub profile_flag: Option<String>,
    #[serde(default)]
    pub args: Vec<PluginArgSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_version")]
    pub version: String,
    pub source: String,
    pub category: String,
    pub root_dir: String,
    pub entry_path: String,
    pub runtime: String,
    pub has_doc: bool,
    pub readonly: bool,
    #[serde(default)]
    pub actions: Vec<PluginActionSpec>,
}

fn default_version() -> String {
    "1.0.0".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginRunRequest {
    pub plugin_id: String,
    pub action_id: String,
    #[serde(default)]
    pub profile_ids: Vec<String>,
    #[serde(default)]
    pub args: HashMap<String, String>,
    #[serde(default)]
    pub extra_args: String,
    #[serde(default)]
    pub ensure_cdp: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginLogLine {
    pub ts_ms: u64,
    pub stream: String,
    pub line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginRunRecord {
    pub run_id: String,
    pub plugin_id: String,
    pub plugin_name: String,
    pub action_id: String,
    pub action_label: String,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub profile_name: Option<String>,
    pub status: String,
    pub started_at_ms: u64,
    #[serde(default)]
    pub finished_at_ms: Option<u64>,
    #[serde(default)]
    pub exit_code: Option<i32>,
    pub trigger: String,
    #[serde(default)]
    pub schedule_id: Option<String>,
    #[serde(default)]
    pub logs: Vec<PluginLogLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginSchedule {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub plugin_id: String,
    pub action_id: String,
    #[serde(default)]
    pub profile_ids: Vec<String>,
    #[serde(default)]
    pub args: HashMap<String, String>,
    #[serde(default)]
    pub extra_args: String,
    #[serde(default)]
    pub ensure_cdp: bool,
    #[serde(default = "default_schedule_kind")]
    pub kind: String,
    #[serde(default)]
    pub interval_minutes: Option<u64>,
    #[serde(default)]
    pub daily_time: Option<String>,
    #[serde(default)]
    pub last_run_at_ms: Option<u64>,
    #[serde(default)]
    pub last_status: Option<String>,
    #[serde(default)]
    pub next_run_at_ms: Option<u64>,
}

fn default_true() -> bool {
    true
}

fn default_schedule_kind() -> String {
    "daily".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PluginManifestFile {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    runtime: String,
    #[serde(default)]
    entry: String,
    #[serde(default)]
    actions: Vec<PluginActionSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PluginsState {
    #[serde(default)]
    schedules: Vec<PluginSchedule>,
    #[serde(default)]
    history: Vec<PluginRunRecord>,
}

#[derive(Debug, Clone, Serialize)]
struct PluginLogEvent {
    run_id: String,
    plugin_id: String,
    entry: PluginLogLine,
}

#[derive(Debug, Clone, Serialize)]
struct PluginStatusEvent {
    record: PluginRunRecord,
}

static STATE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static ACTIVE_RUNS: OnceLock<Mutex<HashMap<String, PluginRunRecord>>> = OnceLock::new();
static CANCEL_TXS: OnceLock<Mutex<HashMap<String, oneshot::Sender<()>>>> = OnceLock::new();
static ACTIVE_SCHEDULES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
static SCHEDULER_STARTED: OnceLock<std::sync::atomic::AtomicBool> = OnceLock::new();

fn state_lock() -> &'static Mutex<()> {
    STATE_LOCK.get_or_init(|| Mutex::new(()))
}

fn active_runs() -> &'static Mutex<HashMap<String, PluginRunRecord>> {
    ACTIVE_RUNS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cancel_txs() -> &'static Mutex<HashMap<String, oneshot::Sender<()>>> {
    CANCEL_TXS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn active_schedules() -> &'static Mutex<HashSet<String>> {
    ACTIVE_SCHEDULES.get_or_init(|| Mutex::new(HashSet::new()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn plugins_dir() -> Result<PathBuf> {
    let dir = crate::store::config_root()?.join("plugins");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn state_path() -> Result<PathBuf> {
    Ok(crate::store::config_root()?.join(STATE_FILE_NAME))
}

fn skills_dir() -> Option<PathBuf> {
    let p = dirs::home_dir()?.join(".gemini").join("config").join("skills");
    p.is_dir().then_some(p)
}

fn load_state() -> PluginsState {
    let _g = state_lock().lock().unwrap_or_else(|e| e.into_inner());
    let Ok(path) = state_path() else {
        return PluginsState::default();
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        return PluginsState::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_state_locked(state: &PluginsState) -> Result<()> {
    let path = state_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(state)?;
    fs::write(&tmp, body)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

fn mutate_state<F, R>(f: F) -> Result<R>
where
    F: FnOnce(&mut PluginsState) -> Result<R>,
{
    let _g = state_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = state_path()?;
    let mut state: PluginsState = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let out = f(&mut state)?;
    save_state_locked(&state)?;
    Ok(out)
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        let low = ch.to_ascii_lowercase();
        if low.is_ascii_alphanumeric() {
            out.push(low);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        format!("plugin-{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
    } else {
        trimmed
    }
}

fn runtime_from_ext(path: &Path) -> String {
    match path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "py" => "python".to_string(),
        "js" | "mjs" | "cjs" => "node".to_string(),
        "ps1" | "sh" | "bat" | "cmd" => "shell".to_string(),
        _ => "python".to_string(),
    }
}

fn parse_frontmatter(md: &str) -> (Option<String>, Option<String>) {
    let trimmed = md.trim_start_matches('\u{feff}');
    let Some(rest) = trimmed.strip_prefix("---") else {
        return (None, None);
    };
    let rest = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')).unwrap_or(rest);
    let end = rest
        .find("\n---")
        .or_else(|| rest.find("\r\n---"));
    let Some(end_idx) = end else {
        return (None, None);
    };
    let block = &rest[..end_idx];
    let mut name = None;
    let mut desc = None;
    for line in block.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("name:") {
            let v = v.trim().trim_matches('"').trim_matches('\'');
            if !v.is_empty() {
                name = Some(v.to_string());
            }
        } else if let Some(v) = line.strip_prefix("description:") {
            let v = v.trim().trim_matches('"').trim_matches('\'');
            if !v.is_empty() {
                desc = Some(v.to_string());
            }
        }
    }
    (name, desc)
}

fn doc_path_of(root: &Path) -> Option<PathBuf> {
    for name in ["SKILL.md", "README.md", "readme.md"] {
        let p = root.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn first_script_entry(root: &Path) -> Option<PathBuf> {
    let candidates_dirs = [root.join("scripts"), root.to_path_buf()];
    for d in candidates_dirs {
        if !d.is_dir() {
            continue;
        }
        let Ok(rd) = fs::read_dir(&d) else { continue };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && matches!(
                        p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),
                        "py" | "js" | "mjs" | "cjs" | "ps1" | "sh"
                    )
            })
            .collect();
        files.sort();
        if let Some(first) = files.into_iter().next() {
            return Some(first);
        }
    }
    None
}

fn arg_text(name: &str, flag: &str, label: &str, required: bool, placeholder: &str, help: &str) -> PluginArgSpec {
    PluginArgSpec {
        name: name.to_string(),
        flag: flag.to_string(),
        label: label.to_string(),
        kind: "text".to_string(),
        required,
        default_value: String::new(),
        placeholder: placeholder.to_string(),
        options: Vec::new(),
        help: help.to_string(),
    }
}

fn arg_textarea(name: &str, flag: &str, label: &str, required: bool, placeholder: &str) -> PluginArgSpec {
    PluginArgSpec {
        name: name.to_string(),
        flag: flag.to_string(),
        label: label.to_string(),
        kind: "textarea".to_string(),
        required,
        default_value: String::new(),
        placeholder: placeholder.to_string(),
        options: Vec::new(),
        help: String::new(),
    }
}

fn arg_file(name: &str, flag: &str, label: &str, required: bool, placeholder: &str) -> PluginArgSpec {
    PluginArgSpec {
        name: name.to_string(),
        flag: flag.to_string(),
        label: label.to_string(),
        kind: "file".to_string(),
        required,
        default_value: String::new(),
        placeholder: placeholder.to_string(),
        options: Vec::new(),
        help: String::new(),
    }
}

fn arg_bool(name: &str, flag: &str, label: &str, default_on: bool, help: &str) -> PluginArgSpec {
    PluginArgSpec {
        name: name.to_string(),
        flag: flag.to_string(),
        label: label.to_string(),
        kind: "boolean".to_string(),
        required: false,
        default_value: if default_on { "true".to_string() } else { "false".to_string() },
        placeholder: String::new(),
        options: Vec::new(),
        help: help.to_string(),
    }
}

fn arg_select(name: &str, flag: &str, label: &str, options: &[&str], default_val: &str) -> PluginArgSpec {
    PluginArgSpec {
        name: name.to_string(),
        flag: flag.to_string(),
        label: label.to_string(),
        kind: "select".to_string(),
        required: false,
        default_value: default_val.to_string(),
        placeholder: String::new(),
        options: options.iter().map(|s| (*s).to_string()).collect(),
        help: String::new(),
    }
}

fn arg_number(name: &str, flag: &str, label: &str, default_val: &str, help: &str) -> PluginArgSpec {
    PluginArgSpec {
        name: name.to_string(),
        flag: flag.to_string(),
        label: label.to_string(),
        kind: "number".to_string(),
        required: false,
        default_value: default_val.to_string(),
        placeholder: String::new(),
        options: Vec::new(),
        help: help.to_string(),
    }
}

fn preset_for_skill(id: &str, root: &Path) -> Option<(&'static str, &'static str, &'static str, PathBuf, Vec<PluginActionSpec>)> {
    let (name, category, rel_entry, actions) = match id {
        "tiktok-shardx-scheduler" => (
            "TikTok Scheduler",
            "scheduler",
            "scripts/tiktok_shardx.py",
            vec![
                PluginActionSpec {
                    id: "inspect".into(),
                    label: "Kiểm tra TikTok Studio".into(),
                    description: "Mở trang upload TikTok Studio, chụp ảnh và kiểm tra selector.".into(),
                    subcommand: Some("inspect".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_bool("restart_if_no_cdp", "--restart-if-no-cdp", "Khởi động lại nếu thiếu CDP", false, ""),
                        arg_text("out", "--out", "File ảnh đầu ra", false, "tiktok_inspect.png", ""),
                    ],
                },
                PluginActionSpec {
                    id: "upload".into(),
                    label: "Đăng / Lên lịch video TikTok".into(),
                    description: "Upload 1 video lên TikTok Studio (hỗ trợ gắn nhạc, lưu nháp hoặc hẹn giờ).".into(),
                    subcommand: Some("upload".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_file("video", "--video", "File video", true, r"D:\videos\clip.mp4"),
                        arg_textarea("caption", "--caption", "Caption", true, "Nội dung bài đăng #hashtag"),
                        arg_text("schedule", "--schedule", "Lịch đăng", false, "2026-12-30 18:00", "Định dạng YYYY-MM-DD HH:MM (cách hiện tại 15 phút – 10 ngày, bội số 5 phút)."),
                        arg_text("sound", "--sound", "Tìm nhạc nền", false, "GTA 6 Vice City", ""),
                        arg_text("sound_match", "--sound-match", "Khớp tên bài nhạc", false, "", ""),
                        arg_number("sound_db", "--sound-db", "Âm lượng nhạc (dB)", "-18.0", "Từ -60 đến 20 (mặc định -18 dB)."),
                        arg_bool("draft", "--draft", "Lưu nháp (Draft)", false, "Chỉ lưu bản nháp, không đăng công khai."),
                    ],
                },
                PluginActionSpec {
                    id: "profiles".into(),
                    label: "Liệt kê profile & CDP".into(),
                    description: "Xem danh sách profile HBrowser và trạng thái cổng CDP.".into(),
                    subcommand: Some("profiles".into()),
                    uses_profile: false,
                    profile_flag: None,
                    args: Vec::new(),
                },
            ],
        ),
        "youtube-shardx-scheduler" => (
            "YouTube Shorts Scheduler",
            "scheduler",
            "scripts/youtube_shardx.py",
            vec![
                PluginActionSpec {
                    id: "inspect".into(),
                    label: "Kiểm tra YouTube Studio".into(),
                    description: "Mở dashboard Shorts trên YouTube Studio qua CDP.".into(),
                    subcommand: Some("inspect".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_text("channel_id", "--channel-id", "Channel ID", false, "UC...", "Để trống nếu dùng mặc định trong config.local.json."),
                        arg_bool("restart_if_no_cdp", "--restart-if-no-cdp", "Khởi động lại nếu thiếu CDP", false, ""),
                        arg_text("out", "--out", "File ảnh đầu ra", false, "yt_inspect.png", ""),
                    ],
                },
                PluginActionSpec {
                    id: "upload".into(),
                    label: "Đăng / Lên lịch YouTube Short".into(),
                    description: "Upload và đặt lịch hoặc đăng ngay 1 YouTube Short.".into(),
                    subcommand: Some("upload".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_file("video", "--video", "File video", true, r"D:\videos\short.mp4"),
                        arg_text("title", "--title", "Tiêu đề", true, "Tiêu đề video Shorts", ""),
                        arg_textarea("description", "--description", "Mô tả", false, "Mô tả & hashtag..."),
                        arg_text("schedule", "--schedule", "Lịch đăng", false, "2026-12-30 19:00", "Định dạng YYYY-MM-DD HH:MM (cách ít nhất 15 phút)."),
                        arg_select("visibility", "--visibility", "Chế độ hiển thị", &["public", "unlisted", "private"], "public"),
                        arg_text("channel_id", "--channel-id", "Channel ID", false, "", ""),
                    ],
                },
                PluginActionSpec {
                    id: "profiles".into(),
                    label: "Liệt kê profile & CDP".into(),
                    description: "Xem danh sách profile HBrowser và trạng thái CDP.".into(),
                    subcommand: Some("profiles".into()),
                    uses_profile: false,
                    profile_flag: None,
                    args: Vec::new(),
                },
            ],
        ),
        "facebook-shardx-scheduler" => (
            "Facebook Reels Scheduler",
            "scheduler",
            "scripts/facebook_shardx.py",
            vec![
                PluginActionSpec {
                    id: "inspect".into(),
                    label: "Kiểm tra Meta Business Suite".into(),
                    description: "Xem các Facebook Page Reels đang hẹn lịch.".into(),
                    subcommand: Some("inspect".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_text("page_name", "--page-name", "Tên Page", false, "", ""),
                        arg_text("page_id", "--page-id", "Page ID", false, "", ""),
                        arg_bool("restart_if_no_cdp", "--restart-if-no-cdp", "Khởi động lại nếu thiếu CDP", false, ""),
                        arg_text("out", "--out", "File ảnh đầu ra", false, "fb_mbs_inspect.png", ""),
                    ],
                },
                PluginActionSpec {
                    id: "upload".into(),
                    label: "Đăng / Lên lịch Facebook Reel".into(),
                    description: "Upload 1 Reel lên Facebook Page qua Meta Business Suite.".into(),
                    subcommand: Some("upload".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_file("video", "--video", "File video", true, r"D:\videos\reel.mp4"),
                        arg_textarea("caption", "--caption", "Caption", true, "Nội dung Facebook Reel..."),
                        arg_text("schedule", "--schedule", "Lịch đăng", false, "2026-12-30 20:00", "Định dạng YYYY-MM-DD HH:MM (cách 20 phút – 29 ngày)."),
                        arg_text("page_name", "--page-name", "Tên Page", false, "", ""),
                        arg_text("page_id", "--page-id", "Page ID", false, "", ""),
                    ],
                },
                PluginActionSpec {
                    id: "profiles".into(),
                    label: "Liệt kê profile & CDP".into(),
                    description: "Xem danh sách profile HBrowser và trạng thái CDP.".into(),
                    subcommand: Some("profiles".into()),
                    uses_profile: false,
                    profile_flag: None,
                    args: Vec::new(),
                },
            ],
        ),
        "instagram-shardx-scheduler" => (
            "Instagram Reels Scheduler",
            "scheduler",
            "scripts/instagram_shardx.py",
            vec![
                PluginActionSpec {
                    id: "inspect".into(),
                    label: "Kiểm tra Instagram Reels".into(),
                    description: "Kiểm tra lịch đăng Instagram Reels trên Meta Business Suite.".into(),
                    subcommand: Some("inspect".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_text("ig_handle", "--ig-handle", "Instagram Handle", false, "@channel", ""),
                        arg_text("page_id", "--page-id", "Page ID", false, "", ""),
                        arg_bool("restart_if_no_cdp", "--restart-if-no-cdp", "Khởi động lại nếu thiếu CDP", false, ""),
                        arg_text("out", "--out", "File ảnh đầu ra", false, "ig_mbs_inspect.png", ""),
                    ],
                },
                PluginActionSpec {
                    id: "upload".into(),
                    label: "Đăng / Lên lịch Instagram Reel".into(),
                    description: "Upload 1 Instagram Reel qua Meta Business Suite.".into(),
                    subcommand: Some("upload".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_file("video", "--video", "File video", true, r"D:\videos\ig_reel.mp4"),
                        arg_textarea("caption", "--caption", "Caption", true, "Nội dung Instagram Reel..."),
                        arg_text("ig_handle", "--ig-handle", "Instagram Handle", false, "@channel", ""),
                        arg_text("page_name", "--page-name", "Tên Page liên kết", false, "", ""),
                        arg_text("page_id", "--page-id", "Page ID", false, "", ""),
                    ],
                },
                PluginActionSpec {
                    id: "profiles".into(),
                    label: "Liệt kê profile & CDP".into(),
                    description: "Xem danh sách profile HBrowser và trạng thái CDP.".into(),
                    subcommand: Some("profiles".into()),
                    uses_profile: false,
                    profile_flag: None,
                    args: Vec::new(),
                },
            ],
        ),
        "threads-shardx-scheduler" => (
            "Threads Scheduler",
            "scheduler",
            "scripts/threads_shardx.py",
            vec![
                PluginActionSpec {
                    id: "inspect".into(),
                    label: "Kiểm tra bài hẹn lịch Threads".into(),
                    description: "Mở threads.com và kiểm tra các bài video đang hẹn lịch.".into(),
                    subcommand: Some("inspect".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_text("handle", "--handle", "Threads Handle", false, "@channel", ""),
                        arg_bool("restart_if_no_cdp", "--restart-if-no-cdp", "Khởi động lại nếu thiếu CDP", false, ""),
                        arg_text("out", "--out", "File ảnh đầu ra", false, "th_inspect.png", ""),
                    ],
                },
                PluginActionSpec {
                    id: "upload".into(),
                    label: "Đăng / Lên lịch bài Threads".into(),
                    description: "Upload 1 bài video lên Threads (hẹn lịch hoặc đăng ngay).".into(),
                    subcommand: Some("upload".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_file("video", "--video", "File video", true, r"D:\videos\thread.mp4"),
                        arg_textarea("caption", "--caption", "Caption", true, "Nội dung bài Threads..."),
                        arg_select("mode", "--mode", "Chế độ", &["schedule", "now"], "schedule"),
                        arg_text("schedule", "--schedule", "Lịch đăng", false, "2026-12-30 21:00", "Dùng khi chế độ là schedule."),
                        arg_bool("submit", "--submit", "Bấm gửi thật (Submit)", false, "Tắt nếu chỉ muốn điền sẵn để xem trước."),
                        arg_text("handle", "--handle", "Threads Handle", false, "@channel", ""),
                    ],
                },
                PluginActionSpec {
                    id: "profiles".into(),
                    label: "Liệt kê profile & CDP".into(),
                    description: "Xem danh sách profile HBrowser và trạng thái CDP.".into(),
                    subcommand: Some("profiles".into()),
                    uses_profile: false,
                    profile_flag: None,
                    args: Vec::new(),
                },
            ],
        ),
        "flow-hbrowser" => (
            "Google Flow (HBrowser)",
            "flow",
            "scripts/flow_hbrowser.py",
            vec![
                PluginActionSpec {
                    id: "status".into(),
                    label: "Kiểm tra session & credits Flow".into(),
                    description: "Kiểm tra đăng nhập, gói cước và credit Google Flow trên profile.".into(),
                    subcommand: Some("status".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_bool("all_flow", "--all-flow", "Quét tất cả Profile Flow 1/2/3", false, ""),
                        arg_bool("restart_if_no_cdp", "--restart-if-no-cdp", "Khởi động lại nếu thiếu CDP", false, ""),
                        arg_bool("keep_open", "--keep-open", "Giữ trình duyệt mở sau khi xong", true, ""),
                    ],
                },
                PluginActionSpec {
                    id: "upload".into(),
                    label: "Upload ảnh tham chiếu lên Flow".into(),
                    description: "Tải ảnh Ingredient lên một project Google Flow.".into(),
                    subcommand: Some("upload".into()),
                    uses_profile: true,
                    profile_flag: Some("--profile".into()),
                    args: vec![
                        arg_text("project", "--project", "Tên / ID Project Flow", true, "My Project", ""),
                        arg_file("file", "--file", "File ảnh tham chiếu", true, r"D:\assets\ref.png"),
                        arg_bool("no_create", "--no-create", "Không tự tạo project mới", false, ""),
                        arg_bool("keep_open", "--keep-open", "Giữ trình duyệt mở sau khi xong", true, ""),
                    ],
                },
                PluginActionSpec {
                    id: "profiles".into(),
                    label: "Liệt kê profile Flow".into(),
                    description: "Xem các profile HBrowser và trạng thái CDP.".into(),
                    subcommand: Some("profiles".into()),
                    uses_profile: false,
                    profile_flag: None,
                    args: vec![
                        arg_bool("flow_only", "--flow-only", "Chỉ hiện Profile Flow", true, ""),
                    ],
                },
            ],
        ),
        _ => return None,
    };
    let entry = root.join(rel_entry);
    if !entry.is_file() {
        return None;
    }
    Some((name, category, rel_entry, entry, actions))
}

fn load_manifest_plugin(dir: &Path, source: &str, readonly: bool, default_category: &str) -> Option<PluginInfo> {
    let manifest_file = ["manifest.json", "hbrowser-plugin.json"]
        .into_iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file());
    let dir_id = dir.file_name()?.to_string_lossy().into_owned();
    let doc = doc_path_of(dir);

    if let Some(mpath) = manifest_file {
        let raw = fs::read_to_string(&mpath).ok()?;
        let m: PluginManifestFile = serde_json::from_str(&raw).ok()?;
        let entry_path = if !m.entry.trim().is_empty() {
            dir.join(m.entry.trim())
        } else {
            first_script_entry(dir)?
        };
        if !entry_path.is_file() {
            return None;
        }
        let id = if m.id.trim().is_empty() { dir_id.clone() } else { slugify(&m.id) };
        let name = if m.name.trim().is_empty() { dir_id } else { m.name.trim().to_string() };
        let runtime = if m.runtime.trim().is_empty() {
            runtime_from_ext(&entry_path)
        } else {
            m.runtime.trim().to_ascii_lowercase()
        };
        let category = if m.category.trim().is_empty() {
            default_category.to_string()
        } else {
            m.category.trim().to_ascii_lowercase()
        };
        let actions = if m.actions.is_empty() {
            vec![PluginActionSpec {
                id: "run".into(),
                label: "Chạy script".into(),
                description: "Thực thi entrypoint mặc định của plugin.".into(),
                subcommand: None,
                uses_profile: true,
                profile_flag: Some("--profile".into()),
                args: Vec::new(),
            }]
        } else {
            m.actions
        };
        return Some(PluginInfo {
            id,
            name,
            description: m.description,
            version: if m.version.trim().is_empty() { default_version() } else { m.version },
            source: source.to_string(),
            category,
            root_dir: dir.to_string_lossy().into_owned(),
            entry_path: entry_path.to_string_lossy().into_owned(),
            runtime,
            has_doc: doc.is_some(),
            readonly,
            actions,
        });
    }

    let entry_path = first_script_entry(dir)?;
    let (fm_name, fm_desc) = doc
        .as_ref()
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| parse_frontmatter(&s))
        .unwrap_or((None, None));
    Some(PluginInfo {
        id: slugify(&dir_id),
        name: fm_name.unwrap_or_else(|| dir_id.clone()),
        description: fm_desc.unwrap_or_else(|| format!("Script tự động ({})", entry_path.file_name().unwrap_or_default().to_string_lossy())),
        version: default_version(),
        source: source.to_string(),
        category: default_category.to_string(),
        root_dir: dir.to_string_lossy().into_owned(),
        entry_path: entry_path.to_string_lossy().into_owned(),
        runtime: runtime_from_ext(&entry_path),
        has_doc: doc.is_some(),
        readonly,
        actions: vec![PluginActionSpec {
            id: "run".into(),
            label: "Chạy script".into(),
            description: "Chạy file script với tham số tùy chọn.".into(),
            subcommand: None,
            uses_profile: true,
            profile_flag: Some("--profile".into()),
            args: Vec::new(),
        }],
    })
}

fn discover_plugins() -> Vec<PluginInfo> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    if let Ok(pdir) = plugins_dir() {
        if let Ok(rd) = fs::read_dir(&pdir) {
            let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            dirs.sort();
            for d in dirs {
                if let Some(info) = load_manifest_plugin(&d, "plugin", false, "custom") {
                    if seen.insert(info.id.clone()) {
                        out.push(info);
                    }
                }
            }
        }
    }

    if let Some(sdir) = skills_dir() {
        if let Ok(rd) = fs::read_dir(&sdir) {
            let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            dirs.sort();
            for d in dirs {
                let Some(dir_name) = d.file_name().and_then(|s| s.to_str()) else { continue };
                if seen.contains(dir_name) {
                    continue;
                }
                if d.join("hbrowser-plugin.json").is_file() {
                    if let Some(info) = load_manifest_plugin(&d, "skill", true, "custom") {
                        if seen.insert(info.id.clone()) {
                            out.push(info);
                        }
                    }
                    continue;
                }
                if let Some((preset_name, category, _rel, entry, actions)) = preset_for_skill(dir_name, &d) {
                    let doc = doc_path_of(&d);
                    let (_fm_name, fm_desc) = doc
                        .as_ref()
                        .and_then(|p| fs::read_to_string(p).ok())
                        .map(|s| parse_frontmatter(&s))
                        .unwrap_or((None, None));
                    if seen.insert(dir_name.to_string()) {
                        out.push(PluginInfo {
                            id: dir_name.to_string(),
                            name: preset_name.to_string(),
                            description: fm_desc.unwrap_or_default(),
                            version: default_version(),
                            source: "skill".to_string(),
                            category: category.to_string(),
                            root_dir: d.to_string_lossy().into_owned(),
                            entry_path: entry.to_string_lossy().into_owned(),
                            runtime: runtime_from_ext(&entry),
                            has_doc: doc.is_some(),
                            readonly: true,
                            actions,
                        });
                    }
                    continue;
                }
                // Generic discovery for other skills mentioning HBrowser / ShardBrowser / 40326 with scripts/*.py.
                let doc = doc_path_of(&d);
                let mentions_hbrowser = doc
                    .as_ref()
                    .and_then(|p| fs::read_to_string(p).ok())
                    .is_some_and(|s| {
                        let low = s.to_ascii_lowercase();
                        low.contains("hbrowser") || low.contains("shardbrowser") || low.contains("40326")
                    });
                if mentions_hbrowser {
                    if let Some(info) = load_manifest_plugin(&d, "skill", true, "custom") {
                        if seen.insert(info.id.clone()) {
                            out.push(info);
                        }
                    }
                }
            }
        }
    }

    out.sort_by(|a, b| {
        let ord = |p: &PluginInfo| match p.category.as_str() {
            "scheduler" => 0,
            "flow" => 1,
            _ => 2,
        };
        ord(a).cmp(&ord(b)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

fn find_plugin(plugin_id: &str) -> Result<PluginInfo> {
    discover_plugins()
        .into_iter()
        .find(|p| p.id == plugin_id)
        .ok_or_else(|| anyhow::anyhow!("Không tìm thấy plugin/skill '{plugin_id}'."))
}

fn copy_dir_recursive(src: &Path, dst: &Path, budget: &mut u64) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == "__pycache__" || name == ".git" || name == "node_modules" {
            continue;
        }
        let sp = entry.path();
        let dp = dst.join(&name);
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            copy_dir_recursive(&sp, &dp, budget)?;
        } else if ft.is_file() {
            let sz = entry.metadata()?.len();
            if sz > *budget {
                bail!("Plugin vượt quá giới hạn dung lượng 50 MB.");
            }
            *budget -= sz;
            fs::copy(&sp, &dp)?;
        }
    }
    Ok(())
}

fn unpack_zip_safe(zip_path: &Path, dst: &Path) -> Result<()> {
    let file = fs::File::open(zip_path).with_context(|| format!("Không mở được file {}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file).context("File zip không hợp lệ.")?;
    fs::create_dir_all(dst)?;
    let mut total: u64 = 0;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            bail!("File zip chứa đường dẫn không an toàn.");
        };
        if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            bail!("File zip chứa đường dẫn thoát khỏi thư mục đích.");
        }
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                continue;
            }
        }
        let out = dst.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out_file = fs::File::create(&out)?;
            let mut limited = (&mut entry).take(MAX_IMPORT_BYTES.saturating_sub(total) + 1);
            let copied = std::io::copy(&mut limited, &mut out_file)?;
            total = total.saturating_add(copied);
            if total > MAX_IMPORT_BYTES {
                bail!("Plugin giải nén vượt quá giới hạn 50 MB.");
            }
        }
    }
    Ok(())
}

fn flatten_single_subdir(dir: &Path) -> Result<PathBuf> {
    let entries: Vec<PathBuf> = fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .collect();
    if entries.len() == 1 && entries[0].is_dir() {
        return Ok(entries[0].clone());
    }
    Ok(dir.to_path_buf())
}

fn ensure_manifest_in(dir: &Path, id: &str, display_name: &str) -> Result<()> {
    if dir.join("manifest.json").is_file() || dir.join("hbrowser-plugin.json").is_file() {
        return Ok(());
    }
    let Some(entry) = first_script_entry(dir) else {
        bail!("Thư mục plugin không có file script (.py, .js, .ps1, .sh) hoặc manifest.json.");
    };
    let rel = entry
        .strip_prefix(dir)
        .unwrap_or(&entry)
        .to_string_lossy()
        .replace('\\', "/");
    let runtime = runtime_from_ext(&entry);
    let manifest = serde_json::json!({
        "id": id,
        "name": display_name,
        "description": "Plugin được import vào HBrowser Automation Hub.",
        "version": "1.0.0",
        "category": "custom",
        "runtime": runtime,
        "entry": rel,
        "actions": [
            {
                "id": "run",
                "label": "Chạy script",
                "description": "Chạy entrypoint mặc định.",
                "subcommand": null,
                "uses_profile": true,
                "profile_flag": "--profile",
                "args": []
            }
        ]
    });
    fs::write(dir.join("manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    Ok(())
}

fn resolve_runtime_bin(runtime: &str, entry_path: &Path, root_dir: &Path) -> (String, Vec<String>) {
    match runtime {
        "python" => {
            if let Ok(p) = std::env::var("SHARDBROWSER_PYTHON") {
                let t = p.trim();
                if !t.is_empty() && Path::new(t).is_file() {
                    return (t.to_string(), vec![entry_path.to_string_lossy().into_owned()]);
                }
            }
            for rel in [".venv/Scripts/python.exe", "venv/Scripts/python.exe", ".venv/bin/python", "venv/bin/python"] {
                let cand = root_dir.join(rel);
                if cand.is_file() {
                    return (cand.to_string_lossy().into_owned(), vec![entry_path.to_string_lossy().into_owned()]);
                }
            }
            let bin = crate::publisher::resolve_python_bin(entry_path);
            (bin, vec![entry_path.to_string_lossy().into_owned()])
        }
        "node" => ("node".to_string(), vec![entry_path.to_string_lossy().into_owned()]),
        "shell" => {
            #[cfg(windows)]
            {
                let ext = entry_path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                if ext == "ps1" {
                    (
                        "powershell".to_string(),
                        vec!["-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), entry_path.to_string_lossy().into_owned()],
                    )
                } else {
                    ("cmd".to_string(), vec!["/C".into(), entry_path.to_string_lossy().into_owned()])
                }
            }
            #[cfg(not(windows))]
            {
                ("sh".to_string(), vec![entry_path.to_string_lossy().into_owned()])
            }
        }
        _ => ("python".to_string(), vec![entry_path.to_string_lossy().into_owned()]),
    }
}

fn split_extra_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn resolve_profile_name(profile_id: &str) -> String {
    crate::space::profile::list_all()
        .ok()
        .and_then(|list| list.into_iter().find(|p| p.id == profile_id))
        .map(|p| p.name)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| profile_id.to_string())
}

fn push_log(app: &AppHandle, run_id: &str, plugin_id: &str, stream: &str, line: String) {
    let entry = PluginLogLine {
        ts_ms: now_ms(),
        stream: stream.to_string(),
        line,
    };
    if let Ok(mut guard) = active_runs().lock() {
        if let Some(rec) = guard.get_mut(run_id) {
            if rec.logs.len() >= MAX_LOG_LINES_PER_RUN {
                let drop_n = rec.logs.len() + 1 - MAX_LOG_LINES_PER_RUN;
                rec.logs.drain(0..drop_n);
            }
            rec.logs.push(entry.clone());
        }
    }
    let _ = app.emit(
        "plugin:log",
        PluginLogEvent {
            run_id: run_id.to_string(),
            plugin_id: plugin_id.to_string(),
            entry,
        },
    );
}

fn finish_run_record(app: &AppHandle, run_id: &str, status: &str, exit_code: Option<i32>) -> Option<PluginRunRecord> {
    let rec = {
        let mut guard = active_runs().lock().unwrap_or_else(|e| e.into_inner());
        let mut rec = guard.remove(run_id)?;
        rec.status = status.to_string();
        rec.finished_at_ms = Some(now_ms());
        rec.exit_code = exit_code;
        rec
    };
    if let Ok(mut txs) = cancel_txs().lock() {
        txs.remove(run_id);
    }
    let snapshot = rec.clone();
    let _ = mutate_state(|st| {
        st.history.retain(|h| h.run_id != snapshot.run_id);
        st.history.insert(0, snapshot);
        if st.history.len() > MAX_HISTORY_RUNS {
            st.history.truncate(MAX_HISTORY_RUNS);
        }
        Ok(())
    });
    let _ = app.emit("plugin:status", PluginStatusEvent { record: rec.clone() });
    Some(rec)
}

async fn execute_single_run(
    app: AppHandle,
    plugin: PluginInfo,
    action: PluginActionSpec,
    mut rec: PluginRunRecord,
    args_map: HashMap<String, String>,
    extra_args: String,
    ensure_cdp: bool,
    cancel_rx: oneshot::Receiver<()>,
) -> String {
    let run_id = rec.run_id.clone();
    let plugin_id = plugin.id.clone();

    let mut cdp_ws = String::new();
    if ensure_cdp {
        if let Some(pid) = rec.profile_id.as_deref() {
            push_log(&app, &run_id, &plugin_id, "system", format!("Đang đảm bảo cổng CDP cho profile {}...", rec.profile_name.as_deref().unwrap_or(pid)));
            match crate::publisher::ensure_profile_cdp_opts(pid, false).await {
                Ok(ws) => {
                    cdp_ws = ws;
                    push_log(&app, &run_id, &plugin_id, "system", "CDP đã sẵn sàng.".to_string());
                }
                Err(e) => {
                    push_log(&app, &run_id, &plugin_id, "stderr", format!("Lỗi mở CDP: {e:#}"));
                    finish_run_record(&app, &run_id, "failed", None);
                    return "failed".to_string();
                }
            }
        }
    }

    let entry_path = PathBuf::from(&plugin.entry_path);
    let root_dir = PathBuf::from(&plugin.root_dir);
    let (bin, mut argv) = resolve_runtime_bin(&plugin.runtime, &entry_path, &root_dir);

    if let Some(sub) = action.subcommand.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        argv.push(sub.to_string());
    }
    if action.uses_profile {
        if let Some(pname) = rec.profile_name.as_deref().filter(|s| !s.is_empty()) {
            let flag = action.profile_flag.as_deref().unwrap_or("--profile").trim();
            if !flag.is_empty() {
                argv.push(flag.to_string());
                argv.push(pname.to_string());
            }
        }
    }
    for spec in &action.args {
        let val = args_map
            .get(&spec.name)
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| spec.default_value.trim().to_string());
        if spec.kind == "boolean" {
            let truthy = matches!(val.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on");
            if truthy && !spec.flag.trim().is_empty() {
                argv.push(spec.flag.trim().to_string());
            }
            continue;
        }
        if val.is_empty() {
            if spec.required {
                push_log(&app, &run_id, &plugin_id, "stderr", format!("Thiếu tham số bắt buộc: {}", spec.label));
                finish_run_record(&app, &run_id, "failed", None);
                return "failed".to_string();
            }
            continue;
        }
        if !spec.flag.trim().is_empty() {
            argv.push(spec.flag.trim().to_string());
        }
        argv.push(val);
    }
    argv.extend(split_extra_args(&extra_args));

    let api_port = crate::settings::load().map(|s| s.api_port).unwrap_or(40326);
    let mut cmd = Command::new(&bin);
    cmd.args(&argv)
        .current_dir(&root_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .env("HBROWSER_API_URL", format!("http://127.0.0.1:{api_port}"))
        .env("HBROWSER_PLUGIN_ID", &plugin.id)
        .env("HBROWSER_ACTION_ID", &action.id);
    if let Some(pid) = rec.profile_id.as_deref() {
        cmd.env("HBROWSER_PROFILE_ID", pid);
    }
    if let Some(pname) = rec.profile_name.as_deref() {
        cmd.env("HBROWSER_PROFILE_NAME", pname);
    }
    if !cdp_ws.is_empty() {
        cmd.env("HBROWSER_CDP_WS", &cdp_ws);
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    push_log(&app, &run_id, &plugin_id, "system", format!("> {} {}", bin, argv.join(" ")));

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            push_log(&app, &run_id, &plugin_id, "stderr", format!("Không thể khởi chạy '{bin}': {e}"));
            finish_run_record(&app, &run_id, "failed", None);
            return "failed".to_string();
        }
    };

    let stdout_task = child.stdout.take().map(|out| {
        let app_c = app.clone();
        let rid = run_id.clone();
        let pid = plugin_id.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                push_log(&app_c, &rid, &pid, "stdout", line);
            }
        })
    });
    let stderr_task = child.stderr.take().map(|err| {
        let app_c = app.clone();
        let rid = run_id.clone();
        let pid = plugin_id.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                push_log(&app_c, &rid, &pid, "stderr", line);
            }
        })
    });

    let mut cancelled = false;
    let exit_status = tokio::select! {
        st = child.wait() => Some(st),
        _ = cancel_rx => {
            cancelled = true;
            let _ = child.kill().await;
            let _ = child.wait().await;
            None
        }
    };

    if let Some(t) = stdout_task {
        let _ = t.await;
    }
    if let Some(t) = stderr_task {
        let _ = t.await;
    }

    let (status, code) = if cancelled {
        push_log(&app, &run_id, &plugin_id, "system", "Đã dừng tiến trình theo yêu cầu.".to_string());
        ("stopped", None)
    } else {
        match exit_status {
            Some(Ok(st)) => {
                let code = st.code();
                if st.success() {
                    push_log(&app, &run_id, &plugin_id, "system", format!("Hoàn tất (exit code {:?}).", code));
                    ("success", code)
                } else {
                    push_log(&app, &run_id, &plugin_id, "stderr", format!("Kết thúc với lỗi (exit code {:?}).", code));
                    ("failed", code)
                }
            }
            Some(Err(e)) => {
                push_log(&app, &run_id, &plugin_id, "stderr", format!("Lỗi theo dõi tiến trình: {e}"));
                ("failed", None)
            }
            None => ("failed", None),
        }
    };
    rec.status = status.to_string();
    rec.exit_code = code;
    finish_run_record(&app, &run_id, status, code);
    status.to_string()
}

fn run_plugin_internal(
    app: AppHandle,
    req: PluginRunRequest,
    trigger: &str,
    schedule_id: Option<String>,
) -> Result<Vec<PluginRunRecord>> {
    let plugin = find_plugin(&req.plugin_id)?;
    let action = plugin
        .actions
        .iter()
        .find(|a| a.id == req.action_id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Không tìm thấy action '{}' trong plugin '{}'.", req.action_id, plugin.name))?;

    let targets: Vec<Option<(String, String)>> = if action.uses_profile && !req.profile_ids.is_empty() {
        req.profile_ids
            .iter()
            .filter(|id| !id.trim().is_empty())
            .map(|id| Some((id.clone(), resolve_profile_name(id))))
            .collect()
    } else {
        vec![None]
    };

    let mut created = Vec::new();
    let mut jobs = Vec::new();
    for target in targets {
        let run_id = uuid::Uuid::new_v4().simple().to_string();
        let (profile_id, profile_name) = match target {
            Some((id, name)) => (Some(id), Some(name)),
            None => (None, None),
        };
        let rec = PluginRunRecord {
            run_id: run_id.clone(),
            plugin_id: plugin.id.clone(),
            plugin_name: plugin.name.clone(),
            action_id: action.id.clone(),
            action_label: action.label.clone(),
            profile_id,
            profile_name,
            status: "running".to_string(),
            started_at_ms: now_ms(),
            finished_at_ms: None,
            exit_code: None,
            trigger: trigger.to_string(),
            schedule_id: schedule_id.clone(),
            logs: Vec::new(),
        };
        let (tx, rx) = oneshot::channel();
        {
            let mut g = active_runs().lock().unwrap_or_else(|e| e.into_inner());
            g.insert(run_id.clone(), rec.clone());
        }
        {
            let mut txs = cancel_txs().lock().unwrap_or_else(|e| e.into_inner());
            txs.insert(run_id, tx);
        }
        let _ = app.emit("plugin:status", PluginStatusEvent { record: rec.clone() });
        created.push(rec.clone());
        jobs.push((rec, rx));
    }

    let app_bg = app.clone();
    let args_map = req.args.clone();
    let extra = req.extra_args.clone();
    let ensure_cdp = req.ensure_cdp;
    let sched_id_bg = schedule_id.clone();

    if let Some(sid) = schedule_id {
        active_schedules().lock().unwrap_or_else(|e| e.into_inner()).insert(sid);
    }

    tauri::async_runtime::spawn(async move {
        let mut last_status = "success".to_string();
        for (rec, rx) in jobs {
            let st = execute_single_run(
                app_bg.clone(),
                plugin.clone(),
                action.clone(),
                rec,
                args_map.clone(),
                extra.clone(),
                ensure_cdp,
                rx,
            )
            .await;
            if st != "success" {
                last_status = st;
            }
        }
        if let Some(sid) = sched_id_bg {
            active_schedules().lock().unwrap_or_else(|e| e.into_inner()).remove(&sid);
            let _ = mutate_state(|st| {
                if let Some(s) = st.schedules.iter_mut().find(|x| x.id == sid) {
                    s.last_status = Some(last_status.clone());
                    s.last_run_at_ms = Some(now_ms());
                }
                Ok(())
            });
            let _ = app_bg.emit("plugin:schedules_changed", ());
        }
    });

    Ok(created)
}

fn compute_next_run_ms(schedule: &PluginSchedule, from_ms: u64) -> Option<u64> {
    if !schedule.enabled {
        return None;
    }
    match schedule.kind.as_str() {
        "interval" => {
            let mins = schedule.interval_minutes.unwrap_or(60).max(1);
            Some(from_ms.saturating_add(mins.saturating_mul(60_000)))
        }
        "daily" => {
            let raw = schedule.daily_time.as_deref().unwrap_or("09:00").trim();
            let t = NaiveTime::parse_from_str(raw, "%H:%M").ok()?;
            let now = Local::now();
            let today = Local
                .with_ymd_and_hms(now.year(), now.month(), now.day(), t.hour(), t.minute(), 0)
                .single()
                .or_else(|| {
                    Local
                        .with_ymd_and_hms(now.year(), now.month(), now.day(), t.hour(), t.minute(), 0)
                        .earliest()
                })?;
            let candidate = if today.timestamp_millis() as u64 > from_ms {
                today
            } else {
                let tomorrow = now.date_naive().succ_opt()?;
                Local
                    .with_ymd_and_hms(tomorrow.year(), tomorrow.month(), tomorrow.day(), t.hour(), t.minute(), 0)
                    .single()
                    .or_else(|| {
                        Local
                            .with_ymd_and_hms(tomorrow.year(), tomorrow.month(), tomorrow.day(), t.hour(), t.minute(), 0)
                            .earliest()
                    })?
            };
            Some(candidate.timestamp_millis().max(0) as u64)
        }
        _ => None,
    }
}

pub fn start_scheduler(app: AppHandle) {
    let started = SCHEDULER_STARTED.get_or_init(|| std::sync::atomic::AtomicBool::new(false));
    if started.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(SCHEDULER_TICK_SECS)).await;
            let now = now_ms();
            let due: Vec<PluginSchedule> = mutate_state(|st| {
                let mut due_list = Vec::new();
                for s in &mut st.schedules {
                    if !s.enabled {
                        continue;
                    }
                    if s.next_run_at_ms.is_none() {
                        s.next_run_at_ms = compute_next_run_ms(s, now);
                        continue;
                    }
                    let is_busy = active_schedules()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .contains(&s.id);
                    if !is_busy && s.next_run_at_ms.is_some_and(|next| next <= now) {
                        s.last_run_at_ms = Some(now);
                        s.last_status = Some("running".to_string());
                        s.next_run_at_ms = compute_next_run_ms(s, now);
                        due_list.push(s.clone());
                    }
                }
                Ok(due_list)
            })
            .unwrap_or_default();

            if !due.is_empty() {
                for s in due {
                    let req = PluginRunRequest {
                        plugin_id: s.plugin_id.clone(),
                        action_id: s.action_id.clone(),
                        profile_ids: s.profile_ids.clone(),
                        args: s.args.clone(),
                        extra_args: s.extra_args.clone(),
                        ensure_cdp: s.ensure_cdp,
                    };
                    if let Err(e) = run_plugin_internal(app.clone(), req, "schedule", Some(s.id.clone())) {
                        let msg = format!("failed: {e}");
                        let _ = mutate_state(|st| {
                            if let Some(item) = st.schedules.iter_mut().find(|x| x.id == s.id) {
                                item.last_status = Some(msg);
                            }
                            Ok(())
                        });
                    }
                }
                let _ = app.emit("plugin:schedules_changed", ());
            }
        }
    });
}

// ---- Tauri commands ----

#[tauri::command]
pub async fn plugin_list() -> Result<Vec<PluginInfo>, String> {
    tokio::task::spawn_blocking(discover_plugins)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn plugin_read_doc(plugin_id: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let plugin = find_plugin(&plugin_id)?;
        let Some(doc) = doc_path_of(Path::new(&plugin.root_dir)) else {
            return Ok(String::new());
        };
        let meta = fs::metadata(&doc)?;
        if meta.len() > MAX_DOC_BYTES {
            bail!("File tài liệu quá lớn (> 512 KB).");
        }
        Ok(fs::read_to_string(&doc)?)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn plugin_import(src_path: String) -> Result<PluginInfo, String> {
    tokio::task::spawn_blocking(move || {
        let src = PathBuf::from(src_path.trim());
        if !src.exists() {
            bail!("Không tìm thấy đường dẫn: {}", src.display());
        }
        let base_dir = plugins_dir()?;
        let stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("custom-plugin");
        let slug = slugify(stem);
        let stage = base_dir.join(format!(".import-{}", uuid::Uuid::new_v4().simple()));
        let _ = fs::remove_dir_all(&stage);
        let imported = (|| -> Result<PluginInfo> {
            let content_root = if src.is_file() {
                let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                if ext != "zip" {
                    bail!("Chỉ hỗ trợ file .zip hoặc thư mục plugin.");
                }
                unpack_zip_safe(&src, &stage)?;
                flatten_single_subdir(&stage)?
            } else {
                let mut budget = MAX_IMPORT_BYTES;
                copy_dir_recursive(&src, &stage, &mut budget)?;
                stage.clone()
            };
            ensure_manifest_in(&content_root, &slug, stem)?;
            let mut target_slug = slug.clone();
            let mut idx = 2u32;
            while base_dir.join(&target_slug).exists() {
                target_slug = format!("{slug}-{idx}");
                idx += 1;
            }
            let final_dir = base_dir.join(&target_slug);
            fs::rename(&content_root, &final_dir).context("Không thể đưa plugin vào thư mục plugins.")?;
            load_manifest_plugin(&final_dir, "plugin", false, "custom")
                .ok_or_else(|| anyhow::anyhow!("Plugin sau khi import không đọc được manifest.json."))
        })();
        let _ = fs::remove_dir_all(&stage);
        imported
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn plugin_create_template(name: String, runtime: Option<String>) -> Result<PluginInfo, String> {
    tokio::task::spawn_blocking(move || {
        let display_name = name.trim();
        if display_name.is_empty() {
            bail!("Vui lòng nhập tên plugin.");
        }
        let rt = match runtime.as_deref().unwrap_or("python").trim().to_ascii_lowercase().as_str() {
            "node" | "js" => "node",
            _ => "python",
        };
        let base_dir = plugins_dir()?;
        let base_slug = slugify(display_name);
        let mut slug = base_slug.clone();
        let mut idx = 2u32;
        while base_dir.join(&slug).exists() {
            slug = format!("{base_slug}-{idx}");
            idx += 1;
        }
        let dir = base_dir.join(&slug);
        fs::create_dir_all(&dir)?;

        let entry_file = if rt == "node" { "main.js" } else { "main.py" };
        let starter_code = if rt == "node" {
            format!(
                r#"// Starter HBrowser Automation Plugin: {display_name}
console.log("=== {display_name} ===");
console.log("API URL:", process.env.HBROWSER_API_URL || "");
console.log("Profile:", process.env.HBROWSER_PROFILE_NAME || "(none)", process.env.HBROWSER_PROFILE_ID || "");
console.log("CDP WS:", process.env.HBROWSER_CDP_WS || "(none)");
console.log("Args:", process.argv.slice(2).join(" "));
"#
            )
        } else {
            format!(
                r#"# Starter HBrowser Automation Plugin: {display_name}
import os
import sys

def main():
    print("=== {display_name} ===")
    print("API URL:", os.environ.get("HBROWSER_API_URL", ""))
    print("Profile:", os.environ.get("HBROWSER_PROFILE_NAME", "(none)"), os.environ.get("HBROWSER_PROFILE_ID", ""))
    print("CDP WS:", os.environ.get("HBROWSER_CDP_WS", "(none)"))
    print("Args:", sys.argv[1:])

if __name__ == "__main__":
    main()
"#
            )
        };
        fs::write(dir.join(entry_file), starter_code)?;
        let readme = format!(
            "# {display_name}\n\nPlugin mẫu cho **HBrowser Automation Hub**.\n\n## Biến môi trường được truyền tự động\n- `HBROWSER_API_URL`: Địa chỉ local API (mặc định `http://127.0.0.1:40326`)\n- `HBROWSER_PROFILE_ID`: ID profile được chọn\n- `HBROWSER_PROFILE_NAME`: Tên profile được chọn\n- `HBROWSER_CDP_WS`: WebSocket CDP khi bật **Mở sẵn CDP cho profile**\n"
        );
        fs::write(dir.join("README.md"), readme)?;
        let manifest = serde_json::json!({
            "id": slug,
            "name": display_name,
            "description": format!("Plugin tự động mẫu ({rt})."),
            "version": "1.0.0",
            "category": "custom",
            "runtime": rt,
            "entry": entry_file,
            "actions": [
                {
                    "id": "run",
                    "label": "Chạy tác vụ chính",
                    "description": "Thực thi script mẫu với profile đã chọn.",
                    "subcommand": null,
                    "uses_profile": true,
                    "profile_flag": "--profile",
                    "args": [
                        {
                            "name": "message",
                            "flag": "--message",
                            "label": "Ghi chú / Tham số",
                            "kind": "text",
                            "required": false,
                            "default_value": "Hello from HBrowser",
                            "placeholder": "Nhập tham số tùy chọn..."
                        }
                    ]
                }
            ]
        });
        fs::write(dir.join("manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
        load_manifest_plugin(&dir, "plugin", false, "custom")
            .ok_or_else(|| anyhow::anyhow!("Không đọc lại được manifest vừa tạo."))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn plugin_delete(plugin_id: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let plugin = find_plugin(&plugin_id)?;
        if plugin.readonly || plugin.source != "plugin" {
            bail!("Không thể xóa skill hệ thống — chỉ xóa được plugin trong portable-data/plugins.");
        }
        let base = fs::canonicalize(plugins_dir()?)?;
        let target = fs::canonicalize(Path::new(&plugin.root_dir))?;
        if target.parent() != Some(base.as_path()) {
            bail!("Đường dẫn plugin nằm ngoài thư mục cho phép.");
        }
        fs::remove_dir_all(&target)?;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn plugin_run(app: AppHandle, req: PluginRunRequest) -> Result<Vec<PluginRunRecord>, String> {
    run_plugin_internal(app, req, "manual", None).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn plugin_stop(run_id: String) -> Result<bool, String> {
    let sender = cancel_txs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&run_id);
    if let Some(tx) = sender {
        let _ = tx.send(());
        Ok(true)
    } else {
        Ok(false)
    }
}

#[tauri::command]
pub async fn plugin_runs() -> Result<Vec<PluginRunRecord>, String> {
    let mut all: Vec<PluginRunRecord> = active_runs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .cloned()
        .collect();
    let history = load_state().history;
    all.extend(history);
    all.sort_by(|a, b| b.started_at_ms.cmp(&a.started_at_ms));
    Ok(all)
}

#[tauri::command]
pub async fn plugin_clear_history() -> Result<(), String> {
    mutate_state(|st| {
        st.history.clear();
        Ok(())
    })
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn plugin_schedules_list() -> Result<Vec<PluginSchedule>, String> {
    Ok(load_state().schedules)
}

#[tauri::command]
pub async fn plugin_schedule_save(app: AppHandle, mut schedule: PluginSchedule) -> Result<PluginSchedule, String> {
    if schedule.name.trim().is_empty() {
        return Err("Vui lòng nhập tên lịch chạy.".to_string());
    }
    if schedule.kind == "daily" {
        let raw = schedule.daily_time.as_deref().unwrap_or("").trim();
        if NaiveTime::parse_from_str(raw, "%H:%M").is_err() {
            return Err("Giờ chạy hàng ngày phải đúng định dạng HH:MM (ví dụ 09:30).".to_string());
        }
    } else {
        schedule.kind = "interval".to_string();
        if schedule.interval_minutes.unwrap_or(0) < 1 {
            return Err("Khoảng lặp phải ít nhất 1 phút.".to_string());
        }
    }
    if schedule.id.trim().is_empty() {
        schedule.id = uuid::Uuid::new_v4().simple().to_string();
    }
    schedule.next_run_at_ms = compute_next_run_ms(&schedule, now_ms());
    let saved = schedule.clone();
    mutate_state(|st| {
        if let Some(existing) = st.schedules.iter_mut().find(|s| s.id == saved.id) {
            *existing = saved.clone();
        } else {
            st.schedules.push(saved.clone());
        }
        Ok(())
    })
    .map_err(|e| format!("{e:#}"))?;
    let _ = app.emit("plugin:schedules_changed", ());
    Ok(schedule)
}

#[tauri::command]
pub async fn plugin_schedule_delete(app: AppHandle, id: String) -> Result<(), String> {
    mutate_state(|st| {
        st.schedules.retain(|s| s.id != id);
        Ok(())
    })
    .map_err(|e| format!("{e:#}"))?;
    let _ = app.emit("plugin:schedules_changed", ());
    Ok(())
}

#[tauri::command]
pub async fn plugin_schedule_toggle(app: AppHandle, id: String, enabled: bool) -> Result<PluginSchedule, String> {
    let updated = mutate_state(|st| {
        let Some(s) = st.schedules.iter_mut().find(|x| x.id == id) else {
            bail!("Không tìm thấy lịch chạy '{id}'.");
        };
        s.enabled = enabled;
        s.next_run_at_ms = compute_next_run_ms(s, now_ms());
        Ok(s.clone())
    })
    .map_err(|e| format!("{e:#}"))?;
    let _ = app.emit("plugin:schedules_changed", ());
    Ok(updated)
}
