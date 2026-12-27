//! Windows UI Automation tree inspection, click-by-id / live InvokePattern
//! clicking, and ValuePattern / typing input.

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
#[cfg(not(windows))]
use tokio::sync::watch;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiItem {
    pub id: usize,
    pub role: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aid: Option<String>,
    pub rect: [i32; 4], // [x, y, w, h]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiSnapshot {
    pub hwnd: i64,
    pub items: Vec<UiItem>,
}

static UI_CACHE: OnceLock<Mutex<Option<UiSnapshot>>> = OnceLock::new();

fn ui_cache() -> &'static Mutex<Option<UiSnapshot>> {
    UI_CACHE.get_or_init(|| Mutex::new(None))
}

pub fn format_compact(snap: &UiSnapshot) -> String {
    let mut out = format!("hwnd={}\n", snap.hwnd);
    for it in &snap.items {
        let [x, y, w, h] = it.rect;
        if let Some(ref aid) = it.aid {
            out.push_str(&format!(
                "#{} {} \"{}\" aid={} [{},{},{},{}]\n",
                it.id, it.role, it.name, aid, x, y, w, h
            ));
        } else {
            out.push_str(&format!(
                "#{} {} \"{}\" [{},{},{},{}]\n",
                it.id, it.role, it.name, x, y, w, h
            ));
        }
    }
    out
}

pub fn load_cached_state() -> Result<UiSnapshot, String> {
    ui_cache()
        .lock()
        .clone()
        .ok_or_else(|| "No cached UI tree snapshot; call /api/control/ui-tree first".to_string())
}

