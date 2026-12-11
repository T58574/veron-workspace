//! Netrunner / Veron Telegram HTML formatting and Markdown -> Telegram HTML conversion.

const TABLE_PRE_MAX_WIDTH: usize = 42;
const TABLE_PRE_MAX_CELL_WIDTH: usize = 24;
const TABLE_PRE_COLLAPSE_LINES: usize = 14;

/// Escapes `<`, `>`, `&`, and `"` for Telegram HTML parse_mode.
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Formats a section header in the Veron netrunner style: `<b>{ veron // section }</b>`.
pub fn hud_header(section: &str) -> String {
    format!("<b>{{ veron // {} }}</b>", escape_html(section))
}

/// Formats elapsed seconds concisely (`42s`, `12m 05s`, `2h 14m`).
pub fn format_duration_short(secs: u64) -> String {
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    }
}

/// Converts Markdown text into Telegram-safe HTML.
/// Handles fenced code blocks (collapsing >= 10 lines into `<blockquote expandable>`),
/// Markdown tables (compact aligned `<pre>` blocks or structured bullet cards for wide tables),
/// inline code, headings, bold (`**...**`), italic (`*...*`, `_..._`), bold-italic (`***...***`),
/// strikethrough (`~~...~~`), links (`[label](https://...)`), lists, horizontal rules,
/// and blockquotes (`> ...`).
pub fn format_markdown_to_html(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }

    // 1. Extract fenced code blocks first so their contents are never re-parsed.
    let mut code_blocks: Vec<String> = Vec::new();
    let mut after_fences = String::with_capacity(raw.len());
    let mut rest = raw;

    while let Some(start_idx) = rest.find("```") {
        after_fences.push_str(&rest[..start_idx]);
        let after_ticks = &rest[start_idx + 3..];

        // Find end of opening fence line (optional language identifier)
        let Some(nl_idx) = after_ticks.find('\n') else {
            // Unclosed fence on same line — treat literally
            after_fences.push_str("```");
            rest = after_ticks;
            continue;
        };
        let lang = after_ticks[..nl_idx].trim();
        let body_and_rest = &after_ticks[nl_idx + 1..];

        let Some(close_idx) = body_and_rest.find("```") else {
            // Unclosed fence — render remaining text as code block
            let code = escape_html(body_and_rest.trim_end_matches('\n'));
            let rendered = render_code_block(lang, &code);
            let token = format!("\x00CB{}\x00", code_blocks.len());
            code_blocks.push(rendered);
            after_fences.push_str(&token);
            rest = "";
            break;
        };

        let code_raw = body_and_rest[..close_idx].trim_end_matches('\n');
        let code = escape_html(code_raw);
        let rendered = render_code_block(lang, &code);
        let token = format!("\x00CB{}\x00", code_blocks.len());
        code_blocks.push(rendered);
        after_fences.push_str(&token);

        rest = &body_and_rest[close_idx + 3..];
    }
    after_fences.push_str(rest);

    // 2. Process line by line: tables, blockquotes, headings, horizontal rules, lists, and inline formatting.
    let lines: Vec<&str> = after_fences.lines().collect();
    let mut out_lines: Vec<String> = Vec::new();
    let mut quote_buf: Vec<String> = Vec::new();

    let flush_quote = |buf: &mut Vec<String>, out: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        let body = buf.join("\n").trim().to_string();
        if buf.len() >= 7 || body.chars().count() > 600 {
            out.push(format!("<blockquote expandable>{}</blockquote>", body));
        } else {
            out.push(format!("<blockquote>{}</blockquote>", body));
        }
        buf.clear();
    };

    let mut idx = 0usize;
    while idx < lines.len() {
        let line = lines[idx];
        let trimmed_start = line.trim_start();

        // Blockquotes
        if let Some(quoted) = trimmed_start.strip_prefix("> ") {
            quote_buf.push(format_inline(quoted));
            idx += 1;
            continue;
        }
        if trimmed_start == ">" {
            quote_buf.push(String::new());
            idx += 1;
            continue;
        }
        flush_quote(&mut quote_buf, &mut out_lines);

        // Markdown tables: header row + separator row + 0..N body rows
        if idx + 1 < lines.len() && is_table_header_and_sep(lines[idx], lines[idx + 1]) {
            let headers = split_table_row(lines[idx]);
            let mut rows: Vec<Vec<String>> = Vec::new();
            idx += 2;
            while idx < lines.len() && is_table_body_row(lines[idx]) {
                rows.push(split_table_row(lines[idx]));
                idx += 1;
            }
            out_lines.push(render_markdown_table(&headers, &rows));
            continue;
        }

        // Horizontal rules (`---`, `***`, `___`)
        if is_horizontal_rule(trimmed_start) {
            out_lines.push("──────────".to_string());
            idx += 1;
            continue;
        }

        // Headings: `# Title` .. `###### Title` -> bold (without nested <b>)
        if let Some(heading) = strip_markdown_heading(trimmed_start) {
            let formatted = format_inline(heading)
                .replace("<b>", "")
                .replace("</b>", "");
            out_lines.push(format!("<b>{}</b>", formatted));
            idx += 1;
            continue;
        }

        // Unordered list items: `- item` or `* item` -> `• item` (preserving indent)
        if let Some((indent, item)) = strip_unordered_list_item(line) {
            out_lines.push(format!("{}• {}", indent, format_inline(item)));
            idx += 1;
            continue;
        }

        out_lines.push(format_inline(line));
        idx += 1;
    }
    flush_quote(&mut quote_buf, &mut out_lines);

    let mut result = out_lines.join("\n");
    for (idx, block) in code_blocks.iter().enumerate() {
        result = result.replace(&format!("\x00CB{}\x00", idx), block);
    }
    result
}

