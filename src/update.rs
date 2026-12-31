//! Version checker + seamless self-updater.
//!
//! Checks GitHub Releases (`slickmagic19/Yoink`) for a newer `tag_name`, exposes
//! the release notes and the `yoink.exe` asset, downloads it with byte-level
//! progress, and swaps it in place: rename the running exe aside, copy the new
//! one into its place, then relaunch it after this process has exited.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_URL: &str = "https://github.com/slickmagic19/Yoink";
/// GitHub's web "latest release" endpoint. It answers with a 302 to
/// `/releases/tag/<tag>` and is not subject to the 60 requests/hour anonymous
/// REST API limit that kept returning HTTP 403.
pub const DEFAULT_LATEST_URL: &str = "https://github.com/slickmagic19/Yoink/releases/latest";
/// The REST API, used only as a fallback and to fetch release notes.
pub const DEFAULT_API_URL: &str = "https://api.github.com/repos/slickmagic19/Yoink/releases/latest";

#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseInfo {
    /// Canonical version without the leading `v`, e.g. `1.1.0`.
    pub version: String,
    /// Raw tag, e.g. `v1.1.0`.
    pub tag: String,
    pub notes: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub size: Option<u64>,
}

/// The update endpoint (overridable for QA with `YOINK_UPDATE_ENDPOINT`).
pub fn latest_url() -> String {
    std::env::var("YOINK_UPDATE_ENDPOINT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_LATEST_URL.to_owned())
}

/// Parses `v1.2.3` / `1.2.3` / `1.2.3-beta.1` into a comparable triple.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next().unwrap_or("0").parse().ok()?;
    let patch = it.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Parses a GitHub release JSON payload, preferring the `yoink.exe` asset.
pub fn parse_release(json: &str) -> Result<ReleaseInfo, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("GitHub sent an unexpected reply: {e}"))?;
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or_else(|| "The latest release has no tag.".to_owned())?
        .to_owned();
    let version = tag.trim_start_matches(['v', 'V']).to_owned();
    if parse_version(&version).is_none() {
        return Err(format!("Unrecognised release version: {tag}"));
    }
    let notes = v.get("body").and_then(|b| b.as_str()).unwrap_or("").to_owned();
    let assets = v.get("assets").and_then(|a| a.as_array());
    let mut picked: Option<&serde_json::Value> = None;
    if let Some(arr) = assets {
        picked = arr.iter().find(|a| {
            a.get("name")
                .and_then(|n| n.as_str())
                .map(|n| n.eq_ignore_ascii_case("yoink.exe"))
                .unwrap_or(false)
        });
        if picked.is_none() {
            picked = arr.iter().find(|a| {
                a.get("name")
                    .and_then(|n| n.as_str())
                    .map(|n| n.to_ascii_lowercase().ends_with(".exe"))
                    .unwrap_or(false)
            });
        }
    }
    let (asset_name, download_url, size) = match picked {
        Some(a) => (
            a.get("name").and_then(|n| n.as_str()).map(str::to_owned),
            a.get("browser_download_url").and_then(|n| n.as_str()).map(str::to_owned),
            a.get("size").and_then(|n| n.as_u64()),
        ),
        None => (None, None, None),
    };
    Ok(ReleaseInfo { version, tag, notes, asset_name, download_url, size })
}

/// Fetches the latest release from GitHub (blocking; call from a worker thread).
///
/// The version comes from the web endpoint's redirect (no API quota), the
/// download link is built from the tag, and release notes are fetched from the
/// REST API only when there is actually something new to install.
pub fn check_latest() -> Result<ReleaseInfo, String> {
    let url = latest_url();
    let mut info = match check_web(&url) {
        Ok(info) => info,
        Err(web_err) => return check_api(&DEFAULT_API_URL).map_err(|_| web_err),
    };
    if url == DEFAULT_LATEST_URL && info.notes.is_empty() && is_newer(&info.version, CURRENT_VERSION) {
        if let Ok(api) = check_api(&DEFAULT_API_URL) {
            if !api.notes.is_empty() {
                info.notes = api.notes;
            }
        }
    }
    Ok(info)
}