#[cfg(windows)]
mod win {
    use super::{load_cached_state, ui_cache, UiItem, UiSnapshot};
    use crate::control::input::{mouse_click, send_hotkey, type_text, MouseButton};
    use tokio::sync::watch;
    use windows::core::Interface;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
        IUIAutomationValuePattern, TreeScope_Descendants, UIA_ButtonControlTypeId,
        UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId, UIA_DocumentControlTypeId,
        UIA_EditControlTypeId, UIA_HyperlinkControlTypeId, UIA_InvokePatternId,
        UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId, UIA_RadioButtonControlTypeId,
        UIA_TabItemControlTypeId, UIA_TextControlTypeId, UIA_ValuePatternId,
    };
    use windows_sys::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };

    /// Restores the caller thread's DPI awareness context when dropped so UIA
    /// bounding rectangles match the physical coordinates used by screen capture
    /// and mouse input on scaled monitors (e.g. 1.25x / 1.5x).
    struct ThreadDpiGuard(DPI_AWARENESS_CONTEXT);

    impl ThreadDpiGuard {
        fn enter() -> Self {
            unsafe {
                Self(SetThreadDpiAwarenessContext(
                    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                ))
            }
        }
    }

    impl Drop for ThreadDpiGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }

    fn ensure_com() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
    }

    fn create_uia() -> Result<IUIAutomation, String> {
        ensure_com();
        unsafe {
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("CoCreateInstance CUIAutomation failed: {}", e))
        }
    }

    fn short_role(ctrl_type: i32) -> Option<&'static str> {
        match ctrl_type {
            x if x == UIA_ButtonControlTypeId.0 => Some("btn"),
            x if x == UIA_EditControlTypeId.0 => Some("edit"),
            x if x == UIA_ComboBoxControlTypeId.0 => Some("combo"),
            x if x == UIA_CheckBoxControlTypeId.0 => Some("check"),
            x if x == UIA_RadioButtonControlTypeId.0 => Some("radio"),
            x if x == UIA_HyperlinkControlTypeId.0 => Some("link"),
            x if x == UIA_ListItemControlTypeId.0 => Some("item"),
            x if x == UIA_MenuItemControlTypeId.0 => Some("menu"),
            x if x == UIA_TabItemControlTypeId.0 => Some("tab"),
            x if x == UIA_DocumentControlTypeId.0 => Some("doc"),
            _ => None,
        }
    }

    fn all_role(ctrl_type: i32) -> Option<&'static str> {
        short_role(ctrl_type).or(if ctrl_type == UIA_TextControlTypeId.0 {
            Some("text")
        } else {
            None
        })
    }

    pub fn dump_ui_tree(
        hwnd_raw: i64,
        include_text: bool,
        filter: Option<&str>,
        limit: usize,
    ) -> Result<UiSnapshot, String> {
        let _dpi = ThreadDpiGuard::enter();
        let hwnd = HWND(hwnd_raw as isize as *mut std::ffi::c_void);
        let uia = create_uia()?;
        let root = unsafe {
            uia.ElementFromHandle(hwnd)
                .map_err(|e| format!("ElementFromHandle failed: {}", e))?
        };
        let cond = unsafe {
            uia.CreateTrueCondition()
                .map_err(|e| format!("CreateTrueCondition failed: {}", e))?
        };
        let arr = unsafe {
            root.FindAll(TreeScope_Descendants, &cond)
                .map_err(|e| format!("FindAll failed: {}", e))?
        };
        let len = unsafe { arr.Length().unwrap_or(0) };
        let needle = filter.map(|s| s.to_lowercase());
        let cap = limit.clamp(1, 500);
        let mut items = Vec::new();

        for i in 0..len {
            if items.len() >= cap {
                break;
            }
            let Ok(el) = (unsafe { arr.GetElement(i) }) else {
                continue;
            };
            let offscreen = unsafe {
                el.CurrentIsOffscreen()
                    .map(|b| b.as_bool())
                    .unwrap_or(false)
            };
            if offscreen {
                continue;
            }
            let Ok(ctype) = (unsafe { el.CurrentControlType() }) else {
                continue;
            };
            let Some(role) = (if include_text {
                all_role(ctype.0)
            } else {
                short_role(ctype.0)
            }) else {
                continue;
            };
            let Ok(r) = (unsafe { el.CurrentBoundingRectangle() }) else {
                continue;
            };
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            if w <= 1 || h <= 1 {
                continue;
            }
            let name = unsafe {
                el.CurrentName()
                    .map(|b| b.to_string().trim().replace('\n', " "))
                    .unwrap_or_default()
            };
            let aid_raw = unsafe {
                el.CurrentAutomationId()
                    .map(|b| b.to_string().trim().to_string())
                    .unwrap_or_default()
            };
            if role == "text" && name.is_empty() {
                continue;
            }
            if let Some(ref nd) = needle {
                let match_name = name.to_lowercase().contains(nd);
                let match_aid = aid_raw.to_lowercase().contains(nd);
                let match_role = role.contains(nd.as_str());
                if !match_name && !match_aid && !match_role {
                    continue;
                }
            }
            let id = items.len();
            items.push(UiItem {
                id,
                role: role.to_string(),
                name: if name.chars().count() > 80 {
                    let mut s: String = name.chars().take(77).collect();
                    s.push_str("...");
                    s
                } else {
                    name
                },
                aid: if aid_raw.is_empty() {
                    None
                } else {
                    Some(aid_raw)
                },
                rect: [r.left, r.top, w, h],
            });
        }

        let snap = UiSnapshot {
            hwnd: hwnd_raw,
            items,
        };
        *ui_cache().lock() = Some(snap.clone());
        Ok(snap)
    }

    fn find_matching_element(
        hwnd_raw: i64,
        name: Option<&str>,
        aid: Option<&str>,
        role_filter: Option<&str>,
    ) -> Result<IUIAutomationElement, String> {
        let hwnd = HWND(hwnd_raw as isize as *mut std::ffi::c_void);
        let uia = create_uia()?;
        let root = unsafe {
            uia.ElementFromHandle(hwnd)
                .map_err(|e| format!("ElementFromHandle failed: {}", e))?
        };
        let cond = unsafe {
            uia.CreateTrueCondition()
                .map_err(|e| format!("CreateTrueCondition failed: {}", e))?
        };
        let arr = unsafe {
            root.FindAll(TreeScope_Descendants, &cond)
                .map_err(|e| format!("FindAll failed: {}", e))?
        };
        let len = unsafe { arr.Length().unwrap_or(0) };
        let name_l = name.map(|s| s.to_lowercase());
        let aid_l = aid.map(|s| s.to_lowercase());
        let role_l = role_filter.map(|s| s.to_lowercase());

        for i in 0..len {
            let Ok(el) = (unsafe { arr.GetElement(i) }) else {
                continue;
            };
            let offscreen = unsafe {
                el.CurrentIsOffscreen()
                    .map(|b| b.as_bool())
                    .unwrap_or(false)
            };
            if offscreen {
                continue;
            }
            let Ok(ctype) = (unsafe { el.CurrentControlType() }) else {
                continue;
            };
            let r_name = all_role(ctype.0).unwrap_or("");
            if let Some(ref rf) = role_l {
                if r_name != rf.as_str() {
                    continue;
                }
            }
            if let Some(ref a) = aid_l {
                let ea = unsafe {
                    el.CurrentAutomationId()
                        .map(|b| b.to_string().to_lowercase())
                        .unwrap_or_default()
                };
                if ea != *a {
                    continue;
                }
            }
            if let Some(ref n) = name_l {
                let en = unsafe {
                    el.CurrentName()
                        .map(|b| b.to_string().to_lowercase())
                        .unwrap_or_default()
                };
                if !en.contains(n.as_str()) {
                    continue;
                }
            }
            return Ok(el);
        }
        Err("UI element not found".to_string())
    }

    pub fn ui_click_by_id(id: usize, double: bool, button: &str) -> Result<UiItem, String> {
        let snap = load_cached_state()?;
        let item = snap
            .items
            .into_iter()
            .find(|i| i.id == id)
            .ok_or_else(|| format!("Cached UI item #{} not found", id))?;
        let cx = item.rect[0] + item.rect[2] / 2;
        let cy = item.rect[1] + item.rect[3] / 2;
        let btn = MouseButton::parse(button)?;
        mouse_click(cx, cy, btn, double)?;
        Ok(item)
    }

    pub fn ui_click_live(
        hwnd_raw: i64,
        name: Option<&str>,
        aid: Option<&str>,
        role: Option<&str>,
        invoke_only: bool,
    ) -> Result<[i32; 4], String> {
        let _dpi = ThreadDpiGuard::enter();
        let el = find_matching_element(hwnd_raw, name, aid, role)?;
        let r = unsafe {
            el.CurrentBoundingRectangle()
                .map_err(|e| format!("Bounding rectangle failed: {}", e))?
        };
        let rect = [r.left, r.top, r.right - r.left, r.bottom - r.top];

        if let Ok(unk) = unsafe { el.GetCurrentPattern(UIA_InvokePatternId) } {
            if let Ok(inv) = unk.cast::<IUIAutomationInvokePattern>() {
                if unsafe { inv.Invoke() }.is_ok() {
                    return Ok(rect);
                }
            }
        }
        if invoke_only {
            return Err("Element does not support InvokePattern".to_string());
        }
        mouse_click(
            rect[0] + rect[2] / 2,
            rect[1] + rect[3] / 2,
            MouseButton::Left,
            false,
        )?;
        Ok(rect)
    }

    pub fn ui_set_value(
        hwnd_raw: i64,
        id: Option<usize>,
        name: Option<&str>,
        aid: Option<&str>,
        value: &str,
        kill_rx: &watch::Receiver<u64>,
    ) -> Result<String, String> {
        let _dpi = ThreadDpiGuard::enter();
        if let Some(target_id) = id {
            let item = ui_click_by_id(target_id, false, "left")?;
            std::thread::sleep(std::time::Duration::from_millis(30));
            send_hotkey(&["ctrl".to_string(), "a".to_string()], 0, kill_rx)?;
            type_text(value, kill_rx)?;
            return Ok(format!("Typed into #{} ({})", target_id, item.name));
        }

        let el = find_matching_element(hwnd_raw, name, aid, None)?;
        if let Ok(unk) = unsafe { el.GetCurrentPattern(UIA_ValuePatternId) } {
            if let Ok(vp) = unk.cast::<IUIAutomationValuePattern>() {
                let bs = windows::core::BSTR::from(value);
                if unsafe { vp.SetValue(&bs) }.is_ok() {
                    return Ok("Set via ValuePattern".to_string());
                }
            }
        }
        if let Ok(r) = unsafe { el.CurrentBoundingRectangle() } {
            mouse_click(
                (r.left + r.right) / 2,
                (r.top + r.bottom) / 2,
                MouseButton::Left,
                false,
            )?;
            std::thread::sleep(std::time::Duration::from_millis(30));
            send_hotkey(&["ctrl".to_string(), "a".to_string()], 0, kill_rx)?;
            type_text(value, kill_rx)?;
            return Ok("Typed via focus fallback".to_string());
        }
        Err("Cannot set value on UI element".to_string())
    }
}

