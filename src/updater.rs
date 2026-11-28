use crate::config::get_appdata_dir;
use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const CURRENT_APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_GITHUB_REPO: &str = "foidy/drafter";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppUpdateInfo {
    pub has_update: bool,
    pub mandatory: bool,
    pub is_downgrade: bool,
    pub current_version: String,
    pub latest_version: String,
    pub release_notes: String,
    pub download_url: Option<String>,
    pub is_installer: bool,
    pub release_page_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateProgressEvent {
    pub stage: String,
    pub percent: u32,
    pub speed: Option<String>,
}

fn build_http_client() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .user_agent(format!("FoidyDrafter/{}", CURRENT_APP_VERSION))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

pub fn parse_lenient_semver(v: &str) -> Option<semver::Version> {
    let clean = v.trim().trim_start_matches(['v', 'V']);
    if let Ok(ver) = semver::Version::parse(clean) {
        return Some(ver);
    }
    let parts: Vec<&str> = clean.split('.').collect();
    if parts.len() == 2 {
        return semver::Version::parse(&format!("{clean}.0")).ok();
    }
    if parts.len() == 1 && !clean.is_empty() {
        return semver::Version::parse(&format!("{clean}.0.0")).ok();
    }
    None
}

pub fn is_older_version(remote: &str, current: &str) -> bool {
    let r = remote.trim().trim_start_matches(['v', 'V']);
    let c = current.trim().trim_start_matches(['v', 'V']);
    if r.is_empty() {
        return false;
    }
    if let (Some(rv), Some(cv)) = (parse_lenient_semver(r), parse_lenient_semver(c)) {
        return rv < cv;
    }
    false
}

pub fn is_version_mismatched(remote: &str, current: &str) -> bool {
    let r = remote.trim().trim_start_matches(['v', 'V']);
    let c = current.trim().trim_start_matches(['v', 'V']);
    if r.is_empty() {
        return false;
    }
    if let (Some(rv), Some(cv)) = (parse_lenient_semver(r), parse_lenient_semver(c)) {
        return rv != cv;
    }
    r != c
}

pub fn is_valid_update_url(url: &str) -> bool {
    let trimmed = url.trim();
    let expected = format!(
        "https://github.com/{}/releases/download/",
        APP_GITHUB_REPO
    )
    .to_ascii_lowercase();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with(&expected) && lower.ends_with(".exe")
}

fn format_speed(bps: f64) -> String {
    if bps >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", bps / (1024.0 * 1024.0))
    } else if bps >= 1024.0 {
        format!("{:.0} KB/s", bps / 1024.0)
    } else {
        format!("{:.0} B/s", bps)
    }
}

pub fn is_installed_via_inno() -> bool {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("unins000.exe").exists() {
                return true;
            }
        }
    }

    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
        };

        let subkey: Vec<u16> = OsStr::new(r"Software\FoidyTechnologies\Apps\drafter")
            .encode_wide()
            .chain(Some(0))
            .collect();
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            let mut hkey = HKEY::default();
            let opened = unsafe {
                RegOpenKeyExW(root, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey)
            };
            if opened.is_ok() {
                let _ = unsafe { RegCloseKey(hkey) };
                return true;
            }
        }
    }

    false
}

fn select_update_asset(assets: &[Value], prefer_installer: bool) -> Option<(String, bool)> {
    let mut parsed: Vec<(String, String)> = Vec::new();
    for asset in assets {
        if let (Some(name), Some(url)) = (
            asset.get("name").and_then(|v| v.as_str()),
            asset.get("browser_download_url").and_then(|v| v.as_str()),
        ) {
            if is_valid_update_url(url) {
                parsed.push((name.to_string(), url.to_string()));
            }
        }
    }
    if parsed.is_empty() {
        return None;
    }

    let is_setup = |n: &str| {
        let l = n.to_ascii_lowercase();
        l.contains("setup") || l.contains("installer") || l.contains("install")
    };

    if prefer_installer {
        if let Some((_, url)) = parsed.iter().find(|(n, _)| is_setup(n)) {
            return Some((url.clone(), true));
        }
        return Some((parsed[0].1.clone(), false));
    }

    if let Some((_, url)) = parsed.iter().find(|(n, _)| !is_setup(n)) {
        return Some((url.clone(), false));
    }
    if let Some((_, url)) = parsed.iter().find(|(n, _)| is_setup(n)) {
        return Some((url.clone(), true));
    }
    Some((parsed[0].1.clone(), false))
}