fn render_code_block(lang: &str, escaped_code: &str) -> String {
    let valid_lang = !lang.is_empty()
        && lang
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-' | '#'));
    let inner = if valid_lang {
        format!(
            "<pre><code class=\"language-{}\">{}</code></pre>",
            escape_html(lang),
            escaped_code
        )
    } else {
        format!("<pre>{}</pre>", escaped_code)
    };
    if escaped_code.lines().count() >= 10 {
        format!("<blockquote expandable>{}</blockquote>", inner)
    } else {
        inner
    }
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    if trimmed.len() < 3 {
        return false;
    }
    let mut rule_char: Option<char> = None;
    let mut count = 0usize;
    for ch in trimmed.chars() {
        if ch == ' ' {
            continue;
        }
        if matches!(ch, '-' | '*' | '_') {
            match rule_char {
                None => {
                    rule_char = Some(ch);
                    count += 1;
                }
                Some(rc) if rc == ch => count += 1,
                _ => return false,
            }
        } else {
            return false;
        }
    }
    count >= 3
}

fn strip_unordered_list_item(line: &str) -> Option<(&str, &str)> {
    let indent_len = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent_len..];
    if let Some(item) = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("* ")) {
        if !item.trim().is_empty() {
            return Some((&line[..indent_len], item));
        }
    }
    None
}

fn strip_markdown_heading(line: &str) -> Option<&str> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let after = &line[hashes..];
        if let Some(rest) = after.strip_prefix(' ') {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

fn is_table_header_and_sep(header: &str, sep: &str) -> bool {
    if !header.contains('|') || !sep.contains('|') {
        return false;
    }
    if header.contains("\x00CB") || sep.contains("\x00CB") {
        return false;
    }
    let header_cells = split_table_row(header);
    let sep_cells = split_table_row(sep);
    if header_cells.is_empty() || sep_cells.len() != header_cells.len() {
        return false;
    }
    // Single-column tables must have outer pipes to avoid false positives
    if header_cells.len() == 1 && !(header.trim().starts_with('|') && header.trim().ends_with('|')) {
        return false;
    }
    sep_cells.iter().all(|cell| is_table_sep_cell(cell))
}

fn is_table_sep_cell(cell: &str) -> bool {
    let t = cell.trim();
    if t.is_empty() {
        return false;
    }
    let inner = t.strip_prefix(':').unwrap_or(t);
    let inner = inner.strip_suffix(':').unwrap_or(inner);
    !inner.is_empty() && inner.chars().all(|c| c == '-')
}

fn is_table_body_row(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || !trimmed.contains('|')
        || trimmed.contains("\x00CB")
        || trimmed.starts_with('>')
        || strip_markdown_heading(trimmed).is_some()
        || is_horizontal_rule(trimmed)
    {
        return false;
    }
    !split_table_row(line).is_empty()
}

/// Splits a Markdown table row into trimmed cell strings, respecting escaped pipes `\|`
/// and pipes inside inline code spans `` `a | b` ``.
fn split_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let mut cells: Vec<String> = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = 0usize;
    let mut in_code = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && i + 1 < chars.len() && chars[i + 1] == '|' && !in_code {
            current.push('|');
            i += 2;
            continue;
        }
        if ch == '`' {
            in_code = !in_code;
            current.push(ch);
            i += 1;
            continue;
        }
        if ch == '|' && !in_code {
            cells.push(current.trim().to_string());
            current.clear();
            i += 1;
            continue;
        }
        current.push(ch);
        i += 1;
    }
    cells.push(current.trim().to_string());

    // Drop leading/trailing empty cells produced by outer pipes `| a | b |`
    if trimmed.starts_with('|') && !cells.is_empty() && cells.first().is_some_and(String::is_empty)
    {
        cells.remove(0);
    }
    if trimmed.ends_with('|')
        && !trimmed.ends_with("\\|")
        && !cells.is_empty()
        && cells.last().is_some_and(String::is_empty)
    {
        cells.pop();
    }
    cells
}

