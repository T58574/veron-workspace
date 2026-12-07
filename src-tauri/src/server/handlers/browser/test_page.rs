use axum::{
    body::Body,
    http::{header, HeaderValue, StatusCode},
    response::Response,
};

/// Escapes text for safe interpolation into an HTML document.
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

pub async fn browser_test_page_handler(uri: axum::http::Uri) -> Response {
    let query_str = uri.query().unwrap_or("");
    let query_display = if query_str.is_empty() {
        "Параметры отсутствуют (чистый GET)".to_string()
    } else {
        escape_html(query_str)
    };

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="ru">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Veron Browser Test Suite</title>
    <style>
        * {{ box-sizing: border-box; margin: 0; padding: 0; }}
        html, body {{
            scrollbar-width: none !important;
            -ms-overflow-style: none !important;
        }}
        ::-webkit-scrollbar {{
            width: 0px !important;
            height: 0px !important;
            display: none !important;
            background: transparent !important;
        }}
        ::-webkit-scrollbar-track, ::-webkit-scrollbar-corner {{
            display: none !important;
            background: transparent !important;
        }}
        body {{
            background: #0d0e12;
            color: #f4f4f5;
            font-family: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
            padding: 24px;
            display: flex;
            justify-content: center;
            min-height: 100vh;
        }}
        .container {{
            max-width: 580px;
            width: 100%;
            display: flex;
            flex-direction: column;
            gap: 16px;
        }}
        .header {{
            background: rgba(255, 255, 255, 0.03);
            border: 1px solid rgba(255, 255, 255, 0.08);
            border-radius: 16px;
            padding: 20px;
            text-align: center;
        }}
        .badge {{
            display: inline-block;
            font-size: 11px;
            font-weight: 600;
            text-transform: uppercase;
            letter-spacing: 0.05em;
            color: #10b981;
            background: rgba(16, 185, 129, 0.12);
            border: 1px solid rgba(16, 185, 129, 0.3);
            border-radius: 20px;
            padding: 4px 10px;
            margin-bottom: 8px;
        }}
        h1 {{ font-size: 18px; font-weight: 600; color: #fff; margin-bottom: 6px; }}
        p.subtitle {{ font-size: 12px; color: #a1a1aa; }}
        .card {{
            background: rgba(255, 255, 255, 0.02);
            border: 1px solid rgba(255, 255, 255, 0.06);
            border-radius: 14px;
            padding: 16px 18px;
            display: flex;
            flex-direction: column;
            gap: 10px;
        }}
        .card-title {{ font-size: 13px; font-weight: 600; color: #f59e0b; display: flex; align-items: center; gap: 6px; }}
        .card-desc {{ font-size: 11px; color: #71717a; line-height: 1.4; }}
        .form-row {{ display: flex; gap: 8px; }}
        input[type="text"] {{
            flex: 1;
            background: rgba(0, 0, 0, 0.4);
            border: 1px solid rgba(255, 255, 255, 0.12);
            border-radius: 8px;
            padding: 8px 12px;
            color: #fff;
            font-size: 12px;
            outline: none;
        }}
        input[type="text"]:focus {{ border-color: #f59e0b; }}
        button, .btn {{
            background: #f59e0b;
            color: #000;
            font-size: 12px;
            font-weight: 600;
            border: none;
            border-radius: 8px;
            padding: 8px 14px;
            cursor: pointer;
            text-decoration: none;
            display: inline-flex;
            align-items: center;
            justify-content: center;
            transition: all 0.15s ease;
        }}
        button:hover, .btn:hover {{ background: #d97706; }}
        .btn-outline {{
            background: rgba(255, 255, 255, 0.05);
            color: #f4f4f5;
            border: 1px solid rgba(255, 255, 255, 0.12);
        }}
        .btn-outline:hover {{
            background: rgba(255, 255, 255, 0.1);
            color: #fff;
            border-color: rgba(255, 255, 255, 0.2);
        }}
        .links-grid {{ display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }}
        .state-box {{
            background: #000;
            border: 1px solid rgba(255, 255, 255, 0.08);
            border-radius: 8px;
            padding: 10px;
            font-family: monospace;
            font-size: 11px;
            color: #38bdf8;
            word-break: break-all;
        }}
    </style>
</head>
<body>
    <div class="container">
        <div class="header">
            <span class="badge">Online & Ready</span>
            <h1>Veron Browser Verification Suite</h1>
            <p class="subtitle">Интерактивный тестовый полигон для проверки переходов, ссылок и поиска</p>
        </div>

        <div class="card">
            <div class="card-title">Текущее состояние запроса (Query Params)</div>
            <div class="state-box" id="state-display">{}</div>
        </div>

        <div class="card">
            <div class="card-title">Тест 1: Форма поиска (GET Search Form)</div>
            <p class="card-desc">Проверяет корректность отправки формы методом GET, сериализацию параметров и отсутствие ошибки Empty URL.</p>
            <form action="/api/browser/test" method="GET" class="form-row">
                <input type="text" name="q" placeholder="Введите поисковый запрос (например: linux kernel)" value="">
                <button type="submit">Искать</button>
            </form>
        </div>

        <div class="card">
            <div class="card-title">Тест 2: Навигация по ссылкам</div>
            <p class="card-desc">Проверяет относительные, поисковые и внешние ссылки внутри фрейма Veron Browser.</p>
            <div class="links-grid">
                <a class="btn btn-outline" href="/api/browser/test?nav=step1">Относительная ссылка 1</a>
                <a class="btn btn-outline" href="/api/browser/test?nav=step2">Относительная ссылка 2</a>
                <a class="btn btn-outline" href="https://duckduckgo.com">Открыть DuckDuckGo</a>
                <a class="btn btn-outline" href="https://google.com">Открыть Google</a>
            </div>
        </div>

        <div class="card">
            <div class="card-title">Тест 3: Клиентская навигация (JS / SPA)</div>
            <p class="card-desc">Проверяет вызовы window.location.href и history.pushState без падений cross-origin security.</p>
            <div class="links-grid">
                <button type="button" class="btn btn-outline" onclick="window.location.href='/api/browser/test?nav=js_location'">location.href</button>
                <button type="button" class="btn btn-outline" onclick="history.pushState({{}},'','/api/browser/test?nav=push_state');document.getElementById('state-display').innerText='History pushed: ?nav=push_state';">history.pushState</button>
            </div>
        </div>
    </div>
</body>
</html>"#,
        query_display
    );

    let mut resp = Response::new(Body::from(html));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    resp
}
