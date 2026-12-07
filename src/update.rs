//! GitHub Releases update check and in-place / Winget self-update.

use serde::Deserialize;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const REPO_URL: &str = "https://github.com/hding4915/FloatLyric";
pub const WINGET_ID: &str = "hding4915.FloatLyric";
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/hding4915/FloatLyric/releases/latest";
const ASSET_NAME: &str = "floatlyric.exe";

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub html_url: String,
    pub download_url: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Updating(String),
    Updated(String),
    Failed(String),
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

/// Parses `"v0.2.0"` or `"0.2.0"` into `(0, 2, 0)`.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().strip_prefix(['v', 'V']).unwrap_or(s.trim());
    let core = s.split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// True only when `latest` is strictly newer than `current` (`(major, minor, patch)`).
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// True when `exe` lives inside Winget's portable package store.
pub fn is_winget_install(exe: &Path) -> bool {
    let lower = exe.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
    lower.contains("\\winget\\packages\\")
}

fn sibling_with_suffix(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    exe.with_file_name(name)
}

pub fn old_exe_path(exe: &Path) -> PathBuf {
    sibling_with_suffix(exe, ".old")
}

pub fn new_exe_path(exe: &Path) -> PathBuf {
    sibling_with_suffix(exe, ".new")
}

/// Removes any leftover `floatlyric.exe.old` from a previous in-place update.
pub fn cleanup_old_exe() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_exe_path(&exe);
        if old.exists() {
            let _ = std::fs::remove_file(old);
        }
    }
}

fn agent(timeout: Duration) -> ureq::Agent {
    let config = ureq::config::Config::builder().timeout_global(Some(timeout)).build();
    ureq::Agent::new_with_config(config)
}