/// Strips inline Markdown syntax from a table cell for plain-text `<pre>` rendering.
fn strip_inline_markdown_plain(cell: &str) -> String {
    let mut s = cell.to_string();
    // Replace markdown links `[label](url)` with `label`
    let mut unlinked = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(open_br) = rest.find('[') {
        unlinked.push_str(&rest[..open_br]);
        let after_br = &rest[open_br + 1..];
        if let Some(close_br) = after_br.find("](") {
            let label = &after_br[..close_br];
            let after_paren = &after_br[close_br + 2..];
            if let Some(close_paren) = after_paren.find(')') {
                let url = &after_paren[..close_paren];
                if (url.starts_with("https://") || url.starts_with("http://"))
                    && !url.chars().any(char::is_whitespace)
                    && !label.is_empty()
                {
                    unlinked.push_str(label);
                    rest = &after_paren[close_paren + 1..];
                    continue;
                }
            }
        }
        unlinked.push('[');
        rest = after_br;
    }
    unlinked.push_str(rest);
    s = unlinked;

    for marker in ["***", "**", "~~", "`"] {
        s = s.replace(marker, "");
    }
    // Strip paired `*italic*`
    let mut out = String::with_capacity(s.len());
    let mut r = s.as_str();
    while let Some(start) = r.find('*') {
        out.push_str(&r[..start]);
        let after = &r[start + 1..];
        if !after.starts_with(char::is_whitespace) {
            if let Some(end) = after.find('*') {
                let inner = &after[..end];
                if !inner.is_empty() && !inner.ends_with(char::is_whitespace) {
                    out.push_str(inner);
                    r = &after[end + 1..];
                    continue;
                }
            }
        }
        out.push('*');
        r = after;
    }
    out.push_str(r);
    out.trim().to_string()
}

