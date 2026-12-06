use crate::server::AppState;
use axum::{
    body::{Body, Bytes},
    extract::State,
    http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
};
use std::time::Duration;

use super::cookies::{
    get_cookies_for_request, get_last_proxy_target, save_response_cookies, set_last_proxy_target,
};
use super::html::{inject_script, parse_proxy_query, rewrite_root_paths};
use super::stealth::{build_stealth_script, is_tracker_or_telemetry};
use super::test_page::browser_test_page_handler;
use super::tunnel::ensure_socks_tunnel;

/// Escapes text for safe interpolation into an HTML document.
///
/// The error page is served from the Veron origin, the same origin as the
/// API — an unescaped URL in the message would be a reflected XSS with
/// access to the browser token cookie.
pub(crate) fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn render_error_page(title: &str, message: &str) -> Response {
    let html = format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>Veron Browser - Connection Error</title><style>body{{margin:0;background:#0d0e12;color:#f4f4f5;font-family:system-ui,-apple-system,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;text-align:center}}.card{{background:rgba(255,255,255,0.03);border:1px solid rgba(255,255,255,0.08);border-radius:16px;padding:32px 40px;max-width:480px;box-shadow:0 8px 32px rgba(0,0,0,0.4)}}h2{{margin:0 0 12px;font-size:16px;font-weight:600;color:#f59e0b}}p{{margin:0 0 20px;font-size:13px;color:#a1a1aa;line-height:1.5;word-break:break-all}}button{{padding:8px 16px;background:#3b82f6;color:#fff;border:none;border-radius:8px;font-size:12px;font-weight:600;cursor:pointer}}button:hover{{background:#2563eb}}</style></head><body><div class="card"><h2>{}</h2><p>{}</p><button onclick="window.parent.postMessage({{type:'OPEN_EXTERNAL'}}, '*')">Открыть во внешнем браузере</button></div></body></html>"#,
        escape_html(title),
        escape_html(message)
    );

    let mut resp = Response::new(Body::from(html));
    *resp.status_mut() = StatusCode::BAD_GATEWAY;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    resp
}

pub async fn execute_proxy_request(
    state: &AppState,
    target_url: &str,
    server_id: Option<&str>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
    is_main_document: bool,
) -> Response {
    let trimmed = target_url.trim();
    if trimmed.is_empty() {
        return render_error_page("Empty URL", "No target URL specified for browser proxy.");
    }

    let raw_url = if trimmed.contains("://") {
        trimmed.to_string()
    } else if trimmed.starts_with("localhost") || trimmed.starts_with("127.0.0.1") {
        format!("http://{}", trimmed)
    } else {
        format!("https://{}", trimmed)
    };

    let Ok(parsed_url) = reqwest::Url::parse(&raw_url) else {
        return render_error_page("Invalid URL", &format!("Cannot parse URL: {}", raw_url));
    };

    if parsed_url.scheme() != "http" && parsed_url.scheme() != "https" {
        return render_error_page(
            "Unsupported Protocol",
            "Only http:// and https:// URLs are supported.",
        );
    }

    // Drop telemetry, analytics, and tracker requests immediately with 204 No Content
    if is_tracker_or_telemetry(&parsed_url) {
        let mut resp = Response::new(Body::empty());
        *resp.status_mut() = StatusCode::NO_CONTENT;
        return resp;
    }

    // Directly serve internal test suite regardless of host/port/proxy
    if parsed_url.path() == "/api/browser/test" {
        let uri = axum::http::Uri::try_from(&raw_url).unwrap_or_default();
        return browser_test_page_handler(uri).await;
    }

    let client_builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30));

    let is_local_target =
        parsed_url.host_str() == Some("localhost") || parsed_url.host_str() == Some("127.0.0.1");

    let client = if let Some(sid) = server_id {
        if is_local_target {
            // Local dev servers on user machine bypass remote SOCKS5 proxy
            match client_builder.build() {
                Ok(c) => c,
                Err(e) => return render_error_page("Client Error", &e.to_string()),
            }
        } else if let Some(srv) = state.manager.get_server(sid) {
            let srv_name = srv.name.clone();
            match ensure_socks_tunnel(srv).await {
                Ok(socks_port) => {
                    let proxy_url = format!("socks5h://127.0.0.1:{}", socks_port);
                    match reqwest::Proxy::all(&proxy_url) {
                        Ok(proxy) => match client_builder.proxy(proxy).build() {
                            Ok(c) => c,
                            Err(e) => return render_error_page("Proxy Error", &e.to_string()),
                        },
                        Err(e) => return render_error_page("Proxy Error", &e.to_string()),
                    }
                }
                Err(err) => {
                    return render_error_page(
                        "SSH Tunnel Failure",
                        &format!("Could not connect to {}: {}", srv_name, err),
                    );
                }
            }
        } else {
            match client_builder.build() {
                Ok(c) => c,
                Err(e) => return render_error_page("Client Error", &e.to_string()),
            }
        }
    } else {
        match client_builder.build() {
            Ok(c) => c,
            Err(e) => return render_error_page("Client Error", &e.to_string()),
        }
    };

    let reqwest_method =
        reqwest::Method::from_bytes(method.as_str().as_bytes()).unwrap_or(reqwest::Method::GET);

    let mut current_url = raw_url.clone();
    let mut current_method = reqwest_method;
    let mut current_body = body;
    let mut redirect_count = 0;
    let max_redirects = 5;

    let res = loop {
        let Ok(parsed_current) = reqwest::Url::parse(&current_url) else {
            return render_error_page("Invalid URL", &format!("Cannot parse URL: {}", current_url));
        };

        let mut req = client.request(current_method.clone(), &current_url);

        // Forward safe client headers, filtering out hop-by-hop and browser-internal headers
        for (k, v) in headers.iter() {
            let name = k.as_str().to_lowercase();
            if name == "host"
                || name == "content-length"
                || name == "connection"
                || name == "accept-encoding"
                || name == "user-agent"
                || name == "referer"
                || name == "origin"
                || name == "cookie"
                || name.starts_with("sec-")
            {
                continue;
            }
            req = req.header(k.clone(), v.clone());
        }

        // Modern desktop Chrome headers to pass Cloudflare, YouTube, and Google bot-checks
        req = req.header(
            header::USER_AGENT,
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36",
        );
        req = req.header(
            header::ACCEPT,
            "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8",
        );
        req = req.header(header::ACCEPT_LANGUAGE, "en-US,en;q=0.9");
        req = req.header(
            "Sec-Ch-Ua",
            "\"Chromium\";v=\"128\", \"Not;A=Brand\";v=\"24\", \"Google Chrome\";v=\"128\"",
        );
        req = req.header("Sec-Ch-Ua-Mobile", "?0");
        req = req.header("Sec-Ch-Ua-Platform", "\"Windows\"");
        req = req.header(
            "Sec-Fetch-Dest",
            if is_main_document {
                "document"
            } else {
                "empty"
            },
        );
        req = req.header(
            "Sec-Fetch-Mode",
            if is_main_document { "navigate" } else { "cors" },
        );
        req = req.header("Sec-Fetch-Site", "none");
        req = req.header("Sec-Fetch-User", "?1");
        req = req.header("Upgrade-Insecure-Requests", "1");
        req = req.header(header::REFERER, parsed_current.as_str());
        req = req.header(
            header::ORIGIN,
            parsed_current.origin().ascii_serialization(),
        );

        // Attach saved in-memory cookies matching domain and path
        if let Some(cookie_hdr) = get_cookies_for_request(server_id, &parsed_current) {
            if let Ok(c_val) = HeaderValue::from_str(&cookie_hdr) {
                req = req.header(header::COOKIE, c_val);
            }
        }

        if !current_body.is_empty() {
            req = req.body(current_body.clone());
        }

        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                return render_error_page(
                    "Unable to Reach Target",
                    &format!("Target address {} failed to respond: {}", current_url, e),
                );
            }
        };

        // Save Set-Cookie from this response hop
        save_response_cookies(server_id, resp.url(), resp.headers());

        // Check for HTTP redirection (301, 302, 303, 307, 308)
        let status = resp.status();
        if status.is_redirection() && redirect_count < max_redirects {
            if let Some(loc) = resp
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
            {
                if let Ok(next_url) = resp.url().join(loc) {
                    redirect_count += 1;
                    current_url = next_url.to_string();
                    if status == StatusCode::SEE_OTHER
                        || status == StatusCode::FOUND
                        || status == StatusCode::MOVED_PERMANENTLY
                    {
                        current_method = reqwest::Method::GET;
                        current_body = Bytes::new();
                    }
                    continue;
                }
            }
        }

        break resp;
    };

    let status = res.status();
    let res_headers = res.headers().clone();
    let final_url = res.url().to_string();

    if is_main_document {
        set_last_proxy_target(&final_url, server_id);
    }

    let content_type = res_headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let is_html = content_type.to_lowercase().contains("text/html");

    // Downstream response headers: strip ALL hop-by-hop, content-encoding, and framing restrictions
    let mut response_headers = HeaderMap::new();
    for (k, v) in res_headers.iter() {
        let name = k.as_str().to_lowercase();
        let is_hop_by_hop = name == "connection"
            || name == "keep-alive"
            || name == "proxy-authenticate"
            || name == "proxy-authorization"
            || name == "te"
            || name == "trailer"
            || name == "transfer-encoding"
            || name == "upgrade"
            || name == "content-length"
            || name == "content-encoding"
            || name == "x-frame-options"
            || name == "content-security-policy"
            || name == "content-security-policy-report-only"
            || name == "cross-origin-opener-policy"
            || name == "cross-origin-embedder-policy"
            || name == "cross-origin-resource-policy"
            || name == "referrer-policy"
            || name == "set-cookie";
        if is_hop_by_hop {
            continue;
        }
        if let Ok(header_name) = HeaderName::from_bytes(k.as_ref()) {
            response_headers.append(header_name, v.clone());
        }
    }

    response_headers.insert(
        HeaderName::from_static("access-control-allow-origin"),
        HeaderValue::from_static("*"),
    );
    response_headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("unsafe-url"),
    );

    if !state.auth_token.is_empty() {
        if let Ok(cookie_val) = HeaderValue::from_str(&format!(
            "veron_browser_token={}; Path=/api/browser/; SameSite=Lax; HttpOnly",
            state.auth_token
        )) {
            response_headers.insert(header::SET_COOKIE, cookie_val);
        }
    }

    match res.bytes().await {
        Ok(bytes) => {
            if is_main_document && is_html && bytes.len() <= 10 * 1024 * 1024 {
                let html_rewritten =
                    rewrite_root_paths(&bytes, &final_url, server_id, Some(&state.auth_token));
                let script_injection =
                    build_stealth_script(&final_url, server_id, Some(&state.auth_token));
                let final_body = inject_script(&html_rewritten, script_injection.as_bytes());

                let mut resp = Response::new(Body::from(final_body));
                *resp.status_mut() = status;
                *resp.headers_mut() = response_headers;
                resp.headers_mut().insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("text/html; charset=utf-8"),
                );
                resp
            } else {
                let mut resp = Response::new(Body::from(bytes));
                *resp.status_mut() = status;
                *resp.headers_mut() = response_headers;
                resp
            }
        }
        Err(e) => render_error_page("Streaming Error", &e.to_string()),
    }
}