fn parse_expanded_assets_json(html: &str) -> Vec<Value> {
    let prefix = format!("/{}/releases/download/", APP_GITHUB_REPO);
    let prefix_lower = prefix.to_ascii_lowercase();
    let html_lower = html.to_ascii_lowercase();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut pos = 0usize;

    while let Some(rel_idx) = html_lower[pos..].find(&prefix_lower) {
        let start = pos + rel_idx;
        let rest = &html[start..];
        let end_rel = rest
            .find(|c: char| c == '"' || c == '\'' || c == '<' || c == '>' || c.is_whitespace())
            .unwrap_or(rest.len());
        let rel_path = &rest[..end_rel];
        pos = start + end_rel.max(1);

        let full_url = format!("https://github.com{}", rel_path);
        if !is_valid_update_url(&full_url) {
            continue;
        }
        if !seen.insert(full_url.to_ascii_lowercase()) {
            continue;
        }
        let raw_name = rel_path.rsplit('/').next().unwrap_or("");
        let name = raw_name.replace("%20", " ");
        if !name.is_empty() {
            out.push(serde_json::json!({
                "name": name,
                "browser_download_url": full_url,
            }));
        }
    }
    out
}

async fn fetch_latest_release_via_web(client: &Client) -> Result<(String, String, Vec<Value>), String> {
    let latest_url = format!("https://github.com/{}/releases/latest", APP_GITHUB_REPO);
    let res = client
        .get(&latest_url)
        .timeout(Duration::from_secs(10))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("Network error checking updates: {e}"))?;

    if !res.status().is_success() {
        return Err(format!("GitHub Releases returned HTTP {}", res.status()));
    }

    let final_url = res.url().to_string();
    let raw_text = res.text().await.map_err(|e| e.to_string())?;
    let tag_name = serde_json::from_str::<Value>(&raw_text)
        .ok()
        .and_then(|v| v.get("tag_name").and_then(|t| t.as_str()).map(str::to_string))
        .or_else(|| {
            final_url
                .split("/releases/tag/")
                .nth(1)
                .map(|s| s.split(['?', '#']).next().unwrap_or("").to_string())
        })
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Could not determine latest release tag".to_string())?;

    let release_page_url = format!(
        "https://github.com/{}/releases/tag/{}",
        APP_GITHUB_REPO, tag_name
    );
    let expanded_url = format!(
        "https://github.com/{}/releases/expanded_assets/{}",
        APP_GITHUB_REPO, tag_name
    );
    let exp_res = client
        .get(&expanded_url)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("Failed to fetch release assets: {e}"))?;

    if !exp_res.status().is_success() {
        return Err(format!(
            "GitHub expanded_assets returned HTTP {}",
            exp_res.status()
        ));
    }

    let html = exp_res.text().await.map_err(|e| e.to_string())?;
    let assets = parse_expanded_assets_json(&html);
    Ok((tag_name, release_page_url, assets))
}

pub async fn check_app_update() -> Result<AppUpdateInfo, String> {
    let client = build_http_client()?;
    let release_page_fallback = format!("https://github.com/{}/releases/latest", APP_GITHUB_REPO);
    let prefer_installer = is_installed_via_inno();

    if let Ok((tag_name, release_page_url, assets)) = fetch_latest_release_via_web(&client).await {
        let latest_version = tag_name.trim().trim_start_matches(['v', 'V']).to_string();
        let (download_url, is_installer) = select_update_asset(&assets, prefer_installer)
            .map(|(u, inst)| (Some(u), inst))
            .unwrap_or((None, prefer_installer));
        let has_update =
            is_version_mismatched(&latest_version, CURRENT_APP_VERSION) && download_url.is_some();
        let is_downgrade = is_older_version(&latest_version, CURRENT_APP_VERSION);

        return Ok(AppUpdateInfo {
            has_update,
            mandatory: has_update,
            is_downgrade,
            current_version: CURRENT_APP_VERSION.to_string(),
            latest_version,
            release_notes: String::new(),
            download_url,
            is_installer,
            release_page_url,
        });
    }

    let api_url = format!("https://api.github.com/repos/{}/releases/latest", APP_GITHUB_REPO);
    let res = client
        .get(&api_url)
        .timeout(Duration::from_secs(8))
        .header("Accept", "application/vnd.github.v3+json")
        .send()
        .await
        .map_err(|e| format!("Network error checking updates: {e}"))?;

    if !res.status().is_success() {
        return Err(format!("GitHub Releases returned HTTP {}", res.status()));
    }

    let body: Value = res.json().await.map_err(|e| e.to_string())?;
    let latest_version = body
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();

    let release_notes = body
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    let release_page_url = body
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .unwrap_or(release_page_fallback);

    let (download_url, is_installer) = body
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|arr| select_update_asset(arr, prefer_installer))
        .map(|(u, inst)| (Some(u), inst))
        .unwrap_or((None, prefer_installer));

    let has_update =
        is_version_mismatched(&latest_version, CURRENT_APP_VERSION) && download_url.is_some();
    let is_downgrade = is_older_version(&latest_version, CURRENT_APP_VERSION);

    Ok(AppUpdateInfo {
        has_update,
        mandatory: has_update,
        is_downgrade,
        current_version: CURRENT_APP_VERSION.to_string(),
        latest_version,
        release_notes,
        download_url,
        is_installer,
        release_page_url,
    })
}