fn render_markdown_table(headers: &[String], rows: &[Vec<String>]) -> String {
    let col_count = headers
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    if col_count == 0 {
        return String::new();
    }

    let plain_headers: Vec<String> = (0..col_count)
        .map(|c| {
            headers
                .get(c)
                .map(|s| strip_inline_markdown_plain(s))
                .unwrap_or_default()
        })
        .collect();
    let plain_rows: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            (0..col_count)
                .map(|c| {
                    row.get(c)
                        .map(|s| strip_inline_markdown_plain(s))
                        .unwrap_or_default()
                })
                .collect()
        })
        .collect();

    let mut col_widths = vec![0usize; col_count];
    for (c, h) in plain_headers.iter().enumerate() {
        col_widths[c] = col_widths[c].max(h.chars().count());
    }
    for row in &plain_rows {
        for (c, cell) in row.iter().enumerate() {
            col_widths[c] = col_widths[c].max(cell.chars().count());
        }
    }

    let total_width =
        col_widths.iter().sum::<usize>() + col_count.saturating_sub(1).saturating_mul(3);
    let max_cell = col_widths.iter().copied().max().unwrap_or(0);

    // Compact table -> clean aligned monospace <pre> block
    if total_width <= TABLE_PRE_MAX_WIDTH && max_cell <= TABLE_PRE_MAX_CELL_WIDTH {
        let mut pre_lines: Vec<String> = Vec::with_capacity(plain_rows.len() + 2);
        let format_row = |cells: &[String]| -> String {
            let mut line = String::new();
            for (c, cell) in cells.iter().enumerate() {
                if c > 0 {
                    line.push_str(" │ ");
                }
                line.push_str(cell);
                if c + 1 < col_count {
                    let pad = col_widths[c].saturating_sub(cell.chars().count());
                    for _ in 0..pad {
                        line.push(' ');
                    }
                }
            }
            line.trim_end().to_string()
        };

        pre_lines.push(format_row(&plain_headers));
        let sep_line: String = col_widths
            .iter()
            .enumerate()
            .map(|(c, &w)| {
                let width = w.max(1);
                if c == 0 {
                    "─".repeat(width + usize::from(col_count > 1))
                } else if c + 1 == col_count {
                    "─".repeat(width + 1)
                } else {
                    "─".repeat(width + 2)
                }
            })
            .collect::<Vec<_>>()
            .join("┼");
        pre_lines.push(sep_line);

        for row in &plain_rows {
            pre_lines.push(format_row(row));
        }

        let escaped = escape_html(&pre_lines.join("\n"));
        let pre = format!("<pre>{}</pre>", escaped);
        return if pre_lines.len() >= TABLE_PRE_COLLAPSE_LINES {
            format!("<blockquote expandable>{}</blockquote>", pre)
        } else {
            pre
        };
    }

    // Wide 2-column table -> compact `• <b>Key</b> — Value` list
    if col_count == 2 {
        let mut lines = Vec::with_capacity(rows.len());
        for row in rows {
            let k_raw = row.first().map(String::as_str).unwrap_or("");
            let v_raw = row.get(1).map(String::as_str).unwrap_or("");
            let k_html = format_inline(k_raw).replace("<b>", "").replace("</b>", "");
            let v_html = format_inline(v_raw);
            if k_html.is_empty() && v_html.is_empty() {
                continue;
            }
            if v_html.is_empty() {
                lines.push(format!("• <b>{}</b>", k_html));
            } else {
                lines.push(format!("• <b>{}</b> — {}", k_html, v_html));
            }
        }
        return lines.join("\n");
    }

    // Wide 3+ column table -> structured bullet cards
    let mut cards: Vec<String> = Vec::with_capacity(rows.len());
    for row in rows {
        let mut card_lines: Vec<String> = Vec::new();
        let title_raw = row.first().map(String::as_str).unwrap_or("");
        let title_html = format_inline(title_raw)
            .replace("<b>", "")
            .replace("</b>", "");
        if !title_html.is_empty() {
            card_lines.push(format!("▸ <b>{}</b>", title_html));
        } else if let Some(first_hdr) = headers.first() {
            card_lines.push(format!("▸ <b>{}</b>", escape_html(first_hdr)));
        }
        for c in 1..col_count {
            let val_raw = row.get(c).map(String::as_str).unwrap_or("").trim();
            if val_raw.is_empty() {
                continue;
            }
            let hdr_plain = plain_headers.get(c).map(String::as_str).unwrap_or("");
            let val_html = format_inline(val_raw);
            if hdr_plain.is_empty() {
                card_lines.push(format!("  • {}", val_html));
            } else {
                card_lines.push(format!("  <i>{}:</i> {}", escape_html(hdr_plain), val_html));
            }
        }
        if !card_lines.is_empty() {
            cards.push(card_lines.join("\n"));
        }
    }
    cards.join("\n\n")
}

/// Formats inline Markdown (`code`, [label](https://...), ***bold italic***, **bold**, *italic*,
/// _italic_, ~~strike~~) into Telegram HTML.
fn format_inline(line: &str) -> String {
    // Preserve code block placeholders untouched
    if line.contains("\x00CB") && line.trim().starts_with("\x00CB") && line.trim().ends_with('\x00')
    {
        return line.to_string();
    }

    // 1. Stash inline `code` spans first
    let mut inline_codes: Vec<String> = Vec::new();
    let mut buf = String::with_capacity(line.len());
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        if chars[i] == '`' {
            if let Some(end_rel) = chars[i + 1..].iter().position(|&c| c == '`') {
                let end = i + 1 + end_rel;
                if end > i + 1 {
                    let snippet: String = chars[i + 1..end].iter().collect();
                    let token = format!("\x00IC{}\x00", inline_codes.len());
                    inline_codes.push(format!("<code>{}</code>", escape_html(&snippet)));
                    buf.push_str(&token);
                    i = end + 1;
                    continue;
                }
            }
        }
        buf.push(chars[i]);
        i += 1;
    }

    // 2. Escape HTML on the remaining text
    let escaped = escape_html(&buf);

    // 3. Stash links [label](https://...) so URLs are never touched by bold/italic/strike
    let mut links: Vec<String> = Vec::new();
    let after_links = stash_markdown_links(&escaped, &mut links);

    // 4. Inline emphasis on non-link text
    let formatted = format_inline_emphasis(&after_links);

    // 5. Restore links, then inline code spans
    let mut final_line = formatted;
    for (idx, link) in links.iter().enumerate() {
        final_line = final_line.replace(&format!("\x00LN{}\x00", idx), link);
    }
    for (idx, code) in inline_codes.iter().enumerate() {
        final_line = final_line.replace(&format!("\x00IC{}\x00", idx), code);
    }
    final_line
}

