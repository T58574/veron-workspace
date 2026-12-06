use axum::http::{header, HeaderMap};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub(crate) struct StoredCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
}

static COOKIE_STORE: OnceLock<Mutex<HashMap<String, Vec<StoredCookie>>>> = OnceLock::new();

fn get_cookie_store() -> &'static Mutex<HashMap<String, Vec<StoredCookie>>> {
    COOKIE_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn save_response_cookies(
    server_id: Option<&str>,
    target_url: &reqwest::Url,
    headers: &HeaderMap,
) {
    let key = server_id.unwrap_or("direct");
    let fallback_domain = target_url.host_str().unwrap_or("").to_lowercase();
    let mut store = get_cookie_store().lock();
    let cookie_list = store.entry(key.to_string()).or_default();

    for hv in headers.get_all(header::SET_COOKIE) {
        if let Ok(raw_cookie) = hv.to_str() {
            let parts: Vec<&str> = raw_cookie.split(';').map(|s| s.trim()).collect();
            if parts.is_empty() {
                continue;
            }
            let first_part = parts[0];
            let Some((c_name, c_val)) = first_part.split_once('=') else {
                continue;
            };
            let c_name = c_name.trim();
            let c_val = c_val.trim();
            if c_name.is_empty() {
                continue;
            }

            let mut domain = fallback_domain.clone();
            let mut path = "/".to_string();

            for attr in &parts[1..] {
                if let Some((attr_k, attr_v)) = attr.split_once('=') {
                    let k_lower = attr_k.trim().to_lowercase();
                    let v_trimmed = attr_v.trim();
                    if k_lower == "domain" {
                        let clean_d = v_trimmed.trim_start_matches('.').to_lowercase();
                        if !clean_d.is_empty() {
                            domain = clean_d;
                        }
                    } else if k_lower == "path" && !v_trimmed.is_empty() {
                        path = v_trimmed.to_string();
                    }
                }
            }

            if let Some(existing) = cookie_list
                .iter_mut()
                .find(|c| c.name == c_name && c.domain == domain && c.path == path)
            {
                existing.value = c_val.to_string();
            } else {
                cookie_list.push(StoredCookie {
                    name: c_name.to_string(),
                    value: c_val.to_string(),
                    domain,
                    path,
                });
            }
        }
    }
}

pub(crate) fn get_cookies_for_request(
    server_id: Option<&str>,
    target_url: &reqwest::Url,
) -> Option<String> {
    let key = server_id.unwrap_or("direct");
    let host = target_url.host_str()?.to_lowercase();
    let req_path = target_url.path();

    let store = get_cookie_store().lock();
    let cookie_list = store.get(key)?;

    let mut matched = Vec::new();
    for c in cookie_list {
        let domain_match = host == c.domain || host.ends_with(&format!(".{}", c.domain));
        let path_match = req_path.starts_with(&c.path);
        if domain_match && path_match {
            matched.push(format!("{}={}", c.name, c.value));
        }
    }

    if matched.is_empty() {
        None
    } else {
        Some(matched.join("; "))
    }
}

/// The last proxy target, with the server it was routed through.
type LastProxyTarget = Option<(String, Option<String>)>;

static LAST_PROXY_TARGET: OnceLock<Mutex<LastProxyTarget>> = OnceLock::new();

pub fn set_last_proxy_target(url: &str, server_id: Option<&str>) {
    let cell = LAST_PROXY_TARGET.get_or_init(|| Mutex::new(None));
    *cell.lock() = Some((url.to_string(), server_id.map(|s| s.to_string())));
}

pub fn get_last_proxy_target() -> LastProxyTarget {
    let cell = LAST_PROXY_TARGET.get_or_init(|| Mutex::new(None));
    cell.lock().clone()
}
