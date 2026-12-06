//! The JavaScript bridge of the native browser.
//!
//! The browser pane is a native child webview, so the page lives in its own
//! DOM, outside the React tree. The app cannot reach it with the regular
//! DOM APIs: every command the browser menu offers has to be executed inside
//! the page.
//!
//! The script itself lives in `browser_bridge.js` next to this file: it is
//! injected as an initialization script, so it is present in every document
//! the browser loads, including after a navigation. Keeping it in its own
//! file also lets a real browser engine run it — see
//! `scripts/probe-browser-bridge.mjs`.

/// Injected into every page the native browser loads.
pub const BRIDGE_SCRIPT: &str = include_str!("browser_bridge.js");

/// Applies a zoom factor to the page.
///
/// The page is reloaded on every navigation, so the backend replays the
/// current factor once the new document is ready.
pub fn zoom_script(factor: f64) -> String {
    format!("window.__veron && window.__veron.setZoom({});", factor)
}

/// Drops the caches, the web storage and the cookies of the current origin.
pub const CLEAR_DATA_SCRIPT: &str = "window.__veron && window.__veron.clearBrowsingData();";

/// Opens the native print dialog.
pub const PRINT_SCRIPT: &str = "window.__veron && window.__veron.print();";

/// Opens the find bar inside the page.
pub const OPEN_FIND_SCRIPT: &str = "window.__veron && window.__veron.openFind();";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_zoom_script_carries_the_factor() {
        let script = zoom_script(1.25);
        assert!(script.contains("1.25"), "{}", script);
        assert!(script.starts_with("window.__veron"), "{}", script);
    }

    #[test]
    fn test_bridge_is_idempotent() {
        // The script runs on every navigation, so it has to bail out when the
        // bridge is already there.
        assert!(BRIDGE_SCRIPT.contains("if (window.__veron) return;"));
    }

    #[test]
    fn test_bridge_exposes_the_commands() {
        for command in [
            "setZoom",
            "clearBrowsingData",
            "print",
            "openFind",
            "closeFind",
        ] {
            assert!(
                BRIDGE_SCRIPT.contains(command),
                "the bridge is missing {}",
                command
            );
        }
    }

    #[test]
    fn test_find_bar_skips_the_form_elements() {
        // The text of a form field must not end up inside a highlight.
        assert!(BRIDGE_SCRIPT.contains("'TEXTAREA'"));
        assert!(BRIDGE_SCRIPT.contains("'INPUT'"));
    }
}