fn format_inline_emphasis(input: &str) -> String {
    // ***bold italic*** first (requiring non-whitespace inside boundaries)
    let s = replace_bold_italic(input);
    // **bold** (shifting closing ** past trailing * in `**bold *italic***` to avoid crossing tags)
    let s = replace_bold(&s);
    // ~~strikethrough~~
    let s = replace_paired_delim(&s, "~~", "<s>", "</s>");
    // *italic*
    let s = replace_italic(&s);
    // _italic_ (strict word-boundary aware so snake_case_ids stay untouched)
    replace_underscore_italic(&s)
}

fn replace_bold_italic(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("***") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 3..];
        if after_start.is_empty() || after_start.starts_with(char::is_whitespace) {
            out.push_str("***");
            rest = after_start;
            continue;
        }
        let Some(end) = after_start.find("***") else {
            out.push_str("***");
            rest = after_start;
            continue;
        };
        let inner = &after_start[..end];
        if inner.is_empty() || inner.ends_with(char::is_whitespace) {
            out.push_str("***");
            rest = after_start;
            continue;
        }
        out.push_str("<b><i>");
        out.push_str(inner);
        out.push_str("</i></b>");
        rest = &after_start[end + 3..];
    }
    out.push_str(rest);
    out
}

fn replace_bold(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("**") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 2..];
        let Some(mut end) = after_start.find("**") else {
            out.push_str("**");
            rest = after_start;
            continue;
        };
        // Handle `**bold with *italic***` where closing `*` immediately precedes closing `**`.
        if after_start[end..].starts_with("***") {
            end += 1;
        }
        let inner = &after_start[..end];
        if inner.is_empty() {
            out.push_str("****");
        } else {
            out.push_str("<b>");
            out.push_str(inner);
            out.push_str("</b>");
        }
        rest = &after_start[end + 2..];
    }
    out.push_str(rest);
    out
}

fn stash_markdown_links(input: &str, links: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open_br) = rest.find('[') {
        out.push_str(&rest[..open_br]);
        let after_br = &rest[open_br + 1..];
        let Some(close_br) = after_br.find("](") else {
            out.push('[');
            rest = after_br;
            continue;
        };
        let label = &after_br[..close_br];
        let after_paren = &after_br[close_br + 2..];
        let Some(close_paren) = after_paren.find(')') else {
            out.push('[');
            rest = after_br;
            continue;
        };
        let url = &after_paren[..close_paren];
        let valid_url = (url.starts_with("https://") || url.starts_with("http://"))
            && !url.chars().any(char::is_whitespace);
        if valid_url && !label.is_empty() {
            let formatted_label = format_inline_emphasis(label);
            let token = format!("\x00LN{}\x00", links.len());
            links.push(format!("<a href=\"{}\">{}</a>", url, formatted_label));
            out.push_str(&token);
            rest = &after_paren[close_paren + 1..];
        } else {
            out.push('[');
            rest = after_br;
        }
    }
    out.push_str(rest);
    out
}

fn replace_paired_delim(input: &str, delim: &str, open_tag: &str, close_tag: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find(delim) {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + delim.len()..];
        let Some(end) = after_start.find(delim) else {
            out.push_str(delim);
            rest = after_start;
            continue;
        };
        let inner = &after_start[..end];
        if inner.is_empty() {
            out.push_str(delim);
            out.push_str(delim);
        } else {
            out.push_str(open_tag);
            out.push_str(inner);
            out.push_str(close_tag);
        }
        rest = &after_start[end + delim.len()..];
    }
    out.push_str(rest);
    out
}