pub async fn download_update_file<F>(
    download_url: &str,
    is_installer: bool,
    on_progress: F,
) -> Result<PathBuf, String>
where
    F: Fn(UpdateProgressEvent) + Send + Sync + 'static,
{
    if !is_valid_update_url(download_url) {
        return Err("Invalid update download URL".to_string());
    }

    let updates_dir = get_appdata_dir().join("updates");
    fs::create_dir_all(&updates_dir).map_err(|e| e.to_string())?;

    let filename = if is_installer {
        "FoidyDrafterSetup_Update.exe"
    } else {
        "FoidyDrafter_Portable_Update.exe"
    };
    let dest_path = updates_dir.join(filename);
    let tmp_path = updates_dir.join(format!("{filename}.tmp"));

    let client = build_http_client()?;
    let safe_url = download_url.trim().replace(' ', "%20");
    let response = client
        .get(&safe_url)
        .timeout(Duration::from_secs(600))
        .send()
        .await
        .map_err(|e| format!("Failed to start download: {e}"))?;

    if !response.status().is_success() {
        return Err(format!("Download failed: HTTP {}", response.status()));
    }

    let total_size = response.content_length().unwrap_or(0);
    let mut stream = response.bytes_stream();
    let mut file = File::create(&tmp_path).map_err(|e| format!("Cannot create file: {e}"))?;

    let mut downloaded: u64 = 0;
    let mut bytes_window: u64 = 0;
    let mut last_tick = Instant::now();
    let mut speed_label: Option<String> = None;

    on_progress(UpdateProgressEvent {
        stage: "downloading".to_string(),
        percent: 1,
        speed: None,
    });

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("Download stream interrupted: {e}")
        })?;
        file.write_all(&chunk).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("Disk write error: {e}")
        })?;

        let len = chunk.len() as u64;
        downloaded += len;
        bytes_window += len;

        let elapsed = last_tick.elapsed();
        if elapsed >= Duration::from_millis(350) {
            let bps = bytes_window as f64 / elapsed.as_secs_f64();
            speed_label = Some(format_speed(bps));
            bytes_window = 0;
            last_tick = Instant::now();
        }

        if total_size > 0 {
            let pct = ((downloaded as f64 / total_size as f64) * 90.0).round() as u32;
            on_progress(UpdateProgressEvent {
                stage: "downloading".to_string(),
                percent: pct.clamp(1, 92),
                speed: speed_label.clone(),
            });
        }
    }

    file.flush().map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        e.to_string()
    })?;
    drop(file);

    if downloaded == 0 || (total_size > 0 && downloaded != total_size) {
        let _ = fs::remove_file(&tmp_path);
        return Err("Downloaded file is incomplete. Please try again.".to_string());
    }

    if dest_path.exists() {
        let _ = fs::remove_file(&dest_path);
    }
    fs::rename(&tmp_path, &dest_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed to finalize update file: {e}")
    })?;

    on_progress(UpdateProgressEvent {
        stage: "installing".to_string(),
        percent: 96,
        speed: None,
    });

    Ok(dest_path)
}