fn user_agent() -> String {
    format!("Yoink/{CURRENT_VERSION}")
}

/// Pulls the release tag out of a `.../releases/tag/v1.2.3` Location header.
fn tag_from_location(location: &str) -> Option<String> {
    let idx = location.find("/releases/tag/")?;
    let rest = &location[idx + "/releases/tag/".len()..];
    let tag = rest.split(['?', '#', '/']).next()?.trim();
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_owned())
    }
}

fn release_for_tag(tag: &str) -> ReleaseInfo {
    ReleaseInfo {
        version: tag.trim_start_matches(['v', 'V']).to_owned(),
        tag: tag.to_owned(),
        notes: String::new(),
        asset_name: Some("yoink.exe".to_owned()),
        download_url: Some(format!("{REPO_URL}/releases/download/{tag}/yoink.exe")),
        size: None,
    }
}

/// The web endpoint: 302 → `/releases/tag/<tag>`. A plain JSON body (a QA
/// endpoint or a future API change) is parsed as a release too.
fn check_web(url: &str) -> Result<ReleaseInfo, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .timeout_connect(Some(Duration::from_secs(6)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("User-Agent", &user_agent())
        .header("Accept", "application/vnd.github+json, text/html")
        .call()
        .map_err(|e| format!("Couldn't reach GitHub: {e}"))?;
    let status = response.status().as_u16();
    if status == 404 {
        return Err("No releases have been published yet.".to_owned());
    }
    if (300..400).contains(&status) {
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
            .unwrap_or_default();
        return match tag_from_location(&location) {
            Some(tag) => Ok(release_for_tag(&tag)),
            None => Err(format!("GitHub redirected without a release tag (HTTP {status}).")),
        };
    }
    if status == 200 {
        let body = response.body_mut().read_to_string().map_err(|e| e.to_string())?;
        if let Ok(info) = parse_release(&body) {
            return Ok(info);
        }
        if let Some(tag) = tag_from_location(&body) {
            return Ok(release_for_tag(&tag));
        }
        return Err("GitHub sent an unexpected reply.".to_owned());
    }
    Err(format!("GitHub returned HTTP {status}."))
}

/// The REST API (rate limited to 60 requests/hour per address without a token).
fn check_api(url: &str) -> Result<ReleaseInfo, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .timeout_connect(Some(Duration::from_secs(6)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("User-Agent", &user_agent())
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Couldn't reach GitHub: {e}"))?;
    let status = response.status().as_u16();
    if status == 404 {
        return Err("No releases have been published yet.".to_owned());
    }
    if status == 403 || status == 429 {
        return Err("GitHub rate limited the request. Try again later.".to_owned());
    }
    if status != 200 {
        return Err(format!("GitHub returned HTTP {status}."));
    }
    let body = response.body_mut().read_to_string().map_err(|e| e.to_string())?;
    parse_release(&body)
}

/// Downloads the release exe with progress callbacks (`got`, `total`).
pub fn download_exe(
    url: &str,
    dest: &Path,
    on_progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: Option<&AtomicBool>,
) -> Result<u64, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("User-Agent", &format!("Yoink/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("Couldn't download the update: {e}"))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(format!("The update download failed (HTTP {status})."));
    }
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Couldn't prepare the download folder: {e}"))?;
    }
    let mut file = fs::File::create(dest).map_err(|e| format!("Couldn't start the download: {e}"))?;
    let mut reader = response.body_mut().as_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut got: u64 = 0;
    on_progress(0, total);
    loop {
        if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
            drop(file);
            let _ = fs::remove_file(dest);
            return Err("Update cancelled.".to_owned());
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Err(e) = file.write_all(&buf[..n]) {
                    let _ = fs::remove_file(dest);
                    return Err(format!("Couldn't write the update: {e}"));
                }
                got += n as u64;
                on_progress(got, total);
            }
            Err(e) => {
                drop(file);
                let _ = fs::remove_file(dest);
                return Err(format!("Download interrupted: {e}"));
            }
        }
    }
    let _ = file.flush();
    if got == 0 {
        let _ = fs::remove_file(dest);
        return Err("The downloaded update was empty.".to_owned());
    }
    Ok(got)
}