fn replace_italic(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('*') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        // Avoid bullet lists like "* item"
        if after_start.starts_with(char::is_whitespace) || after_start.is_empty() {
            out.push('*');
            rest = after_start;
            continue;
        }
        let Some(end) = after_start.find('*') else {
            out.push('*');
            rest = after_start;
            continue;
        };
        let inner = &after_start[..end];
        if inner.is_empty() || inner.ends_with(char::is_whitespace) {
            out.push('*');
            rest = after_start;
            continue;
        }
        out.push_str("<i>");
        out.push_str(inner);
        out.push_str("</i>");
        rest = &after_start[end + 1..];
    }
    out.push_str(rest);
    out
}

fn replace_underscore_italic(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;

    while i < chars.len() {
        if chars[i] == '_' {
            let prev_is_word = i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_');
            let next_ok = i + 1 < chars.len()
                && !chars[i + 1].is_whitespace()
                && chars[i + 1] != '_';
            if !prev_is_word && next_ok {
                if let Some(end_rel) = chars[i + 1..].iter().position(|&c| c == '_') {
                    let end = i + 1 + end_rel;
                    let after_is_word = end + 1 < chars.len()
                        && (chars[end + 1].is_alphanumeric() || chars[end + 1] == '_');
                    let inner_ok = end > i + 1 && !chars[end - 1].is_whitespace();
                    if inner_ok && !after_is_word {
                        let inner: String = chars[i + 1..end].iter().collect();
                        out.push_str("<i>");
                        out.push_str(&inner);
                        out.push_str("</i>");
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Extracts optional `[[BTN:Label|Value]]` quick-reply tags from an agent response.
/// Ignores tags inside fenced code blocks (```...```) so quoted code or external
/// file contents cannot inject hidden action buttons.
/// Returns `(cleaned_text, buttons)` where each button is `(label, callback_value)`.
pub fn extract_inline_buttons(raw: &str) -> (String, Vec<(String, String)>) {
    let mut buttons = Vec::new();
    let mut out = String::with_capacity(raw.len());
    let mut in_fence = false;

    for (idx, line) in raw.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            out.push_str(line);
            continue;
        }
        if in_fence || !line.contains("[[BTN:") {
            out.push_str(line);
            continue;
        }

        let mut rest = line;
        while let Some(start) = rest.find("[[BTN:") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 6..];
            let Some(end) = after.find("]]") else {
                out.push_str("[[BTN:");
                rest = after;
                continue;
            };
            let spec = &after[..end];
            let (label, value) = match spec.split_once('|') {
                Some((l, v)) => (l.trim(), v.trim()),
                None => (spec.trim(), spec.trim()),
            };
            if !label.is_empty() {
                let val = if value.is_empty() { label } else { value };
                buttons.push((label.to_string(), val.to_string()));
            }
            rest = &after[end + 2..];
        }
        out.push_str(rest);
    }

    (out.trim().to_string(), buttons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_markdown_to_telegram_html() {
        let md = "# Status\n\n**Online** on `127.0.0.1:4567` with *fast* link [Veron](https://example.com).\n\n> quoted note\n\n```rust\nlet x = 1 < 2;\n```";
        let html = format_markdown_to_html(md);
        assert!(html.contains("<b>Status</b>"));
        assert!(html.contains("<b>Online</b>"));
        assert!(html.contains("<code>127.0.0.1:4567</code>"));
        assert!(html.contains("<i>fast</i>"));
        assert!(html.contains("<a href=\"https://example.com\">Veron</a>"));
        assert!(html.contains("<blockquote>quoted note</blockquote>"));
        assert!(html.contains("<pre><code class=\"language-rust\">let x = 1 &lt; 2;</code></pre>"));
    }

    #[test]
    fn renders_compact_markdown_table_as_aligned_pre() {
        let md = "| Service | Status | Port |\n| --- | --- | --- |\n| veron-bridge | **active** | `4567` |\n| nginx | stopped | `80` |";
        let html = format_markdown_to_html(md);
        assert!(html.starts_with("<pre>"));
        assert!(html.ends_with("</pre>"));
        assert!(!html.contains("| --- |"));
        assert!(html.contains("Service      │ Status  │ Port"));
        assert!(html.contains("veron-bridge │ active  │ 4567"));
        assert!(html.contains("nginx        │ stopped │ 80"));
    }

    #[test]
    fn renders_wide_two_column_table_as_clean_bullets() {
        let md = "| Setting | Description |\n| --- | --- |\n| `MEDIA_MAX_FILE_MB` | Maximum size of a single incoming attachment in megabytes |\n| **MEDIA_RETENTION_DAYS** | Number of days to retain downloaded attachments before cleanup |";
        let html = format_markdown_to_html(md);
        assert!(!html.contains("<pre>"));
        assert!(!html.contains("| --- |"));
        assert!(html.contains("• <b><code>MEDIA_MAX_FILE_MB</code></b> — Maximum size"));
        assert!(html.contains("• <b>MEDIA_RETENTION_DAYS</b> — Number of days"));
        assert!(!html.contains("<b><b>"));
    }

    #[test]
    fn renders_wide_multi_column_table_as_structured_cards() {
        let md = "| Component | File | Purpose | Status |\n| --- | --- | --- | --- |\n| Formatter | `src/format.rs` | Converts Markdown tables and inline styles to Telegram HTML | **Done** |\n| Album buffer | `src/daemon.rs` | Collects `media_group_id` photos before starting an agent turn | Ready |";
        let html = format_markdown_to_html(md);
        assert!(!html.contains("<pre>"));
        assert!(!html.contains("| --- |"));
        assert!(html.contains("▸ <b>Formatter</b>"));
        assert!(html.contains("<i>File:</i> <code>src/format.rs</code>"));
        assert!(html.contains("<i>Status:</i> <b>Done</b>"));
        assert!(html.contains("▸ <b>Album buffer</b>"));
        assert!(html.contains("<code>media_group_id</code>"));
    }

    #[test]
    fn table_handles_escaped_pipes_and_code_pipes() {
        let md = "| Expr | Meaning |\n| --- | --- |\n| `a | b` | bitwise OR |\n| x \\| y | literal pipe |";
        let html = format_markdown_to_html(md);
        assert!(html.starts_with("<pre>"));
        assert!(html.contains("a | b"));
        assert!(html.contains("x | y"));
        assert!(html.contains("bitwise OR"));
    }

    #[test]
    fn handles_nested_emphasis_links_strike_lists_and_hr() {
        let md = "# **Title**\n\n***bold italic*** and **bold with *italic*** and ~~old~~ and _note_.\nKeep snake_case_name intact.\n[Check **docs**](https://example.com/a*b*c_d)\n\n- first item\n  - nested item\n\n---";
        let html = format_markdown_to_html(md);
        assert!(html.contains("<b>Title</b>"));
        assert!(!html.contains("<b><b>"));
        assert!(html.contains("<b><i>bold italic</i></b>"));
        assert!(html.contains("<b>bold with <i>italic</i></b>"));
        assert!(html.contains("<s>old</s>"));
        assert!(html.contains("<i>note</i>"));
        assert!(html.contains("snake_case_name"));
        assert!(html.contains("<a href=\"https://example.com/a*b*c_d\">Check <b>docs</b></a>"));
        assert!(html.contains("• first item"));
        assert!(html.contains("  • nested item"));
        assert!(html.contains("──────────"));
    }

    #[test]
    fn collapses_long_code_blocks() {
        let body = (0..12)
            .map(|i| format!("line {}", i))
            .collect::<Vec<_>>()
            .join("\n");
        let md = format!("```\n{}\n```", body);
        let html = format_markdown_to_html(&md);
        assert!(html.starts_with("<blockquote expandable><pre>"));
        assert!(html.ends_with("</pre></blockquote>"));
    }

    #[test]
    fn extracts_inline_btn_tags() {
        let raw = "Pick one:\n[[BTN:Yes|Proceed]] [[BTN:No]]";
        let (cleaned, btns) = extract_inline_buttons(raw);
        assert_eq!(cleaned, "Pick one:");
        assert_eq!(
            btns,
            vec![
                ("Yes".to_string(), "Proceed".to_string()),
                ("No".to_string(), "No".to_string())
            ]
        );
    }

    #[test]
    fn formats_durations_cleanly() {
        assert_eq!(format_duration_short(9), "9s");
        assert_eq!(format_duration_short(125), "2m 05s");
        assert_eq!(format_duration_short(3661), "1h 01m");
    }
}
