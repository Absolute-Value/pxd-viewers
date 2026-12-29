//! Update check and one-click update, shared by pptview, xlsx-viewer and docx-viewer.
//!
//! - At most once a day, ask GitHub for the latest release of PXD Viewers (the result is kept in
//!   `%LOCALAPPDATA%\PXDViewers\update-check.txt`, so the notice shows without a request in between).
//! - Windows: the update downloads the release's setup exe and runs it silently; the installer keeps
//!   the previous settings and opens the viewer again. Other systems only open the release page.
//! - Only api.github.com and the release download are contacted, with no data beyond the request.
//! - Turned off by the installer option (HKCU/HKLM `Software\PXDViewers` `CheckUpdates` = 0) or by
//!   the environment variable `PXD_NO_UPDATE_CHECK`.

mod http;
mod json;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const REPO: &str = "Absolute-Value/pxd-viewers";
const API_LATEST: &str = "https://api.github.com/repos/Absolute-Value/pxd-viewers/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/Absolute-Value/pxd-viewers/releases/latest";
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// A newer release than the running one.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// e.g. "v1.2.3"
    pub tag: String,
    /// setup exe in the release (Windows), with its size in bytes
    pub setup_url: String,
    pub setup_size: u64,
}

impl Release {
    /// Button label, e.g. "v1.2.3 に更新" (Windows) or "v1.2.3 があります".
    pub fn label(&self) -> String {
        if cfg!(windows) { format!("{} に更新", self.tag) } else { format!("{} があります", self.tag) }
    }

    /// Tooltip for the button.
    pub fn hint(&self) -> &'static str {
        if cfg!(windows) {
            "新しいバージョンをダウンロードしてインストールします。アプリはいったん閉じて、更新後に開き直します。"
        } else {
            "リリースのページを開きます。"
        }
    }
}

/// "1.2.3" or "v1.2.3" -> [1, 2, 3, 0]; None for anything else (such as "dev-abc1234").
fn parse_version(v: &str) -> Option<[u64; 4]> {
    let v = v.strip_prefix('v').unwrap_or(v);
    let mut out = [0u64; 4];
    let mut n = 0;
    for part in v.split('.') {
        if n == 4 || part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        out[n] = part.parse().ok()?;
        n += 1;
    }
    (n > 0).then_some(out)
}

fn is_newer(tag: &str, current: &str) -> bool {
    matches!((parse_version(tag), parse_version(current)), (Some(t), Some(c)) if t > c)
}

fn state_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("PXDViewers"))
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .map(|d| d.join("pxd-viewers"))
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Saved result of the last check: (time, release found then).
fn load_state() -> Option<(u64, Option<Release>)> {
    let text = std::fs::read_to_string(state_dir()?.join("update-check.txt")).ok()?;
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(str::to_string);
    let checked = get("checked=")?.parse().ok()?;
    let rel = match (get("tag="), get("url="), get("size=").and_then(|s| s.parse().ok())) {
        (Some(tag), Some(setup_url), Some(setup_size)) if !tag.is_empty() => Some(Release { tag, setup_url, setup_size }),
        _ => None,
    };
    Some((checked, rel))
}

fn save_state(rel: Option<&Release>) {
    let Some(dir) = state_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let body = match rel {
        Some(r) => format!("checked={}\ntag={}\nurl={}\nsize={}\n", now(), r.tag, r.setup_url, r.setup_size),
        None => format!("checked={}\n", now()),
    };
    let _ = std::fs::write(dir.join("update-check.txt"), body);
}

/// Is the update check turned on? (installer option / environment variable)
pub fn enabled() -> bool {
    if std::env::var_os("PXD_NO_UPDATE_CHECK").is_some() {
        return false;
    }
    #[cfg(windows)]
    {
        if let Some(v) = http::registry_dword("Software\\PXDViewers", "CheckUpdates") {
            return v != 0;
        }
    }
    true
}

/// The latest release on GitHub (None if it has no setup exe or the request failed).
fn fetch_latest() -> Option<Release> {
    let body = http::get_text(API_LATEST)?;
    let v = json::parse(&body)?;
    let tag = v.get("tag_name")?.as_str()?.to_string();
    let prefix = format!("https://github.com/{REPO}/releases/download/");
    let asset = v.get("assets")?.as_array()?.iter().find(|a| {
        a.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.starts_with("PXDViewers-Setup-") && n.ends_with(".exe"))
    })?;
    let setup_url = asset.get("browser_download_url")?.as_str()?.to_string();
    let setup_size = asset.get("size")?.as_u64()?;
    // only ever download from this repository's releases
    if !setup_url.to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase()) {
        return None;
    }
    Some(Release { tag, setup_url, setup_size })
}