/// Queries GitHub Releases for the latest stable release. Returns `Ok(Some(release))` only when strictly newer.
pub fn check(current_version: &str) -> Result<Option<Release>, String> {
    let mut resp = agent(Duration::from_secs(10))
        .get(LATEST_RELEASE_API)
        .header("User-Agent", &format!("FloatLyric/{current_version}"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?;
    let rel: GithubRelease = resp.body_mut().read_json().map_err(|e| e.to_string())?;
    if !is_newer(&rel.tag_name, current_version) {
        return Ok(None);
    }
    let version = rel.tag_name.trim().strip_prefix(['v', 'V']).unwrap_or(rel.tag_name.trim()).to_string();
    let asset = rel.assets.into_iter().find(|a| a.name.eq_ignore_ascii_case(ASSET_NAME));
    Ok(Some(Release {
        version,
        html_url: rel.html_url,
        download_url: asset.as_ref().map(|a| a.browser_download_url.clone()),
        asset_size: asset.map(|a| a.size),
    }))
}

/// Downloads `release`'s `floatlyric.exe` next to `exe`, validates it, and swaps it into place.
pub fn install_in_place(exe: &Path, release: &Release) -> Result<(), String> {
    let url = release.download_url.as_deref().ok_or_else(|| "Release has no floatlyric.exe asset".to_string())?;
    let new_path = new_exe_path(exe);
    let download = (|| -> Result<(), String> {
        let mut resp = agent(Duration::from_secs(120))
            .get(url)
            .header("User-Agent", concat!("FloatLyric/", env!("CARGO_PKG_VERSION")))
            .call()
            .map_err(|e| e.to_string())?;
        let mut file = File::create(&new_path).map_err(|e| format!("{}: {e}", new_path.display()))?;
        let written = std::io::copy(&mut resp.body_mut().as_reader(), &mut file).map_err(|e| e.to_string())?;
        if written == 0 {
            return Err("Downloaded file is empty".into());
        }
        if let Some(expected) = release.asset_size
            && written != expected
        {
            return Err(format!("Downloaded size mismatch ({written} != {expected})"));
        }
        drop(file);
        let mut header = [0u8; 2];
        File::open(&new_path)
            .and_then(|mut f| f.read_exact(&mut header))
            .map_err(|e| e.to_string())?;
        if &header != b"MZ" {
            return Err("Downloaded file is not a valid Windows executable".into());
        }
        Ok(())
    })();
    if let Err(e) = download {
        let _ = std::fs::remove_file(&new_path);
        return Err(e);
    }
    swap_exe(exe, &new_path)
}

/// Renames running `exe` → `exe.old` and `new_path` → `exe`, rolling back on failure.
pub fn swap_exe(exe: &Path, new_path: &Path) -> Result<(), String> {
    let old_path = old_exe_path(exe);
    let _ = std::fs::remove_file(&old_path);
    if let Err(e) = std::fs::rename(exe, &old_path) {
        let _ = std::fs::remove_file(new_path);
        return Err(format!("Cannot replace {}: {e}", exe.display()));
    }
    if let Err(e) = std::fs::rename(new_path, exe) {
        let _ = std::fs::rename(&old_path, exe);
        let _ = std::fs::remove_file(new_path);
        return Err(format!("Cannot install new executable: {e}"));
    }
    Ok(())
}

/// Builds the `cmd.exe` `/C` argument that waits for exit, runs `winget upgrade`, and relaunches reliably.
pub fn winget_upgrade_args(exe: &Path) -> String {
    let exe_str = exe.to_string_lossy().replace('"', "").replace('%', "%%");
    format!(
        r#"/C "timeout /t 2 /nobreak >nul & winget upgrade --id {WINGET_ID} --exact && (if exist "%LOCALAPPDATA%\Microsoft\WinGet\Links\{ASSET_NAME}" (start "" "%LOCALAPPDATA%\Microsoft\WinGet\Links\{ASSET_NAME}") else (start "" "{exe_str}")) || (echo. & echo Winget upgrade did not complete. If a release was just published, Winget's index may take a few hours to a day to sync. & pause)""#
    )
}

/// Opens a console window that waits briefly for FloatLyric to exit, runs `winget upgrade`, and relaunches on success.
pub fn launch_winget_upgrade(exe: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("cmd")
        .raw_arg(winget_upgrade_args(exe))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_is_strictly_greater() {
        assert_eq!(parse_version("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_version("0.1.1"), Some((0, 1, 1)));
        assert_eq!(parse_version("v1.10.2"), Some((1, 10, 2)));
        assert_eq!(parse_version("bad"), None);

        assert!(is_newer("v0.2.0", "0.1.1"));
        assert!(is_newer("v0.10.0", "0.2.0"));
        assert!(!is_newer("v0.1.1", "0.1.1"));
        assert!(!is_newer("v0.1.1", "0.2.0"), "never downgrades a newer local build");
    }

    #[test]
    fn detects_winget_package_path() {
        assert!(is_winget_install(Path::new(r"C:\Users\me\AppData\Local\Microsoft\WinGet\Packages\hding4915.FloatLyric_Microsoft.Winget.Source_8wekyb3d8bbwe\floatlyric.exe")));
        assert!(!is_winget_install(Path::new(r"C:\Tools\FloatLyric\floatlyric.exe")));
    }

    #[test]
    fn winget_upgrade_args_include_id_fallback_path_and_sync_hint() {
        let exe = Path::new(r"C:\Users\me\AppData\Local\Microsoft\WinGet\Packages\hding4915.FloatLyric\floatlyric.exe");
        let args = winget_upgrade_args(exe);
        assert!(args.contains(WINGET_ID));
        assert!(args.contains(r"%LOCALAPPDATA%\Microsoft\WinGet\Links\floatlyric.exe"));
        assert!(args.contains(&exe.to_string_lossy().to_string()));
        assert!(args.contains("Winget's index"));
    }

    #[test]
    fn swap_exe_replaces_target_and_keeps_backup() {
        let dir = std::env::temp_dir().join(format!("floatlyric-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("floatlyric.exe");
        let new = new_exe_path(&exe);
        let old = old_exe_path(&exe);
        std::fs::write(&exe, b"MZold").unwrap();
        std::fs::write(&new, b"MZnew").unwrap();

        swap_exe(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZnew");
        assert_eq!(std::fs::read(&old).unwrap(), b"MZold");
        assert!(!new.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