#[cfg(windows)]
pub fn sync_installed_registry_version() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_READ, KEY_SET_VALUE, REG_SZ, REG_VALUE_TYPE,
    };

    let Ok(exe_path) = std::env::current_exe() else {
        return;
    };
    let Some(exe_dir) = exe_path.parent() else {
        return;
    };
    let exe_dir_norm = exe_dir
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase();

    let subkey: Vec<u16> = OsStr::new(r"Software\FoidyTechnologies\Apps\drafter")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let dir_name: Vec<u16> = OsStr::new("InstallDir")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let ver_name: Vec<u16> = OsStr::new("Version")
        .encode_wide()
        .chain(Some(0))
        .collect();

    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ | KEY_SET_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return;
        }

        let mut val_type = REG_VALUE_TYPE(0);
        let mut byte_len: u32 = 0;
        let query_len = RegQueryValueExW(
            hkey,
            PCWSTR(dir_name.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut byte_len),
        );
        if query_len.is_ok() && byte_len >= 2 {
            let u16_len = (byte_len as usize).div_ceil(2);
            let mut buf = vec![0u16; u16_len];
            let mut actual_len = (u16_len * 2) as u32;
            if RegQueryValueExW(
                hkey,
                PCWSTR(dir_name.as_ptr()),
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut actual_len),
            )
            .is_ok()
            {
                while buf.last() == Some(&0) {
                    buf.pop();
                }
                let reg_dir = String::from_utf16_lossy(&buf)
                    .trim()
                    .trim_end_matches(['\\', '/'])
                    .to_lowercase();
                if reg_dir == exe_dir_norm {
                    let ver_wide: Vec<u16> = OsStr::new(CURRENT_APP_VERSION)
                        .encode_wide()
                        .chain(Some(0))
                        .collect();
                    let ver_bytes = (ver_wide.len() * std::mem::size_of::<u16>()) as u32;
                    let _ = RegSetValueExW(
                        hkey,
                        PCWSTR(ver_name.as_ptr()),
                        0,
                        REG_SZ,
                        Some(std::slice::from_raw_parts(
                            ver_wide.as_ptr() as *const u8,
                            ver_bytes as usize,
                        )),
                    );
                }
            }
        }
        let _ = RegCloseKey(hkey);
    }
}

#[cfg(not(windows))]
pub fn sync_installed_registry_version() {}

#[cfg(windows)]
fn ps_single_quote(s: &str) -> String {
    s.replace('\'', "''")
}

#[cfg(windows)]
fn is_dir_writable(dir: &Path, pid: u32) -> bool {
    let probe = dir.join(format!(".foidy_write_probe_{pid}.tmp"));
    if fs::write(&probe, b"ok").is_ok() {
        let _ = fs::remove_file(&probe);
        true
    } else {
        false
    }
}

