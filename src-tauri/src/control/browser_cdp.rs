//! Managed Chromium-family browser launcher and CDP URL rewriting for Playwright MCP.

use super::{
    BrowserDiscovery, BrowserRuntimeStatus, ControlManager, DetectedBrowser, ManagedBrowser,
};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

fn probe_chromium_candidates(
    custom_path: Option<&str>,
    agent_browser_dir: &Path,
) -> BrowserDiscovery {
    let mut detected = Vec::new();
    let mut push_if_exists = |kind: &str, name: &str, path: PathBuf| {
        if path.is_file() {
            let p = path.to_string_lossy().to_string();
            if !detected
                .iter()
                .any(|b: &DetectedBrowser| b.path.eq_ignore_ascii_case(&p))
            {
                detected.push(DetectedBrowser {
                    kind: kind.to_string(),
                    name: name.to_string(),
                    path: p,
                });
            }
        }
    };

    if let Some(custom) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        push_if_exists("custom", "Custom Chromium Browser", PathBuf::from(custom));
    }

    #[cfg(windows)]
    {
        push_if_exists(
            "veron-chromium",
            "Chromium (Veron Managed)",
            agent_browser_dir.join("chromium").join("chrome.exe"),
        );

        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
        let pf86 = std::env::var("ProgramFiles(x86)")
            .unwrap_or_else(|_| r"C:\Program Files (x86)".to_string());
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();

        for base in [&pf, &pf86, &local] {
            if base.is_empty() {
                continue;
            }
            let b = Path::new(base);
            push_if_exists(
                "chrome",
                "Google Chrome",
                b.join(r"Google\Chrome\Application\chrome.exe"),
            );
            push_if_exists(
                "edge",
                "Microsoft Edge",
                b.join(r"Microsoft\Edge\Application\msedge.exe"),
            );
            push_if_exists(
                "brave",
                "Brave",
                b.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"),
            );
            push_if_exists(
                "chromium",
                "Chromium",
                b.join(r"Chromium\Application\chrome.exe"),
            );
            push_if_exists(
                "vivaldi",
                "Vivaldi",
                b.join(r"Vivaldi\Application\vivaldi.exe"),
            );
        }

        if !local.is_empty() {
            let pw_root = Path::new(&local).join("ms-playwright");
            if let Ok(entries) = std::fs::read_dir(&pw_root) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with("chromium-") {
                        for sub in ["chrome-win", "chrome-win64"] {
                            push_if_exists(
                                "playwright-chromium",
                                "Chromium (Playwright Cache)",
                                entry.path().join(sub).join("chrome.exe"),
                            );
                        }
                    }
                }
            }
        }
    }

    #[cfg(not(windows))]
    {
        let _ = agent_browser_dir;
        for (kind, name, bin) in [
            ("chrome", "Google Chrome", "google-chrome"),
            ("chromium", "Chromium", "chromium"),
            ("chromium", "Chromium", "chromium-browser"),
        ] {
            if let Ok(p) = which::which(bin) {
                push_if_exists(kind, name, p);
            }
        }
    }

    let firefox_found = {
        #[cfg(windows)]
        {
            let pf =
                std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
            let pf86 = std::env::var("ProgramFiles(x86)")
                .unwrap_or_else(|_| r"C:\Program Files (x86)".to_string());
            Path::new(&pf)
                .join(r"Mozilla Firefox\firefox.exe")
                .is_file()
                || Path::new(&pf86)
                    .join(r"Mozilla Firefox\firefox.exe")
                    .is_file()
        }
        #[cfg(not(windows))]
        {
            which::which("firefox").is_ok()
        }
    };

    let selected = detected.first().cloned();
    BrowserDiscovery {
        detected,
        firefox_found,
        selected,
    }
}

pub fn discover_browsers(control: &ControlManager) -> BrowserDiscovery {
    let settings = control.session_manager().get_settings();
    let dir = control.session_manager().paths().agent_browser_dir();
    probe_chromium_candidates(settings.control_browser_path.as_deref(), &dir)
}