/// Check for a newer version than `current` on a background thread and call `notify` with it
/// (only when there is one). Does nothing for development and local builds or when turned off.
pub fn check_in_background<F: FnOnce(Release) + Send + 'static>(current: &'static str, notify: F) {
    // only builds made by the release workflow (PXD_VERSION set) check; local builds never do
    if option_env!("PXD_VERSION").is_none() || parse_version(current).is_none() || !enabled() {
        return;
    }
    std::thread::spawn(move || {
        let rel = match load_state() {
            Some((checked, rel)) if now().saturating_sub(checked) < CHECK_INTERVAL.as_secs() => rel,
            _ => {
                let rel = fetch_latest();
                // a failed request is retried at the next start
                if rel.is_some() || http::last_request_ok() {
                    save_state(rel.as_ref());
                }
                rel
            }
        };
        if let Some(r) = rel.filter(|r| is_newer(&r.tag, current)) {
            notify(r);
        }
    });
}

/// Open the latest release page in the default browser.
pub fn open_release_page() {
    open_url(RELEASES_PAGE);
}

pub fn open_url(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Windows: download the setup and start it; when `done` gets Ok, the caller should exit so the
/// installer can replace the files. `relaunch` is this exe's file name; `file` the open document,
/// reopened after the update. Other systems: opens the release page and reports Err.
pub fn install_in_background<F: FnOnce(Result<(), String>) + Send + 'static>(rel: Release, relaunch: &'static str, file: Option<PathBuf>, done: F) {
    std::thread::spawn(move || done(install(&rel, relaunch, file.as_deref())));
}

fn install(rel: &Release, relaunch: &str, file: Option<&Path>) -> Result<(), String> {
    if !cfg!(windows) {
        open_release_page();
        return Err("この OS では自動で更新できません。リリースのページを開きました。".into());
    }
    let name = rel.setup_url.rsplit('/').next().unwrap_or("PXDViewers-Setup.exe");
    if !(name.starts_with("PXDViewers-Setup-") && name.ends_with(".exe")) {
        return Err("インストーラーのファイル名が想定と違います".into());
    }
    let path = std::env::temp_dir().join(name);
    http::download(&rel.setup_url, &path)?;
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if size != rel.setup_size {
        let _ = std::fs::remove_file(&path);
        return Err(format!("ダウンロードしたファイルのサイズが違います（{size} / {} バイト）", rel.setup_size));
    }
    let mut cmd = std::process::Command::new(&path);
    cmd.args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"]);
    cmd.arg(format!("/RELAUNCH={relaunch}"));
    if let Some(f) = file {
        cmd.arg(format!("/OPEN={}", f.display()));
    }
    cmd.spawn().map_err(|e| format!("インストーラーを起動できませんでした: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v1.2.3"), Some([1, 2, 3, 0]));
        assert_eq!(parse_version("1.0"), Some([1, 0, 0, 0]));
        assert_eq!(parse_version("dev-abc1234"), None);
        assert_eq!(parse_version("1.0.0-beta"), None);
        assert!(is_newer("v1.0.10", "1.0.9"));
        assert!(is_newer("v1.1.0", "1.0.9"));
        assert!(!is_newer("v1.0.2", "1.0.2"));
        assert!(!is_newer("v1.0.1", "1.0.2"));
        assert!(!is_newer("v1.0.3", "dev-abc"));
    }

    /// Real request to GitHub: cargo test -- --ignored
    #[test]
    #[ignore]
    fn live_latest_release() {
        let r = fetch_latest().expect("latest release with a setup exe");
        println!("{r:?}");
        assert!(parse_version(&r.tag).is_some());
        assert!(r.setup_size > 1_000_000);
    }

    /// Real download of the latest setup (follows GitHub's redirect): cargo test -- --ignored
    #[test]
    #[ignore]
    fn live_download_setup() {
        let r = fetch_latest().expect("latest release");
        let path = std::env::temp_dir().join("pxd-update-test-setup.exe");
        http::download(&r.setup_url, &path).expect("download");
        let size = std::fs::metadata(&path).unwrap().len();
        let _ = std::fs::remove_file(&path);
        assert_eq!(size, r.setup_size);
    }

    #[test]
    fn release_json() {
        let body = r#"{"url":"x","tag_name":"v1.0.3","name":"PXD Viewers v1.0.3","draft":false,
          "assets":[{"name":"PXDViewers-1.0.3-linux-x64.tar.gz","size":10,"browser_download_url":"https://github.com/Absolute-Value/pxd-viewers/releases/download/v1.0.3/PXDViewers-1.0.3-linux-x64.tar.gz"},
                    {"name":"PXDViewers-Setup-1.0.3.exe","size":5193123,"browser_download_url":"https://github.com/Absolute-Value/pxd-viewers/releases/download/v1.0.3/PXDViewers-Setup-1.0.3.exe","label":null}],
          "body":"a \"quoted\" \u00e9 line\nnext"}"#;
        let v = json::parse(body).unwrap();
        assert_eq!(v.get("tag_name").unwrap().as_str(), Some("v1.0.3"));
        let a = &v.get("assets").unwrap().as_array().unwrap()[1];
        assert_eq!(a.get("size").unwrap().as_u64(), Some(5193123));
        assert_eq!(v.get("body").unwrap().as_str(), Some("a \"quoted\" é line\nnext"));
    }
}
