//! Desktop GUI shell events (window chrome controls, tray, and WebView recovery).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowControlAction {
    Drag,
    Minimize,
    ToggleMaximize,
    Close,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BrowserEvent {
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