#[cfg(windows)]
fn resolve_powershell_exe() -> PathBuf {
    if let Some(root) = std::env::var_os("SystemRoot") {
        let p = PathBuf::from(root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("powershell.exe")
}

#[cfg(windows)]
pub fn apply_update_and_relaunch(downloaded_path: &Path, is_installer: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let current_exe =
        std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {e}"))?;
    let pid = std::process::id();
    let helper_path = std::env::temp_dir().join(format!("foidy_drafter_update_{pid}.ps1"));

    let src_ps = ps_single_quote(&downloaded_path.to_string_lossy());
    let exe_ps = ps_single_quote(&current_exe.to_string_lossy());

    let script = if is_installer {
        let needs_admin = current_exe
            .parent()
            .map(|d| !is_dir_writable(d, pid))
            .unwrap_or(false);
        let needs_admin_ps = if needs_admin { "$true" } else { "$false" };

        format!(
            "\u{FEFF}$ErrorActionPreference = 'SilentlyContinue'\r\n\
$parentPid = {pid}\r\n\
$installer = '{src_ps}'\r\n\
$needsAdmin = {needs_admin_ps}\r\n\
for ($i = 0; $i -lt 120; $i++) {{\r\n\
    if (-not (Get-Process -Id $parentPid -ErrorAction SilentlyContinue)) {{ break }}\r\n\
    Start-Sleep -Milliseconds 250\r\n\
}}\r\n\
Start-Sleep -Milliseconds 600\r\n\
$argsList = @('/NORESTART', '/CLOSEAPPLICATIONS')\r\n\
$p = $null\r\n\
$launchFailed = $false\r\n\
try {{\r\n\
    if ($needsAdmin) {{\r\n\
        $p = Start-Process -FilePath $installer -ArgumentList $argsList -Verb RunAs -Wait -PassThru -ErrorAction Stop\r\n\
    }} else {{\r\n\
        $p = Start-Process -FilePath $installer -ArgumentList $argsList -Wait -PassThru -ErrorAction Stop\r\n\
    }}\r\n\
}} catch {{\r\n\
    $launchFailed = $true\r\n\
}}\r\n\
if ($launchFailed -and -not $needsAdmin) {{\r\n\
    try {{\r\n\
        $p = Start-Process -FilePath $installer -ArgumentList $argsList -Verb RunAs -Wait -PassThru -ErrorAction Stop\r\n\
    }} catch {{}}\r\n\
}}\r\n\
Start-Sleep -Milliseconds 500\r\n\
Remove-Item -LiteralPath $installer -Force -ErrorAction SilentlyContinue\r\n\
Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue\r\n"
        )
    } else {
        format!(
            "\u{FEFF}$ErrorActionPreference = 'SilentlyContinue'\r\n\
$parentPid = {pid}\r\n\
$src = '{src_ps}'\r\n\
$dst = '{exe_ps}'\r\n\
for ($i = 0; $i -lt 120; $i++) {{\r\n\
    if (-not (Get-Process -Id $parentPid -ErrorAction SilentlyContinue)) {{ break }}\r\n\
    Start-Sleep -Milliseconds 250\r\n\
}}\r\n\
Start-Sleep -Milliseconds 400\r\n\
for ($j = 0; $j -lt 15; $j++) {{\r\n\
    try {{\r\n\
        Copy-Item -LiteralPath $src -Destination $dst -Force -ErrorAction Stop\r\n\
        break\r\n\
    }} catch {{\r\n\
        Start-Sleep -Milliseconds 400\r\n\
    }}\r\n\
}}\r\n\
Remove-Item -LiteralPath $src -Force -ErrorAction SilentlyContinue\r\n\
if (Test-Path -LiteralPath $dst) {{\r\n\
    Start-Process -FilePath $dst -WorkingDirectory (Split-Path -Parent $dst)\r\n\
}}\r\n\
Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue\r\n"
        )
    };

    fs::write(&helper_path, script.as_bytes())
        .map_err(|e| format!("Failed to prepare update helper: {e}"))?;

    let ps_exe = resolve_powershell_exe();
    std::process::Command::new(ps_exe)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &helper_path.to_string_lossy(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to start update helper: {e}"))?;

    Ok(())
}

#[cfg(not(windows))]
pub fn apply_update_and_relaunch(
    _downloaded_path: &Path,
    _is_installer: bool,
) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_comparison_and_url_validation() {
        assert!(is_version_mismatched("1.0.1", "1.0.0"));
        assert!(is_version_mismatched("v1.2", "1.1.9"));
        assert!(is_version_mismatched("1.0.0", "1.0.1"));
        assert!(!is_version_mismatched("1.0.0", "1.0.0"));
        assert!(is_older_version("1.0.0", "1.0.1"));
        assert!(!is_older_version("1.0.1", "1.0.0"));
        assert!(!is_older_version("1.0.0", "1.0.0"));

        assert!(is_valid_update_url(
            "https://github.com/foidy/drafter/releases/download/v1.0.1/Foidy%20Drafter%20Setup.exe"
        ));
        assert!(!is_valid_update_url(
            "https://evil.example.com/FoidyDrafter_Setup.exe"
        ));
        assert!(!is_valid_update_url(
            "https://github.com/foidy/drafter/releases/download/v1.0.1/payload.zip"
        ));
    }

    #[test]
    fn test_select_update_asset_installer_vs_portable() {
        let assets = vec![
            serde_json::json!({
                "name": "FoidyDrafter.exe",
                "browser_download_url": "https://github.com/foidy/drafter/releases/download/v1.1.0/FoidyDrafter.exe"
            }),
            serde_json::json!({
                "name": "Foidy Drafter Setup.exe",
                "browser_download_url": "https://github.com/foidy/drafter/releases/download/v1.1.0/Foidy%20Drafter%20Setup.exe"
            }),
        ];
        let (inst_url, is_inst) = select_update_asset(&assets, true).unwrap();
        assert!(is_inst);
        assert!(inst_url.contains("Setup.exe"));

        let (port_url, is_inst_port) = select_update_asset(&assets, false).unwrap();
        assert!(!is_inst_port);
        assert!(port_url.ends_with("FoidyDrafter.exe"));
    }
}