pub fn profile_dir(control: &ControlManager) -> PathBuf {
    control
        .session_manager()
        .paths()
        .agent_browser_dir()
        .join("profile")
}

fn cdp_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(|e| format!("Failed to build CDP HTTP client: {}", e))
}

async fn fetch_cdp_version(port: u16) -> Option<String> {
    let client = cdp_client().ok()?;
    let url = format!("http://127.0.0.1:{}/json/version", port);
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = resp.text().await.ok()?;
    let val: serde_json::Value = serde_json::from_str(&text).ok()?;
    val.get("Browser")
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

pub fn active_browser_port(control: &ControlManager) -> Option<u16> {
    let mut guard = control.browser_proc.lock();
    if let Some(proc) = guard.as_mut() {
        if let Some(child) = proc.child.as_mut() {
            match child.try_wait() {
                Ok(Some(_)) => {
                    *guard = None;
                    return None;
                }
                Ok(None) => return Some(proc.port),
                Err(_) => return Some(proc.port),
            }
        }
        return Some(proc.port);
    }
    None
}

pub async fn get_browser_status(control: &ControlManager) -> BrowserRuntimeStatus {
    let discovery = discover_browsers(control);
    let prof = profile_dir(control).to_string_lossy().to_string();
    let snapshot = {
        let mut guard = control.browser_proc.lock();
        if let Some(proc) = guard.as_mut() {
            if let Some(child) = proc.child.as_mut() {
                if let Ok(Some(_)) = child.try_wait() {
                    *guard = None;
                }
            }
        }
        guard
            .as_ref()
            .map(|p| (p.pid, p.port, p.executable.clone(), p.profile_dir.clone()))
    };

    if let Some((pid, port, executable, profile_dir)) = snapshot {
        let browser_version = fetch_cdp_version(port).await;
        BrowserRuntimeStatus {
            running: browser_version.is_some(),
            pid: Some(pid),
            cdp_port: Some(port),
            executable: Some(executable),
            profile_dir,
            browser_version,
            discovery,
        }
    } else {
        BrowserRuntimeStatus {
            running: false,
            pid: None,
            cdp_port: None,
            executable: None,
            profile_dir: prof,
            browser_version: None,
            discovery,
        }
    }
}

fn pick_free_loopback_port(preferred: Option<u16>) -> Result<u16, String> {
    if let Some(p) = preferred.filter(|&v| v > 0) {
        if TcpListener::bind(("127.0.0.1", p)).is_ok() {
            return Ok(p);
        }
        return Err(format!("Configured CDP port {} is already in use", p));
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| format!("Failed to allocate local CDP port: {}", e))?;
    listener
        .local_addr()
        .map(|a| a.port())
        .map_err(|e| format!("Failed to read allocated CDP port: {}", e))
}

pub async fn start_managed_browser(
    control: &ControlManager,
) -> Result<BrowserRuntimeStatus, String> {
    if let Some(port) = active_browser_port(control) {
        if fetch_cdp_version(port).await.is_some() {
            return Ok(get_browser_status(control).await);
        }
    }

    let settings = control.session_manager().get_settings();
    let discovery = discover_browsers(control);
    let target = discovery.selected.ok_or_else(|| {
        if discovery.firefox_found {
            "No Chromium-based browser found (only Firefox is installed). Playwright CDP requires Chrome, Chromium, Edge, or Brave.".to_string()
        } else {
            "No Chromium-based browser found. Install Google Chrome, Chromium, or Brave, or set a custom browser path in Veron Settings.".to_string()
        }
    })?;

    let port = pick_free_loopback_port(settings.control_browser_cdp_port)?;
    let prof_dir = profile_dir(control);
    std::fs::create_dir_all(&prof_dir)
        .map_err(|e| format!("Failed to create agent browser profile dir: {}", e))?;

    let mut cmd = std::process::Command::new(&target.path);
    cmd.args([
        &format!("--user-data-dir={}", prof_dir.to_string_lossy()),
        "--remote-debugging-address=127.0.0.1",
        &format!("--remote-debugging-port={}", port),
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-features=msEdgeStartupBoost",
        "about:blank",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());

    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch browser '{}': {}", target.path, e))?;
    let pid = child.id();
    let prof_str = prof_dir.to_string_lossy().to_string();

    *control.browser_proc.lock() = Some(ManagedBrowser {
        pid,
        port,
        executable: target.path.clone(),
        profile_dir: prof_str.clone(),
        child: Some(child),
    });

    // Wait up to 8 seconds for CDP HTTP discovery endpoint to come online.
    let mut ready = false;
    for _ in 0..40 {
        if fetch_cdp_version(port).await.is_some() {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    if !ready {
        control.record_audit(
            "browser_start",
            false,
            &format!("CDP port {} did not respond", port),
        );
        return Err(format!(
            "Launched '{}', but CDP did not respond on 127.0.0.1:{} within 8s",
            target.name, port
        ));
    }

    control.record_audit(
        "browser_start",
        true,
        &format!("{} port={}", target.name, port),
    );
    Ok(get_browser_status(control).await)
}

pub fn stop_managed_browser_sync(control: &ControlManager) {
    let taken = control.browser_proc.lock().take();
    if let Some(mut proc) = taken {
        if let Some(mut child) = proc.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Validates that a proxied CDP subpath cannot traverse paths or inject URLs.
pub fn is_safe_cdp_subpath(subpath: &str) -> bool {
    let trimmed = subpath.trim_start_matches('/');
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('\\')
        || trimmed.contains("://")
        || trimmed.chars().any(|c| c.is_control())
    {
        return false;
    }
    trimmed == "json" || trimmed.starts_with("json/") || trimmed.starts_with("devtools/")
}

/// Rewrites Chrome CDP discovery URLs so clients connect back through Veron's
/// authenticated `/ws/control/cdp/...` WebSocket proxy instead of Chrome's raw port.
pub fn rewrite_cdp_json(raw: &str, cdp_port: u16, veron_port: u16) -> String {
    let needle_ip = format!("ws://127.0.0.1:{}/", cdp_port);
    let needle_host = format!("ws://localhost:{}/", cdp_port);
    let replacement = format!("ws://127.0.0.1:{}/ws/control/cdp/", veron_port);

    let needle_query_ip = format!("ws=127.0.0.1:{}/", cdp_port);
    let needle_query_host = format!("ws=localhost:{}/", cdp_port);
    let replacement_query = format!("ws=127.0.0.1:{}/ws/control/cdp/", veron_port);

    raw.replace(&needle_ip, &replacement)
        .replace(&needle_host, &replacement)
        .replace(&needle_query_ip, &replacement_query)
        .replace(&needle_query_host, &replacement_query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_safe_cdp_subpath() {
        assert!(is_safe_cdp_subpath("json/version"));
        assert!(is_safe_cdp_subpath("/json/list"));
        assert!(is_safe_cdp_subpath("devtools/browser/abc-123"));
        assert!(!is_safe_cdp_subpath(""));
        assert!(!is_safe_cdp_subpath("../secret"));
        assert!(!is_safe_cdp_subpath("json/../api/exec"));
        assert!(!is_safe_cdp_subpath("http://evil.com"));
        assert!(!is_safe_cdp_subpath("api/settings"));
    }

    #[test]
    fn test_rewrite_cdp_json() {
        let input = r#"{"Browser":"Chrome/130","webSocketDebuggerUrl":"ws://127.0.0.1:9222/devtools/browser/abc","devtoolsFrontendUrl":"/devtools/inspector.html?ws=127.0.0.1:9222/devtools/page/1"}"#;
        let out = rewrite_cdp_json(input, 9222, 4567);
        assert!(out.contains("ws://127.0.0.1:4567/ws/control/cdp/devtools/browser/abc"));
        assert!(out.contains("ws=127.0.0.1:4567/ws/control/cdp/devtools/page/1"));
        assert!(!out.contains(":9222/"));
    }
}
