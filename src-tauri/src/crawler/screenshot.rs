use std::process::Command;
use tempfile::NamedTempFile;
use tracing::{info, warn};

use crate::error::AppError;

const SCREENSHOT_WIDTH: u32 = 1280;
const SCREENSHOT_HEIGHT: u32 = 900;

/// Chrome's sandbox stays enabled by default: disabling it lets a malicious
/// page run the renderer with the user's full privileges. Containers/CI that
/// cannot create the required namespaces can opt out explicitly with
/// `OPEN_CRAWLER_CHROME_NO_SANDBOX=1`.
pub(crate) fn chrome_no_sandbox_arg() -> Option<&'static str> {
    let requested = std::env::var("OPEN_CRAWLER_CHROME_NO_SANDBOX").ok();
    no_sandbox_requested(requested.as_deref()).then_some("--no-sandbox")
}

fn no_sandbox_requested(value: Option<&str>) -> bool {
    matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes")
    )
}

/// Capture a full-page screenshot of a URL using system Chrome/Chromium.
/// Returns PNG bytes.
pub fn capture_screenshot(url: &str) -> Result<Vec<u8>, AppError> {
    let chrome_path = find_chrome()?;

    let tmp_file = NamedTempFile::new().map_err(|e| AppError::Crawl(e.to_string()))?;
    let output_path = tmp_file.path().to_str().unwrap_or("/tmp/screenshot.png");

    let mut command = Command::new(&chrome_path);
    command.args([
        "--headless",
        "--disable-gpu",
        "--disable-software-rasterizer",
        &format!("--window-size={},{}", SCREENSHOT_WIDTH, SCREENSHOT_HEIGHT),
        &format!("--screenshot={}", output_path),
        "--hide-scrollbars",
        "--virtual-time-budget=5000",
        url,
    ]);
    if let Some(flag) = chrome_no_sandbox_arg() {
        command.arg(flag);
    }
    let output = command
        .output()
        .map_err(|e| AppError::Crawl(format!("Failed to run Chrome: {}", e)))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        warn!("Chrome screenshot stderr: {}", stderr);
    }

    let png_data = std::fs::read(output_path)
        .map_err(|e| AppError::Crawl(format!("Failed to read screenshot: {}", e)))?;

    info!("Screenshot captured for {}: {} bytes", url, png_data.len());

    Ok(png_data)
}

/// Finds a Chromium-based browser that can actually run headless.
///
/// A path existing is not enough: a Homebrew shim such as
/// `/usr/local/bin/chromium` can outlive the app bundle it execs (exit 126),
/// which used to make the app report JS rendering as available and then fail
/// on every page/report. Every candidate is therefore executed once with
/// `--version`. Brave/Edge/Vivaldi are accepted too: they are Chromium and
/// support `--dump-dom`, `--print-to-pdf` and `--screenshot`.
pub(crate) fn find_chrome() -> Result<String, AppError> {
    // Explicit overrides first (same variables the Node ecosystem uses).
    for var in ["CHROME_PATH", "CHROME_BIN"] {
        if let Ok(value) = std::env::var(var) {
            let value = value.trim();
            if !value.is_empty() && chrome_works(value) {
                return Ok(value.to_string());
            }
        }
    }

    let paths = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/Applications/Vivaldi.app/Contents/MacOS/Vivaldi",
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
        "/usr/bin/chromium-browser",
        "/usr/bin/chromium",
        "/snap/bin/chromium",
    ];

    for path in &paths {
        if chrome_works(path) {
            return Ok(path.to_string());
        }
    }

    // Try `which` to find chrome in PATH
    if let Ok(output) = Command::new("which")
        .args([
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
        ])
        .output()
    {
        let paths_str = String::from_utf8_lossy(&output.stdout);
        for line in paths_str.lines() {
            let path = line.trim();
            if !path.is_empty() && chrome_works(path) {
                return Ok(path.to_string());
            }
        }
    }

    Err(AppError::Crawl(
        "Chrome/Chromium not found. Install Google Chrome, Chromium, Brave or Edge to enable page screenshots.".to_string(),
    ))
}

/// True when `path` is a file that runs and answers `--version` with a
/// browser name (so broken shims and unrelated binaries are rejected).
fn chrome_works(path: &str) -> bool {
    if !std::path::Path::new(path).is_file() {
        return false;
    }
    match Command::new(path)
        .arg("--version")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
    {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout).to_lowercase();
            ["chrome", "chromium", "brave", "edge", "vivaldi"]
                .iter()
                .any(|name| stdout.contains(name))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_works_rejects_missing_binaries_and_broken_shims() {
        assert!(!chrome_works("/definitely/not/here/chrome"));

        // A shim whose target was removed exits 126, exactly like
        // /usr/local/bin/chromium after deleting Chromium.app. It exists and
        // is executable, so only the `--version` probe can tell.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let shim = dir.path().join("chromium");
            std::fs::write(&shim, "#!/bin/sh\nexec '/nonexistent/Chromium' \"$@\"\n").unwrap();
            std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(!chrome_works(shim.to_str().unwrap()));
        }

        // Exists, exits 0, but is not a browser.
        assert!(!chrome_works("/bin/echo"));
    }

    #[test]
    fn no_sandbox_is_opt_in_only() {
        assert!(!no_sandbox_requested(None));
        assert!(!no_sandbox_requested(Some("")));
        assert!(!no_sandbox_requested(Some("0")));
        assert!(!no_sandbox_requested(Some("false")));
        assert!(no_sandbox_requested(Some("1")));
        assert!(no_sandbox_requested(Some("true")));
        assert!(no_sandbox_requested(Some(" YES ")));
    }
}