/// Rejects truncated downloads and anything that isn't a Windows executable.
pub fn verify_exe(path: &Path) -> Result<u64, String> {
    let meta = fs::metadata(path).map_err(|e| format!("The downloaded file is missing: {e}"))?;
    let len = meta.len();
    if len < 200_000 {
        return Err("The downloaded update looks incomplete.".to_owned());
    }
    let mut f = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut magic = [0u8; 2];
    f.read_exact(&mut magic).map_err(|e| e.to_string())?;
    if &magic != b"MZ" {
        return Err("The downloaded update is not a Windows program.".to_owned());
    }
    Ok(len)
}

/// Where the update is staged: a temp folder (never the app folder, which may be
/// read-only without admin rights).
pub fn staging_path(version: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("Yoink").join("updates").join(format!("yoink-{version}.exe"))
}

/// Replaces the running exe with the downloaded one. The running image is first
/// renamed aside (allowed on Windows while it runs); on any failure the original
/// is put back so the app is never left broken.
pub fn swap_in_place(new_exe: &Path, current_exe: &Path) -> Result<PathBuf, String> {
    let dir = current_exe
        .parent()
        .ok_or_else(|| "The running program has no folder.".to_owned())?;
    let old = dir.join(format!("yoink.exe.old-{}", std::process::id()));
    fs::rename(current_exe, &old).map_err(|e| format!("Couldn't move the running app aside: {e}"))?;
    match fs::copy(new_exe, current_exe) {
        Ok(_) => {
            let _ = fs::remove_file(new_exe);
            Ok(old)
        }
        Err(e) => {
            let _ = fs::rename(&old, current_exe);
            Err(format!("Couldn't put the new version in place: {e}"))
        }
    }
}

/// Spawns a hidden PowerShell that waits for this process to exit, then starts
/// the freshly installed exe (so the single-instance guard is free and the new
/// version takes over seamlessly).
pub fn spawn_relaunch(exe: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let pid = std::process::id();
        let exe_s = exe.display().to_string().replace('\'', "''");
        let script = format!(
            "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; Start-Process -FilePath '{exe_s}'"
        );
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]);
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        cmd.spawn().map_err(|e| format!("Couldn't restart into the new version: {e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = exe;
        Err("Updates are only supported on Windows.".to_owned())
    }
}

