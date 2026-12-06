pub fn url_encode(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(b as char);
            }
            _ => {
                encoded.push_str(&format!("%{:02X}", b));
            }
        }
    }
    encoded
}

pub fn percent_decode(input: &str) -> String {
    let mut bytes = Vec::with_capacity(input.len());
    let mut chars = input.bytes();
    while let Some(b) = chars.next() {
        if b == b'%' {
            let h1 = chars.next();
            let h2 = chars.next();
            if let (Some(c1), Some(c2)) = (h1, h2) {
                let s = [c1, c2];
                if let Ok(hex_str) = std::str::from_utf8(&s) {
                    if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                        bytes.push(val);
                        continue;
                    }
                }
                bytes.push(b'%');
                bytes.push(c1);
                bytes.push(c2);
            } else {
                bytes.push(b'%');
                if let Some(c1) = h1 {
                    bytes.push(c1);
                }
            }
        } else if b == b'+' {
            bytes.push(b' ');
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8_lossy(&bytes).to_string()
}

pub fn parse_proxy_query(query_str: &str) -> (String, Option<String>) {
    let mut server_id = None;
    let mut raw_url = String::new();

    if let Some(rest) = query_str.strip_prefix("server_id=") {
        if let Some((sid, url_part)) = rest.split_once("&url=") {
            server_id = Some(sid.to_string());
            raw_url = url_part.to_string();
        } else {
            raw_url = rest.to_string();
        }
    } else if let Some(url_part) = query_str.strip_prefix("url=") {
        if let Some((url_p, sid)) = url_part.split_once("&server_id=") {
            raw_url = url_p.to_string();
            server_id = Some(sid.to_string());
        } else {
            raw_url = url_part.to_string();
        }
    } else {
        for part in query_str.split('&') {
            if let Some(sid) = part.strip_prefix("server_id=") {
                server_id = Some(sid.to_string());
            }
        }
        if let Some(pos) = query_str.find("url=") {
            let rest = &query_str[pos + 4..];
            if let Some(sid_pos) = rest.find("&server_id=") {
                raw_url = rest[..sid_pos].to_string();
            } else {
                raw_url = rest.to_string();
            }
        }
    }

    let decoded_url =
        if raw_url.contains("%3A") || raw_url.contains("%2F") || raw_url.contains("%25") {
            percent_decode(&raw_url)
        } else {
            raw_url
        };

    (decoded_url, server_id)
}

fn strip_base_tags(bytes: &[u8]) -> Vec<u8> {
    let lower = bytes.to_ascii_lowercase();
    let target = b"<base";
    if !lower.windows(target.len()).any(|w| w == target) {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut cursor = 0;
    while cursor < bytes.len() {
        if let Some(pos) = lower[cursor..]
            .windows(target.len())
            .position(|w| w == target)
        {
            let abs_pos = cursor + pos;
            out.extend_from_slice(&bytes[cursor..abs_pos]);
            if let Some(end) = bytes[abs_pos..].iter().position(|&b| b == b'>') {
                cursor = abs_pos + end + 1;
            } else {
                break;
            }
        } else {
            out.extend_from_slice(&bytes[cursor..]);
            break;
        }
    }
    out
}

fn strip_framing_meta_tags(bytes: &[u8]) -> Vec<u8> {
    let lower = bytes.to_ascii_lowercase();
    let target = b"<meta";
    if !lower.windows(target.len()).any(|w| w == target) {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut cursor = 0;
    while cursor < bytes.len() {
        if let Some(pos) = lower[cursor..]
            .windows(target.len())
            .position(|w| w == target)
        {
            let abs_pos = cursor + pos;
            if let Some(end) = bytes[abs_pos..].iter().position(|&b| b == b'>') {
                let tag = &lower[abs_pos..abs_pos + end + 1];
                let is_framing = tag.windows(b"http-equiv".len()).any(|w| w == b"http-equiv")
                    && (tag
                        .windows(b"x-frame-options".len())
                        .any(|w| w == b"x-frame-options")
                        || tag
                            .windows(b"content-security-policy".len())
                            .any(|w| w == b"content-security-policy")
                        || tag
                            .windows(b"frame-ancestors".len())
                            .any(|w| w == b"frame-ancestors"));
                if is_framing {
                    out.extend_from_slice(&bytes[cursor..abs_pos]);
                    cursor = abs_pos + end + 1;
                    continue;
                }
            }
            let next_cursor = abs_pos + target.len();
            out.extend_from_slice(&bytes[cursor..next_cursor]);
            cursor = next_cursor;
        } else {
            out.extend_from_slice(&bytes[cursor..]);
            break;
        }
    }
    out
}

fn rewrite_attributes(html_bytes: &[u8], proxy_prefix: &[u8], proto_prefix: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(html_bytes.len() + 1024);
    let mut i = 0;
    let len = html_bytes.len();

    while i < len {
        let matched = if i + 6 <= len && &html_bytes[i..i + 6] == b"src=\"/" {
            Some((6, &b"src=\""[..]))
        } else if i + 6 <= len && &html_bytes[i..i + 6] == b"src='/" {
            Some((6, &b"src=\'"[..]))
        } else if i + 7 <= len && &html_bytes[i..i + 7] == b"href=\"/" {
            Some((7, &b"href=\""[..]))
        } else if i + 7 <= len && &html_bytes[i..i + 7] == b"href='/" {
            Some((7, &b"href=\'"[..]))
        } else if i + 9 <= len && &html_bytes[i..i + 9] == b"action=\"/" {
            Some((9, &b"action=\""[..]))
        } else if i + 9 <= len && &html_bytes[i..i + 9] == b"action='/" {
            Some((9, &b"action=\'"[..]))
        } else {
            None
        };

        if let Some((attr_len, attr_name)) = matched {
            let after_slash = &html_bytes[i + attr_len..];
            if after_slash.starts_with(b"/") {
                out.extend_from_slice(attr_name);
                out.extend_from_slice(proto_prefix);
                i += attr_len + 1;
            } else if after_slash.starts_with(b"api/browser/proxy") {
                out.extend_from_slice(&html_bytes[i..i + attr_len]);
                i += attr_len;
            } else {
                out.extend_from_slice(attr_name);
                out.extend_from_slice(proxy_prefix);
                out.push(b'/');
                i += attr_len;
            }
        } else {
            out.push(html_bytes[i]);
            i += 1;
        }
    }
    out
}

pub(crate) fn rewrite_root_paths(
    bytes: &[u8],
    final_url: &str,
    server_id: Option<&str>,
    _auth_token: Option<&str>,
) -> Vec<u8> {
    let origin = if let Ok(parsed) = reqwest::Url::parse(final_url) {
        parsed.origin().ascii_serialization()
    } else {
        return bytes.to_vec();
    };

    // Zero token leakage: do not append secret auth token to external URLs
    let token_param = String::new();

    let proxy_prefix = if let Some(sid) = server_id {
        format!(
            "/api/browser/proxy?server_id={}&url={}{}",
            url_encode(sid),
            url_encode(&origin),
            token_param
        )
    } else {
        format!(
            "/api/browser/proxy?url={}{}",
            url_encode(&origin),
            token_param
        )
    };

    let proto_prefix = if let Some(sid) = server_id {
        format!(
            "/api/browser/proxy?server_id={}&url=https%3A%2F%2F{}",
            url_encode(sid),
            token_param
        )
    } else {
        format!("/api/browser/proxy?url=https%3A%2F%2F{}", token_param)
    };

    let stripped = strip_base_tags(bytes);
    let de_framed = strip_framing_meta_tags(&stripped);
    rewrite_attributes(&de_framed, proxy_prefix.as_bytes(), proto_prefix.as_bytes())
}

pub(crate) fn inject_script(bytes: &[u8], script: &[u8]) -> Vec<u8> {
    let lower = bytes.to_ascii_lowercase();
    let find_tag_end = |tag: &[u8]| -> Option<usize> {
        let pos = lower.windows(tag.len()).position(|w| w == tag)?;
        let end = bytes[pos..].iter().position(|&b| b == b'>')?;
        Some(pos + end + 1)
    };

    let insert_pos = find_tag_end(b"<head").or_else(|| find_tag_end(b"<body"));

    if let Some(pos) = insert_pos {
        let mut out = Vec::with_capacity(bytes.len() + script.len());
        out.extend_from_slice(&bytes[..pos]);
        out.extend_from_slice(script);
        out.extend_from_slice(&bytes[pos..]);
        out
    } else {
        let mut out = Vec::with_capacity(bytes.len() + script.len());
        out.extend_from_slice(script);
        out.extend_from_slice(bytes);
        out
    }
}
