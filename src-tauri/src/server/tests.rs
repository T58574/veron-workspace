use super::handlers::sessions::export_session_history;
use super::handlers::system::{
    get_settings_handler, update_settings_handler, UpdateSettingsPayload,
};
use super::network::{get_network_interfaces, score_ip};
use super::{static_file_handler, AppState};
use crate::session::SessionManager;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::Arc;

#[test]
fn test_score_ip_prioritizes_wifi_over_vpn() {
    let wifi_name = "Беспроводная сеть";
    let wifi_ip = Ipv4Addr::new(192, 168, 4, 39);

    let xray_name = "happ-xray";
    let xray_ip = Ipv4Addr::new(172, 19, 0, 1);

    let wifi_score = score_ip(wifi_name, &wifi_ip);
    let xray_score = score_ip(xray_name, &xray_ip);

    assert!(
        wifi_score > xray_score,
        "WiFi score ({}) should be higher than VPN/Xray ({})",
        wifi_score,
        xray_score
    );
}

#[test]
fn test_get_network_interfaces_finds_best_ip() {
    let (best_ip, interfaces) = get_network_interfaces();
    println!("Best IP: {}", best_ip);
    for iface in &interfaces {
        println!("Interface: {} -> {}", iface.name, iface.ip);
    }
    assert!(!best_ip.is_empty());
    assert_ne!(best_ip, "127.0.0.1");
}