#[cfg(windows)]
pub use win::{dump_ui_tree, ui_click_by_id, ui_click_live, ui_set_value};

#[cfg(not(windows))]
pub fn dump_ui_tree(
    _hwnd_raw: i64,
    _include_text: bool,
    _filter: Option<&str>,
    _limit: usize,
) -> Result<UiSnapshot, String> {
    Err("UI Automation is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn ui_click_by_id(_id: usize, _double: bool, _button: &str) -> Result<UiItem, String> {
    Err("UI Automation is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn ui_click_live(
    _hwnd_raw: i64,
    _name: Option<&str>,
    _aid: Option<&str>,
    _role: Option<&str>,
    _invoke_only: bool,
) -> Result<[i32; 4], String> {
    Err("UI Automation is currently supported only on Windows".to_string())
}

#[cfg(not(windows))]
pub fn ui_set_value(
    _hwnd_raw: i64,
    _id: Option<usize>,
    _name: Option<&str>,
    _aid: Option<&str>,
    _value: &str,
    _kill_rx: &watch::Receiver<u64>,
) -> Result<String, String> {
    Err("UI Automation is currently supported only on Windows".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_compact_ui_snapshot() {
        let snap = UiSnapshot {
            hwnd: 42,
            items: vec![
                UiItem {
                    id: 0,
                    role: "btn".to_string(),
                    name: "Save".to_string(),
                    aid: Some("btnSave".to_string()),
                    rect: [10, 20, 80, 30],
                },
                UiItem {
                    id: 1,
                    role: "edit".to_string(),
                    name: "Title".to_string(),
                    aid: None,
                    rect: [10, 60, 200, 28],
                },
            ],
        };
        let text = format_compact(&snap);
        assert!(text.contains("hwnd=42"));
        assert!(text.contains("#0 btn \"Save\" aid=btnSave [10,20,80,30]"));
        assert!(text.contains("#1 edit \"Title\" [10,60,200,28]"));
    }
}
