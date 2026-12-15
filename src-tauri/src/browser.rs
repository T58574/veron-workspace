use serde::{Deserialize, Serialize};
use wry::{
    dpi::{LogicalPosition, LogicalSize},
    Rect,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RectDto {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Turns a server id into a safe directory name for the browser profile.
///
/// The server id is user supplied, so it must never be able to escape the
/// profile directory with `..`, a path separator or an absolute path.
pub fn sanitize_profile_name(server_id: Option<&str>) -> String {
    let raw = server_id.unwrap_or("local");
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "local".to_string()
    } else {
        cleaned
    }
}

impl From<RectDto> for Rect {
    fn from(r: RectDto) -> Self {
        Rect {
            position: LogicalPosition::new(r.x, r.y).into(),
            size: LogicalSize::new(r.width.max(10.0), r.height.max(10.0)).into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserState {
    pub is_visible: bool,
    pub current_url: String,
    pub title: String,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_loading: bool,
    pub server_id: Option<String>,
    /// The page zoom factor. The page lives outside the React DOM, so the
    /// backend is the only place that can keep it across navigations.
    pub zoom_level: f64,
}

impl Default for BrowserState {
    fn default() -> Self {
        Self {
            is_visible: false,
            current_url: String::new(),
            title: String::new(),
            can_go_back: false,
            can_go_forward: false,
            is_loading: false,
            server_id: None,
            zoom_level: BrowserState::DEFAULT_ZOOM,
        }
    }
}

impl BrowserState {
    /// The zoom factor a fresh page starts with.
    pub const DEFAULT_ZOOM: f64 = 1.0;

    /// The smallest and the largest zoom the menu offers.
    pub const MIN_ZOOM: f64 = 0.5;
    pub const MAX_ZOOM: f64 = 2.0;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum BrowserAction {
    #[serde(rename = "back")]
    Back,
    #[serde(rename = "forward")]
    Forward,
    #[serde(rename = "reload")]
    Reload,
    /// Set the page zoom. The factor travels in the request payload.
    #[serde(rename = "set_zoom")]
    SetZoom,
    /// Print the page through the native print dialog.
    #[serde(rename = "print")]
    Print,
    /// Open the find bar inside the page.
    #[serde(rename = "find")]
    Find,
    /// Drop the cookies, the storage and the caches of the current origin.
    #[serde(rename = "clear_data")]
    ClearBrowsingData,
}

/// Builds the path a browser download is written to.
///
/// WebView2 would drop the file into the system download folder, where the
/// app has no pointer to it and the user cannot tell it apart from the
/// downloads of any other program. The downloads land in `.veron/downloads/`
/// instead, and the browser menu opens that folder.
///
/// The name comes from the network, so it is sanitized: a path separator in
/// it must not escape the downloads directory.
pub fn download_target(
    dir: &std::path::Path,
    url: &str,
    suggested: &std::path::Path,
) -> std::path::PathBuf {
    const FALLBACK: &str = "download.bin";

    let raw = suggested
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| {
            url.split(['?', '#'])
                .next()
                .and_then(|path| path.rsplit('/').next())
                .filter(|segment| !segment.trim().is_empty())
                .unwrap_or(FALLBACK)
                .to_string()
        });

    let safe: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '\0' => '_',
            other => other,
        })
        .collect();
    let safe = if safe.trim().is_empty() {
        FALLBACK.to_string()
    } else {
        safe
    };

    let mut candidate = dir.join(&safe);
    if candidate.exists() {
        let path = std::path::Path::new(&safe);
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| FALLBACK.to_string());
        let extension = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();

        for index in 1..1000 {
            candidate = dir.join(format!("{}-{}{}", stem, index, extension));
            if !candidate.exists() {
                break;
            }
        }
    }
    candidate
}

/// Returns true only for HTTP(S) URLs so child WebView navigation cannot open
/// `file://`, `javascript:`, or OS-handler URIs.
pub fn is_allowed_browser_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowControlAction {
    Drag,
    Minimize,
    ToggleMaximize,
    Close,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BrowserEvent {
    Show {
        url: String,
        bounds: RectDto,
        server_id: Option<String>,
        proxy_port: Option<u16>,
    },
    Hide,
    SetBounds {
        bounds: RectDto,
    },
    Navigate {
        url: String,
        server_id: Option<String>,
        proxy_port: Option<u16>,
    },
    Action {
        action: BrowserAction,
        /// The payload of the action, when it takes one (the zoom factor).
        value: Option<f64>,
    },
    /// The page finished loading. A navigation replaces the document, so the
    /// zoom has to be applied again.
    PageLoaded,
    /// Native frameless window control requested via WebView IPC.
    WindowControl(WindowControlAction),
    /// Restore and focus main window from system tray.
    #[allow(dead_code)]
    TrayShow,
    /// Quit application completely from system tray.
    #[allow(dead_code)]
    TrayQuit,
    /// WebView2 browser/renderer process exited unexpectedly (e.g. external taskkill).
    #[allow(dead_code)]
    WebViewProcessFailed {
        is_child: bool,
        needs_recreate: bool,
    },
    /// Shutdown the desktop shell cleanly (used after triggering an update installer).
    #[allow(dead_code)]
    ShutdownGui,
}

#[cfg(test)]
mod tests {
    use super::sanitize_profile_name;
    use super::{download_target, BrowserAction, BrowserState};

    #[test]
    fn test_sanitize_profile_name_rejects_traversal() {
        assert_eq!(sanitize_profile_name(Some("../../evil")), "evil");
        assert_eq!(sanitize_profile_name(Some("..\\..\\evil")), "evil");
        assert_eq!(sanitize_profile_name(Some("a/b")), "ab");
    }

    #[test]
    fn test_browser_action_deserializes_from_the_wire() {
        assert_eq!(
            serde_json::from_str::<BrowserAction>("\"back\"").unwrap(),
            BrowserAction::Back
        );
        assert_eq!(
            serde_json::from_str::<BrowserAction>("\"set_zoom\"").unwrap(),
            BrowserAction::SetZoom
        );
        assert_eq!(
            serde_json::from_str::<BrowserAction>("\"print\"").unwrap(),
            BrowserAction::Print
        );
        assert_eq!(
            serde_json::from_str::<BrowserAction>("\"clear_data\"").unwrap(),
            BrowserAction::ClearBrowsingData
        );
    }

    #[test]
    fn test_download_target_keeps_the_file_inside_the_directory() {
        let dir = std::env::temp_dir().join("veron_test_downloads");
        let suggested = std::path::Path::new("report.pdf");
        let target = download_target(&dir, "https://example.com/report.pdf", suggested);
        assert_eq!(target.file_name().unwrap(), "report.pdf");
        assert!(target.starts_with(&dir));
    }

    #[test]
    fn test_download_target_strips_the_path_separators() {
        let dir = std::env::temp_dir().join("veron_test_downloads");
        let suggested = std::path::Path::new("../../etc/passwd");
        let target = download_target(&dir, "https://example.com/x", suggested);
        assert!(target.starts_with(&dir), "{:?}", target);
        let name = target.file_name().unwrap().to_string_lossy().to_string();
        assert!(!name.contains('/'), "{}", name);
        assert!(!name.contains('\\'), "{}", name);
    }

    #[test]
    fn test_download_target_falls_back_to_the_url() {
        let dir = std::env::temp_dir().join("veron_test_downloads");
        let target = download_target(
            &dir,
            "https://example.com/files/archive.zip?token=1",
            std::path::Path::new(""),
        );
        assert_eq!(target.file_name().unwrap(), "archive.zip");
    }

    #[test]
    fn test_browser_state_defaults_to_no_zoom() {
        let state = BrowserState::default();
        assert!((state.zoom_level - BrowserState::DEFAULT_ZOOM).abs() < f64::EPSILON);
    }

    #[test]
    fn test_sanitize_profile_name_keeps_safe_ids() {
        assert_eq!(sanitize_profile_name(Some("srv-01_a")), "srv-01_a");
        assert_eq!(sanitize_profile_name(None), "local");
        assert_eq!(sanitize_profile_name(Some("")), "local");
        assert_eq!(sanitize_profile_name(Some("...")), "local");
    }

    #[test]
    fn test_sanitize_profile_name_is_bounded() {
        let long = "a".repeat(500);
        assert_eq!(sanitize_profile_name(Some(&long)).len(), 64);
    }
}