#[allow(dead_code)]
pub async fn proxy_subresource(
    state: &AppState,
    target_url: &str,
    server_id: Option<&str>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    execute_proxy_request(state, target_url, server_id, method, headers, body, false).await
}

pub async fn browser_proxy_handler(
    State(state): State<AppState>,
    uri: axum::http::Uri,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let (mut target_url, mut server_id) = parse_proxy_query(uri.query().unwrap_or_default());

    // Robust Fallback: If target_url is empty (e.g. GET form submission or relative URL query)
    if target_url.trim().is_empty() {
        let mut base_candidate = None;
        if let Some(referer) = headers.get(header::REFERER).and_then(|v| v.to_str().ok()) {
            if let Ok(ref_url) = reqwest::Url::parse(referer) {
                for (k, v) in ref_url.query_pairs() {
                    if k == "url" {
                        base_candidate = Some(v.into_owned());
                    } else if k == "server_id" && server_id.is_none() {
                        server_id = Some(v.into_owned());
                    }
                }
            }
        }

        if base_candidate.is_none() {
            if let Some((last_url, last_sid)) = get_last_proxy_target() {
                base_candidate = Some(last_url);
                if server_id.is_none() {
                    server_id = last_sid;
                }
            }
        }

        if let Some(base_str) = base_candidate {
            if let Ok(mut base) = reqwest::Url::parse(&base_str) {
                if let Some(q) = uri.query() {
                    if !q.is_empty() {
                        base.set_query(Some(q));
                    }
                }
                target_url = base.to_string();
            }
        }
    }

    execute_proxy_request(
        &state,
        &target_url,
        server_id.as_deref(),
        method,
        headers,
        body,
        true,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::escape_html;

    #[test]
    fn test_escape_html_neutralises_markup() {
        assert_eq!(
            escape_html(r#"<script>alert(1)</script>"#),
            "&lt;script&gt;alert(1)&lt;/script&gt;"
        );
        assert_eq!(escape_html("a & b"), "a &amp; b");
        assert_eq!(escape_html(r#"say "hi""#), "say &quot;hi&quot;");
        assert_eq!(escape_html("it's"), "it&#39;s");
    }

    #[test]
    fn test_escape_html_keeps_plain_text() {
        assert_eq!(
            escape_html("https://example.com/path"),
            "https://example.com/path"
        );
        assert_eq!(escape_html(""), "");
    }

    #[test]
    fn test_escape_html_cannot_break_out_of_an_attribute() {
        let payload = r#"" onload="alert(1)" x="#;
        let escaped = escape_html(payload);
        // A raw quote would terminate the attribute; `=` on its own is inert.
        assert!(!escaped.contains('"'));
        assert!(!escaped.contains('\''));
        assert!(escaped.contains("&quot;"));
    }
}