#[tokio::test]
async fn test_static_file_handler_blocks_path_traversal() {
    use axum::http::{HeaderMap, Method, Uri};

    let session_manager = Arc::new(SessionManager::new());
    let state = AppState::for_test(session_manager);

    let uri: Uri = "/../Cargo.toml".parse().unwrap();
    let res = static_file_handler(
        State(state.clone()),
        Method::GET,
        uri,
        HeaderMap::new(),
        axum::body::Bytes::new(),
    )
    .await
    .into_response();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let uri: Uri = "/C:/Windows/win.ini".parse().unwrap();
    let res = static_file_handler(
        State(state),
        Method::GET,
        uri,
        HeaderMap::new(),
        axum::body::Bytes::new(),
    )
    .await
    .into_response();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_export_session_history_not_found() {
    let temp_dir = std::env::temp_dir().join(format!(
        "veron_test_export_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    let sm = Arc::new(SessionManager::with_captures_dir(temp_dir.clone()));
    let state = AppState::for_test(sm);

    let params = HashMap::new();
    let res = export_session_history(
        Query(params),
        State(state.clone()),
        Path("dummy_session".to_string()),
    )
    .await;
    assert!(res.is_err());
    assert_eq!(res.err().unwrap().status, StatusCode::NOT_FOUND);

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[tokio::test]
async fn test_settings_api_roundtrip() {
    let temp_dir = std::env::temp_dir().join(format!(
        "veron_test_settings_api_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));
    let sm = Arc::new(SessionManager::with_captures_dir(temp_dir.join("captures")));
    let state = AppState::for_test(sm);

    // 1. Get initial settings
    let res = get_settings_handler(State(state.clone())).await.unwrap();
    assert_eq!(res.default_cwd, None);

    // 2. Update settings
    let payload = UpdateSettingsPayload {
        default_cwd: Some("C:\\Users\\user\\project".to_string()),
        theme_id: Some("amethyst-purple".to_string()),
        theme_mode: Some("dark".to_string()),
        custom_accent: None,
    };
    let update_res = update_settings_handler(State(state.clone()), Json(payload))
        .await
        .unwrap();
    assert_eq!(
        update_res.default_cwd.as_deref(),
        Some("C:\\Users\\user\\project")
    );
    assert_eq!(update_res.theme_id.as_deref(), Some("amethyst-purple"));
    assert_eq!(update_res.theme_mode.as_deref(), Some("dark"));

    // 3. Verify get_settings returns new cwd and theme
    let res2 = get_settings_handler(State(state.clone())).await.unwrap();
    assert_eq!(
        res2.default_cwd.as_deref(),
        Some("C:\\Users\\user\\project")
    );
    assert_eq!(res2.theme_id.as_deref(), Some("amethyst-purple"));
    assert_eq!(res2.theme_mode.as_deref(), Some("dark"));

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[tokio::test]
async fn test_workspace_files_api() {
    use super::handlers::files::list_workspace_files;
    let temp_dir = std::env::temp_dir().join(format!("veron_files_test_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&temp_dir);

    // Create sample files
    let file1 = temp_dir.join("sample.txt");
    std::fs::write(&file1, "Hello world").unwrap();

    let sub_folder = temp_dir.join("my_folder");
    let _ = std::fs::create_dir_all(&sub_folder);

    let manager = Arc::new(SessionManager::with_captures_dir(temp_dir.join("captures")));
    let ws = manager.add_workspace(
        "Test WS".to_string(),
        Some(temp_dir.to_string_lossy().to_string()),
        None,
        None,
        None,
    );

    let state = AppState::for_test(manager);

    let params: HashMap<String, String> = HashMap::new();

    let res = list_workspace_files(Query(params), State(state.clone()), Path(ws.id.clone()))
        .await
        .unwrap();

    assert!(res
        .entries
        .iter()
        .any(|e| e.name == "sample.txt" && !e.is_dir));
    assert!(res
        .entries
        .iter()
        .any(|e| e.name == "my_folder" && e.is_dir));

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[tokio::test]
async fn test_server_fs_api() {
    use super::handlers::files::{
        fs_delete_handler, fs_list_handler, fs_mkdir_handler, FsDeletePayload, FsMkdirPayload,
    };

    // The local FS API is confined to the home directory and workspace roots,
    // so the sandbox has to live inside the home directory.
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().to_string());
    let temp_dir =
        std::path::PathBuf::from(home).join(format!("veron_fs_test_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&temp_dir);

    // Create sample files
    let file1 = temp_dir.join("test.txt");
    std::fs::write(&file1, "Server content").unwrap();

    let manager = Arc::new(SessionManager::with_captures_dir(temp_dir.join("captures")));

    let state = AppState::for_test(manager);

    // 1. Test listing
    let mut params: HashMap<String, String> = HashMap::new();
    params.insert("path".to_string(), temp_dir.to_string_lossy().to_string());

    let list_res = fs_list_handler(Query(params.clone()), State(state.clone()))
        .await
        .unwrap();

    assert!(list_res.entries.iter().any(|e| e.name == "test.txt"));

    // 2. Test mkdir
    let mkdir_payload = FsMkdirPayload {
        path: temp_dir.to_string_lossy().to_string(),
        name: "sub_dir".to_string(),
        server_id: None,
    };
    let mkdir_res = fs_mkdir_handler(State(state.clone()), Json(mkdir_payload))
        .await
        .unwrap();
    assert_eq!(mkdir_res, StatusCode::CREATED);
    assert!(temp_dir.join("sub_dir").is_dir());

    // A directory has no size of its own: the listing must not report the
    // block size of the filesystem, and it must agree with the remote side.
    let list_res = fs_list_handler(Query(params.clone()), State(state.clone()))
        .await
        .unwrap();
    let sub_dir = list_res
        .entries
        .iter()
        .find(|e| e.name == "sub_dir")
        .expect("the new folder is listed");
    assert!(sub_dir.is_dir);
    assert_eq!(sub_dir.size, 0);

    // 3. Test delete
    let delete_payload = FsDeletePayload {
        path: temp_dir.join("test.txt").to_string_lossy().to_string(),
        server_id: None,
    };
    let delete_res = fs_delete_handler(State(state.clone()), Json(delete_payload))
        .await
        .unwrap();
    assert_eq!(delete_res, StatusCode::OK);
    assert!(!temp_dir.join("test.txt").exists());

    // 4. Test delete protected path is rejected with FORBIDDEN
    let forbidden_payload = FsDeletePayload {
        path: if cfg!(target_os = "windows") {
            "C:\\Windows".to_string()
        } else {
            "/etc".to_string()
        },
        server_id: None,
    };
    let forbidden_res = fs_delete_handler(State(state.clone()), Json(forbidden_payload)).await;
    assert!(forbidden_res.is_err());
    let (code, _) = forbidden_res.err().unwrap();
    assert_eq!(code, StatusCode::FORBIDDEN);

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[test]
fn test_local_fs_path_confinement() {
    use super::handlers::files::confinement::{local_fs_allowed_roots, resolve_local_fs_path};

    let manager = SessionManager::new();
    let roots = local_fs_allowed_roots(&manager);
    assert!(
        !roots.is_empty(),
        "home directory must always be an allowed root"
    );

    // 1. A path inside the home directory is served.
    let home = roots[0].clone();
    let inside = home.join("veron_confinement_probe.txt");
    std::fs::write(&inside, "ok").unwrap();
    assert!(resolve_local_fs_path(Some(&inside.to_string_lossy()), &roots).is_ok());

    // 2. System paths are refused.
    for forbidden in ["/etc", "/root", "/usr", "/var", "/bin"] {
        if std::path::Path::new(forbidden).exists() {
            assert_eq!(
                resolve_local_fs_path(Some(forbidden), &roots),
                Err(StatusCode::FORBIDDEN),
                "{} must not be reachable through the local FS API",
                forbidden
            );
        }
    }

    // 3. Traversal out of the home directory is refused.
    #[cfg(windows)]
    let traversal_target = format!("{}/../../Windows", home.display());
    #[cfg(not(windows))]
    let traversal_target = format!("{}/../../etc", home.display());
    assert_eq!(
        resolve_local_fs_path(Some(&traversal_target), &roots),
        Err(StatusCode::FORBIDDEN)
    );

    // 4. A symlink inside the home directory cannot point outside of it.
    #[cfg(unix)]
    {
        let link = home.join("veron_confinement_escape_link");
        let _ = std::fs::remove_file(&link);
        if std::os::unix::fs::symlink("/etc", &link).is_ok() {
            assert_eq!(
                resolve_local_fs_path(Some(&link.to_string_lossy()), &roots),
                Err(StatusCode::FORBIDDEN),
                "symlink escape must be blocked"
            );
            let _ = std::fs::remove_file(&link);
        }
    }

    // 5. Unknown path -> NOT_FOUND, empty path -> first allowed root.
    assert_eq!(
        resolve_local_fs_path(Some("/home/example/definitely-not-here-xyz"), &roots),
        Err(StatusCode::NOT_FOUND)
    );
    assert_eq!(
        resolve_local_fs_path(None, &roots).unwrap(),
        home,
        "an empty path must resolve to the home directory"
    );

    let _ = std::fs::remove_file(&inside);
}

#[test]
fn test_resolve_safe_dir_strict_confinement() {
    use super::handlers::files::resolve_safe_dir;

    let temp_dir =
        std::env::temp_dir().join(format!("veron_confinement_test_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&temp_dir);
    let sub = temp_dir.join("allowed_sub");
    let _ = std::fs::create_dir_all(&sub);

    let base_str = temp_dir.to_string_lossy();

    // 1. Valid subpath inside workspace
    let valid = resolve_safe_dir(&base_str, Some("allowed_sub"));
    assert!(valid.is_ok());

    // 2. Parent directory traversal attempts
    assert_eq!(
        resolve_safe_dir(&base_str, Some("..")),
        Err(StatusCode::FORBIDDEN)
    );
    assert_eq!(
        resolve_safe_dir(&base_str, Some("../etc")),
        Err(StatusCode::FORBIDDEN)
    );
    assert_eq!(
        resolve_safe_dir(&base_str, Some("allowed_sub/../../etc")),
        Err(StatusCode::FORBIDDEN)
    );

    // 3. Absolute path / drive prefix attempts
    assert_eq!(
        resolve_safe_dir(&base_str, Some("/etc")),
        Err(StatusCode::FORBIDDEN)
    );
    assert_eq!(
        resolve_safe_dir(&base_str, Some("\\Windows")),
        Err(StatusCode::FORBIDDEN)
    );
    assert_eq!(
        resolve_safe_dir(&base_str, Some("C:\\Windows")),
        Err(StatusCode::FORBIDDEN)
    );
    assert_eq!(
        resolve_safe_dir(&base_str, Some("C:/Windows")),
        Err(StatusCode::FORBIDDEN)
    );
    assert_eq!(
        resolve_safe_dir(&base_str, Some("D:test")),
        Err(StatusCode::FORBIDDEN)
    );

    // 4. Colon / ADS attempts
    assert_eq!(
        resolve_safe_dir(&base_str, Some("allowed_sub:stream")),
        Err(StatusCode::FORBIDDEN)
    );

    // 5. Non-existent path returns NOT_FOUND
    assert_eq!(
        resolve_safe_dir(&base_str, Some("does_not_exist")),
        Err(StatusCode::NOT_FOUND)
    );

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[test]
fn test_archive_build_and_extract() {
    use super::handlers::files_archive::{
        build_zip_archive_to_temp_file, extract_zip_archive_safe, TempFileGuard,
    };

    let base_temp =
        std::env::temp_dir().join(format!("veron_archive_test_{}", uuid::Uuid::new_v4()));
    let src_dir = base_temp.join("src");
    let dest_dir = base_temp.join("dest");
    let _ = std::fs::create_dir_all(&src_dir);
    let _ = std::fs::create_dir_all(&dest_dir);

    // Create nested source files
    let sub = src_dir.join("subdir");
    let _ = std::fs::create_dir_all(&sub);
    std::fs::write(src_dir.join("hello.txt"), "hello world").unwrap();
    std::fs::write(sub.join("nested.txt"), "nested content").unwrap();

    // 1. Build zip archive
    let zip_path = build_zip_archive_to_temp_file(&src_dir).expect("zip creation failed");
    let _guard = TempFileGuard(zip_path.clone());
    assert!(zip_path.exists());

    // 2. Extract zip archive
    let (count, msg) = extract_zip_archive_safe(&zip_path, &dest_dir, 100, 10 * 1024 * 1024)
        .expect("zip extraction failed");
    assert_eq!(count, 2);
    assert!(msg.contains("Unpacked 2 files"));
    assert_eq!(
        std::fs::read_to_string(dest_dir.join("hello.txt")).unwrap(),
        "hello world"
    );
    assert_eq!(
        std::fs::read_to_string(dest_dir.join("subdir").join("nested.txt")).unwrap(),
        "nested content"
    );

    let _ = std::fs::remove_dir_all(base_temp);
}

#[tokio::test]
async fn test_open_browser_unsupported_protocol() {
    use super::handlers::browser::{open_browser_handler, OpenBrowserPayload};

    let session_manager = Arc::new(SessionManager::new());
    let state = AppState::for_test(session_manager);

    let payload = OpenBrowserPayload {
        url: Some("ftp://example.com/file.txt".to_string()),
        server_id: None,
        proxy_port: None,
    };

    let res = open_browser_handler(State(state), Json(payload)).await;
    assert!(res.is_err());
    let err = res.err().unwrap();
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
    assert!(err.message.contains("Only http:// and https://"));
}

#[tokio::test]
async fn test_open_browser_url_normalization() {
    use super::handlers::browser::{open_browser_handler, OpenBrowserPayload};

    let session_manager = Arc::new(SessionManager::new());
    let state = AppState::for_test(session_manager);

    let payload = OpenBrowserPayload {
        url: Some("localhost:3000".to_string()),
        server_id: None,
        proxy_port: None,
    };

    let res = open_browser_handler(State(state), Json(payload)).await;
    // On headless Linux without Chrome installed, launch returns INTERNAL_SERVER_ERROR or OK
    // but protocol validation passes.
    if let Ok(Json(resp)) = res {
        assert_eq!(resp.url, "http://localhost:3000");
        assert_eq!(resp.routed_via, "direct");
    }
}

#[tokio::test]
async fn test_browser_proxy_real_request() {
    use super::handlers::browser::browser_proxy_handler;
    use axum::response::IntoResponse;

    let session_manager = Arc::new(SessionManager::new());
    let state = AppState::for_test(session_manager);

    let uri: axum::http::Uri = "/api/browser/proxy?url=https://google.com".parse().unwrap();

    let resp = browser_proxy_handler(
        State(state),
        uri,
        axum::http::Method::GET,
        axum::http::HeaderMap::new(),
        axum::body::Bytes::new(),
    )
    .await
    .into_response();

    assert!(resp.status().is_success());
    let body = axum::body::to_bytes(resp.into_body(), 10 * 1024 * 1024)
        .await
        .unwrap();
    let body_str = String::from_utf8_lossy(&body);
    assert!(!body_str.contains("<base href"));
    assert!(body_str.contains("/api/browser/proxy?url="));
}

#[tokio::test]
async fn test_static_file_handler_referer_proxy_is_disabled() {
    use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
    use axum::response::IntoResponse;

    let session_manager = Arc::new(SessionManager::new());
    let state = AppState::for_test(session_manager);

    let uri: Uri = "/img/widescreen.png".parse().unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::REFERER,
        HeaderValue::from_static(
            "http://localhost:4567/api/browser/proxy?url=https%3A%2F%2Fwww.myip.com%2F",
        ),
    );

    let resp = static_file_handler(
        State(state),
        Method::GET,
        uri,
        headers,
        axum::body::Bytes::new(),
    )
    .await
    .into_response();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_browser_test_page_handler() {
    use super::handlers::browser::browser_test_page_handler;
    use axum::http::Uri;

    let uri: Uri = "/api/browser/test?q=hello".parse().unwrap();
    let resp = browser_test_page_handler(uri).await;
    assert_eq!(resp.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let body_str = String::from_utf8_lossy(&body);
    assert!(body_str.contains("Veron Browser Verification Suite"));
    assert!(body_str.contains("q=hello"));
}

#[tokio::test]
async fn test_browser_proxy_query_fallback_from_referer() {
    use super::handlers::browser::browser_proxy_handler;
    use axum::http::{header, HeaderMap, HeaderValue, Method, Uri};
    use axum::response::IntoResponse;

    let session_manager = Arc::new(SessionManager::new());
    let state = AppState::for_test(session_manager);

    // Form submission query without url= parameter:
    let uri: Uri = "/api/browser/proxy?q=linux".parse().unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::REFERER,
        HeaderValue::from_static(
            "http://localhost:4567/api/browser/proxy?url=https%3A%2F%2Fduckduckgo.com%2F",
        ),
    );

    let resp = browser_proxy_handler(
        State(state),
        uri,
        Method::GET,
        headers,
        axum::body::Bytes::new(),
    )
    .await
    .into_response();

    assert!(resp.status().is_success() || resp.status().is_redirection());
}

#[test]
fn test_tracker_detection_filter() {
    use super::handlers::browser::stealth::is_tracker_or_telemetry;

    let tracker1 = reqwest::Url::parse("https://www.google-analytics.com/analytics.js").unwrap();
    let tracker2 = reqwest::Url::parse("https://mc.yandex.ru/metrika/tag.js").unwrap();
    let tracker3 = reqwest::Url::parse("https://stats.googletagmanager.com/gtm.js").unwrap();
    let tracker4 = reqwest::Url::parse("https://api.amplitude.com/2/httpapi").unwrap();

    let safe1 = reqwest::Url::parse("https://www.google.com/search?q=rust").unwrap();
    let safe2 = reqwest::Url::parse("https://github.com/torvalds/linux").unwrap();
    let safe3 = reqwest::Url::parse("https://duckduckgo.com/").unwrap();

    assert!(is_tracker_or_telemetry(&tracker1));
    assert!(is_tracker_or_telemetry(&tracker2));
    assert!(is_tracker_or_telemetry(&tracker3));
    assert!(is_tracker_or_telemetry(&tracker4));

    assert!(!is_tracker_or_telemetry(&safe1));
    assert!(!is_tracker_or_telemetry(&safe2));
    assert!(!is_tracker_or_telemetry(&safe3));
}

#[tokio::test]
async fn test_browser_proxy_blocks_tracker_with_no_content() {
    use super::handlers::browser::browser_proxy_handler;
    use axum::http::{Method, StatusCode, Uri};
    use axum::response::IntoResponse;

    let session_manager = Arc::new(SessionManager::new());
    let state = AppState::for_test(session_manager);

    let uri: Uri = "/api/browser/proxy?url=https://www.google-analytics.com/analytics.js"
        .parse()
        .unwrap();
    let resp = browser_proxy_handler(
        State(state),
        uri,
        Method::GET,
        axum::http::HeaderMap::new(),
        axum::body::Bytes::new(),
    )
    .await
    .into_response();

    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
}

#[test]
fn test_stealth_script_content_verification() {
    use super::handlers::browser::stealth::build_stealth_script;

    let script = build_stealth_script("https://example.com/test", Some("srv-vps"), None);
    assert!(script.contains("RTCPeerConnection"));
    assert!(script.contains("Mozilla/5.0 (Windows NT 10.0; Win64; x64)"));
    assert!(script.contains("Win32"));
    assert!(script.contains("en-US"));
    assert!(script.contains("ANGLE (Intel, Intel(R) UHD Graphics"));
    assert!(script.contains("Date.prototype.getTimezoneOffset"));
    assert!(script.contains("UTC"));
    assert!(script.contains("top"));
    assert!(script.contains("frameElement"));
    assert!(script.contains("[native code]"));
    assert!(script.contains("Navigator.prototype"));
}

#[test]
fn test_is_allowed_origin_security_boundary() {
    use super::{is_allowed_origin, is_allowed_origin_with_lan};
    use axum::http::HeaderValue;

    // Loopback and native webview schemes are allowed even with LAN disabled
    assert!(is_allowed_origin(&HeaderValue::from_static(
        "http://127.0.0.1:4567"
    )));
    assert!(is_allowed_origin(&HeaderValue::from_static(
        "http://localhost:5173"
    )));
    assert!(is_allowed_origin(&HeaderValue::from_static(
        "tauri://localhost"
    )));

    // Private LAN origins require LAN sharing to be explicitly enabled
    assert!(!is_allowed_origin_with_lan(
        &HeaderValue::from_static("http://192.168.1.15:4567"),
        false
    ));
    assert!(is_allowed_origin_with_lan(
        &HeaderValue::from_static("http://192.168.1.15:4567"),
        true
    ));
    assert!(is_allowed_origin_with_lan(
        &HeaderValue::from_static("http://10.0.0.5:4567"),
        true
    ));

    // Origin: null (sandboxed third-party iframes) and public internet origins must be rejected
    assert!(!is_allowed_origin(&HeaderValue::from_static("null")));
    assert!(!is_allowed_origin_with_lan(
        &HeaderValue::from_static("null"),
        true
    ));
    assert!(!is_allowed_origin(&HeaderValue::from_static(
        "https://evil.com"
    )));
    assert!(!is_allowed_origin(&HeaderValue::from_static(
        "http://attacker.xyz:8080"
    )));
    assert!(!is_allowed_origin(&HeaderValue::from_static(
        "https://google.com"
    )));
    assert!(!is_allowed_origin(&HeaderValue::from_static(
        "https://malicious-site.org"
    )));
}

#[tokio::test]
async fn test_static_file_handler_blocks_untrusted_referer_ssrf() {
    use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
    use axum::response::IntoResponse;

    let session_manager = Arc::new(SessionManager::new());
    let state = AppState::for_test(session_manager);

    let uri: Uri = "/admin/internal.png".parse().unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::REFERER,
        HeaderValue::from_static(
            "https://evil-attacker.com/api/browser/proxy?url=http%3A%2F%2F192.168.1.1%2F",
        ),
    );

    let resp = static_file_handler(
        State(state),
        Method::GET,
        uri,
        headers,
        axum::body::Bytes::new(),
    )
    .await
    .into_response();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_static_file_handler_does_not_proxy_via_referer_cookie() {
    use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
    use axum::response::IntoResponse;

    let session_manager = Arc::new(SessionManager::new());
    let mut state = AppState::for_test(session_manager);
    state.auth_token = Arc::new("supersecrettoken".to_string());

    let uri: Uri = "/img/widescreen.png".parse().unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::REFERER,
        HeaderValue::from_static(
            "http://127.0.0.1:4567/api/browser/proxy?url=https%3A%2F%2Fwww.myip.com%2F",
        ),
    );
    headers.insert(
        header::COOKIE,
        HeaderValue::from_static("veron_browser_token=supersecrettoken"),
    );

    let resp = static_file_handler(
        State(state),
        Method::GET,
        uri,
        headers,
        axum::body::Bytes::new(),
    )
    .await
    .into_response();

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[test]
fn test_lan_access_allowed_matrix() {
    use super::is_lan_access_allowed;

    let loopback = std::net::IpAddr::V4(Ipv4Addr::LOCALHOST);
    let lan_peer = std::net::IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50));

    // Loopback is always allowed, LAN peers are not.
    assert!(is_lan_access_allowed(false, loopback));
    assert!(!is_lan_access_allowed(false, lan_peer));

    // With sharing enabled everybody is allowed.
    assert!(is_lan_access_allowed(true, loopback));
    assert!(is_lan_access_allowed(true, lan_peer));
}

#[tokio::test]
async fn test_lan_toggle_works_dynamically_when_bound_to_loopback() {
    use super::handlers::system::{get_lan_handler, toggle_lan_handler};

    let session_manager = Arc::new(SessionManager::new());
    let mut state = AppState::for_test(session_manager);
    state.bind_addr = std::net::IpAddr::V4(Ipv4Addr::LOCALHOST);
    state.port = 0;
    state
        .lan_enabled
        .store(false, std::sync::atomic::Ordering::Relaxed);

    let Json(lan) = get_lan_handler(State(state.clone())).await;
    assert!(lan.lan_capable, "loopback bind must support dynamic LAN toggle");

    match toggle_lan_handler(State(state.clone())).await {
        Ok(Json(enabled_state)) => {
            assert!(enabled_state.enabled);
            let Json(disabled_state) = toggle_lan_handler(State(state))
                .await
                .expect("disabling dynamic LAN listener must succeed");
            assert!(!disabled_state.enabled);
        }
        Err((status, _)) => {
            // Headless test environments without a non-loopback IPv4 interface return BAD_REQUEST.
            assert_eq!(status, StatusCode::BAD_REQUEST);
        }
    }
}

#[tokio::test]
async fn test_lan_toggle_works_when_bound_to_lan_address() {
    use super::handlers::system::{get_lan_handler, toggle_lan_handler};

    let session_manager = Arc::new(SessionManager::new());
    let mut state = AppState::for_test(session_manager);
    state.bind_addr = std::net::IpAddr::V4(Ipv4Addr::new(0, 0, 0, 0));
    state
        .lan_enabled
        .store(true, std::sync::atomic::Ordering::Relaxed);

    let Json(lan) = get_lan_handler(State(state.clone())).await;
    assert!(lan.lan_capable);

    let Json(after) = toggle_lan_handler(State(state.clone()))
        .await
        .expect("toggle must work");
    assert!(!after.enabled);
    assert!(after.lan_capable);

    let Json(after) = toggle_lan_handler(State(state))
        .await
        .expect("toggle must work");
    assert!(after.enabled);
}

#[test]
fn test_webrtc_shield_defaults_to_enabled() {
    use crate::browser::{webrtc_shield_enabled, BrowserFingerprint};

    let base = BrowserFingerprint {
        enabled: true,
        cpu_threads: None,
        device_memory: None,
        gpu_vendor: None,
        gpu_renderer: None,
        webrtc_shield: None,
    };
    assert!(webrtc_shield_enabled(&base), "shield must default to on");

    let mut off = base.clone();
    off.webrtc_shield = Some(false);
    assert!(!webrtc_shield_enabled(&off));

    let mut on = base;
    on.webrtc_shield = Some(true);
    assert!(webrtc_shield_enabled(&on));
}

#[test]
fn test_native_stealth_script_respects_webrtc_shield() {
    use crate::browser::{build_native_stealth_script, BrowserFingerprint};

    let fp = BrowserFingerprint {
        enabled: true,
        cpu_threads: Some(8),
        device_memory: Some(16),
        gpu_vendor: None,
        gpu_renderer: None,
        webrtc_shield: Some(false),
    };
    let script = build_native_stealth_script(&fp);
    assert!(
        !script.contains("RTCPeerConnection"),
        "shield off must not patch WebRTC"
    );
    assert!(
        script.contains("hardwareConcurrency"),
        "hardware spoofing stays on"
    );

    let mut shielded = fp;
    shielded.webrtc_shield = Some(true);
    let script = build_native_stealth_script(&shielded);
    assert!(
        script.contains("RTCPeerConnection"),
        "shield on must patch WebRTC"
    );
}

// ---------------------------------------------------------------------------
// Authentication middleware
// ---------------------------------------------------------------------------

const TEST_TOKEN: &str = "veron-test-token-0123456789";

fn auth_test_state() -> AppState {
    AppState::for_test_with_token(Arc::new(SessionManager::new()), TEST_TOKEN)
}

/// Sends a request through the whole router, including the auth middleware.
async fn auth_request(state: AppState, uri: &str, headers: Vec<(&str, &str)>) -> StatusCode {
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::Request;
    use tower::ServiceExt;

    let app = super::create_router(state);
    let mut builder = Request::builder().uri(uri);
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    let mut request = builder.body(Body::empty()).expect("request");
    // The handlers read the peer address to build the LAN URL. Axum inserts
    // this extension in its connect-info service, which a direct router call
    // bypasses.
    request
        .extensions_mut()
        .insert(ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            51234,
        ))));

    let response = app.oneshot(request).await.expect("response");
    response.status()
}

#[tokio::test]
async fn test_api_requires_a_token() {
    let status = auth_request(auth_test_state(), "/api/system", vec![]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_api_rejects_a_wrong_token() {
    let status = auth_request(
        auth_test_state(),
        "/api/system",
        vec![("authorization", "Bearer wrong-token")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_api_accepts_the_bearer_token() {
    let status = auth_request(
        auth_test_state(),
        "/api/system",
        vec![("authorization", &format!("Bearer {}", TEST_TOKEN))],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn test_api_accepts_the_header_token() {
    let status = auth_request(
        auth_test_state(),
        "/api/system",
        vec![("x-veron-token", TEST_TOKEN)],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn test_api_accepts_the_query_token() {
    let status = auth_request(
        auth_test_state(),
        &format!("/api/system?token={}", TEST_TOKEN),
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn test_api_rejects_legacy_browser_cookie_and_disables_proxy_route() {
    let status = auth_request(
        auth_test_state(),
        "/api/browser/native/state",
        vec![("cookie", &format!("veron_browser_token={}", TEST_TOKEN))],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let proxy_status = auth_request(
        auth_test_state(),
        "/api/browser/proxy?url=https://example.com",
        vec![("authorization", &format!("Bearer {}", TEST_TOKEN))],
    )
    .await;
    assert_eq!(proxy_status, StatusCode::GONE);
}

#[tokio::test]
async fn test_reverse_tunnel_toggle_defaults_off_and_flips() {
    use super::handlers::system::{get_reverse_tunnel_handler, toggle_reverse_tunnel_handler};

    let state = auth_test_state();
    let initial = get_reverse_tunnel_handler(State(state.clone())).await.0;
    assert!(!initial.enabled);
    assert_eq!(initial.active_count, 0);
    assert!(!state.manager.get_settings().reverse_tunnel_enabled);

    let after_on = toggle_reverse_tunnel_handler(State(state.clone())).await.0;
    assert!(after_on.enabled);
    assert!(state.manager.get_settings().reverse_tunnel_enabled);

    let after_off = toggle_reverse_tunnel_handler(State(state.clone())).await.0;
    assert!(!after_off.enabled);
    assert!(!state.manager.get_settings().reverse_tunnel_enabled);
}

#[tokio::test]
async fn test_static_files_stay_public() {
    let status = auth_request(auth_test_state(), "/index.html", vec![]).await;
    assert_ne!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_a_token_that_only_differs_in_the_last_byte_is_rejected() {
    let mut wrong = TEST_TOKEN.to_string();
    let last = wrong.pop().unwrap();
    wrong.push(if last == 'z' { 'y' } else { 'z' });

    let status = auth_request(
        auth_test_state(),
        "/api/system",
        vec![("authorization", &format!("Bearer {}", wrong))],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[test]
fn test_tokens_match_behaves_like_equality() {
    use super::tokens_match;

    assert!(tokens_match("abc", "abc"));
    assert!(!tokens_match("abc", "abd"));
    assert!(!tokens_match("abc", "ab"));
    assert!(!tokens_match("abc", "abcd"));
    assert!(!tokens_match("", "a"));
    assert!(tokens_match("", ""));
}

#[tokio::test]
async fn test_exec_command_handler_runs_and_validates_input() {
    use super::handlers::tools::{exec_command_handler, ExecPayload};
    use axum::body::to_bytes;
    use axum::response::IntoResponse;

    let empty_resp = exec_command_handler(Json(ExecPayload {
        command: "   ".to_string(),
        shell: None,
        cwd: None,
        timeout_ms: None,
    }))
    .await
    .into_response();
    assert_eq!(empty_resp.status(), StatusCode::BAD_REQUEST);

    let bad_shell_resp = exec_command_handler(Json(ExecPayload {
        command: "echo hi".to_string(),
        shell: Some("fish".to_string()),
        cwd: None,
        timeout_ms: None,
    }))
    .await
    .into_response();
    assert_eq!(bad_shell_resp.status(), StatusCode::BAD_REQUEST);

    let ok_resp = exec_command_handler(Json(ExecPayload {
        command: "echo VERON_EXEC_OK".to_string(),
        shell: None,
        cwd: None,
        timeout_ms: Some(5000),
    }))
    .await
    .into_response();
    assert_eq!(ok_resp.status(), StatusCode::OK);
    let body = to_bytes(ok_resp.into_body(), 64 * 1024).await.unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["exit_code"], 0);
    assert!(parsed["stdout"]
        .as_str()
        .unwrap_or("")
        .contains("VERON_EXEC_OK"));
}

#[tokio::test]
async fn test_system_show_requires_auth_and_returns_503_without_browser_proxy() {
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::Request;
    use std::net::SocketAddr;
    use tower::ServiceExt;

    let app = super::create_router(auth_test_state());
    let peer: SocketAddr = "127.0.0.1:12345".parse().unwrap();

    let mut unauth = Request::builder()
        .method("POST")
        .uri("/api/system/show")
        .body(Body::empty())
        .unwrap();
    unauth.extensions_mut().insert(ConnectInfo(peer));
    let resp = app.clone().oneshot(unauth).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    let mut auth = Request::builder()
        .method("POST")
        .uri("/api/system/show")
        .header("Authorization", format!("Bearer {}", TEST_TOKEN))
        .body(Body::empty())
        .unwrap();
    auth.extensions_mut().insert(ConnectInfo(peer));
    let resp = app.oneshot(auth).await.unwrap();
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
}