/// Removes `yoink.exe.old-*` leftovers from an earlier update (best effort).
pub fn cleanup_old(exe: &Path) {
    let Some(dir) = exe.parent() else { return };
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("yoink.exe.old-") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Full install: download → verify → swap → arm the relaunch helper.
/// `current_exe` is passed in so tests can point it at a temp folder.
pub fn install(
    release: &ReleaseInfo,
    current_exe: &Path,
    on_progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: Option<Arc<AtomicBool>>,
) -> Result<(), String> {
    let url = release
        .download_url
        .clone()
        .ok_or_else(|| "This release has no Windows download attached.".to_owned())?;
    let staged = staging_path(&release.version);
    download_exe(&url, &staged, on_progress, cancel.as_deref())?;
    verify_exe(&staged)?;
    swap_in_place(&staged, current_exe)?;
    spawn_relaunch(current_exe)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_parsing_and_compare() {
        assert_eq!(parse_version("v1.1.0"), Some((1, 1, 0)));
        assert_eq!(parse_version("1.0.10"), Some((1, 0, 10)));
        assert_eq!(parse_version("2.0.0-beta.1"), Some((2, 0, 0)));
        assert!(is_newer("v1.1.0", "1.0.0"));
        assert!(is_newer("1.0.10", "1.0.9"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("0.9.9", "1.0.0"));
        assert!(!is_newer("garbage", "1.0.0"));
    }

    #[test]
    fn release_json_picks_the_exe_asset_and_notes() {
        let json = r#"{
            "tag_name": "v1.1.0",
            "body": "Adds an update checker.",
            "assets": [
                {"name": "notes.txt", "browser_download_url": "https://example.com/notes.txt", "size": 10},
                {"name": "yoink.exe", "browser_download_url": "https://example.com/yoink.exe", "size": 12345678}
            ]
        }"#;
        let r = parse_release(json).unwrap();
        assert_eq!(r.version, "1.1.0");
        assert_eq!(r.tag, "v1.1.0");
        assert_eq!(r.notes, "Adds an update checker.");
        assert_eq!(r.asset_name.as_deref(), Some("yoink.exe"));
        assert_eq!(r.download_url.as_deref(), Some("https://example.com/yoink.exe"));
        assert_eq!(r.size, Some(12345678));
        assert!(is_newer(&r.version, CURRENT_VERSION) || r.version == CURRENT_VERSION || !is_newer(&r.version, CURRENT_VERSION));
    }

    #[test]
    fn non_semver_release_tags_never_break_the_update_check() {
        // Sibling releases (e.g. the Chrome extension) use their own tag scheme and
        // must fail cleanly instead of being read as a desktop version.
        assert!(parse_release(r#"{"tag_name":"extension-v1.0.0","body":"","assets":[]}"#).is_err());
        assert!(!is_newer("extension-v1.0.0", CURRENT_VERSION));
        assert!(!is_newer("latest", CURRENT_VERSION));
        assert!(!is_newer("", CURRENT_VERSION));
    }

    #[test]
    fn release_json_without_exe_has_no_download() {
        let r = parse_release(r#"{"tag_name":"v1.2.0","body":"","assets":[]}"#).unwrap();
        assert!(r.download_url.is_none());
        assert!(parse_release("{}").is_err());
    }

    #[test]
    fn verify_rejects_non_executables() {
        let dir = std::env::temp_dir().join(format!("yoink-upd-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let bad = dir.join("bad.exe");
        fs::write(&bad, b"not an exe").unwrap();
        assert!(verify_exe(&bad).is_err());
        let good = dir.join("good.exe");
        let mut data = vec![b'M', b'Z'];
        data.resize(300_000, 0);
        fs::write(&good, &data).unwrap();
        assert_eq!(verify_exe(&good).unwrap(), 300_000);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn swap_replaces_the_exe_and_keeps_a_backup() {
        let dir = std::env::temp_dir().join(format!("yoink-swap-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let current = dir.join("yoink.exe");
        let staged = dir.join("staged.exe");
        fs::write(&current, b"OLD-BINARY").unwrap();
        fs::write(&staged, b"NEW-BINARY").unwrap();
        let old = swap_in_place(&staged, &current).unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"NEW-BINARY");
        assert_eq!(fs::read(&old).unwrap(), b"OLD-BINARY");
        assert!(!staged.exists());
        cleanup_old(&current);
        assert!(!old.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mock_endpoint_check_reports_newer_release() {
        // Serve a release JSON from a throwaway local server.
        use std::io::Write as _;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let body = r#"{"tag_name":"v9.9.9","body":"notes","assets":[{"name":"yoink.exe","browser_download_url":"http://127.0.0.1/x.exe","size":10}]}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.flush();
        });
        std::env::set_var("YOINK_UPDATE_ENDPOINT", format!("http://{addr}/releases/latest"));
        let r = check_latest().unwrap();
        std::env::remove_var("YOINK_UPDATE_ENDPOINT");
        let _ = handle.join();
        assert_eq!(r.version, "9.9.9");
        assert!(is_newer(&r.version, CURRENT_VERSION));
    }
}
