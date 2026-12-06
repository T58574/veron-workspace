//! Telegram Bot API 10.5 Rich Messages (`InputRichMessage` / `InputRichBlock` / `RichText`)
//! and Markdown -> `InputRichMessage` converter.
//!
//! Field names strictly match the official Telegram Bot API 10.5 specification:
//! - `InputRichMessage`: `{ blocks: Vec<InputRichBlock> }` (up to 32,768 UTF-8 chars, 500 blocks)
//! - `InputRichBlockTable`: `type = "table"`, `cells`, `is_bordered`, `is_striped`, `is_compact`
//! - `RichBlockTableCell`: `text`, `is_header`, `align` ("left"|"center"|"right"), `valign` ("top"|"middle"|"bottom")

use serde::Serialize;

/// Telegram Bot API 10.5 Rich Message limits (with safety headroom).
pub const RICH_MAX_CHARS: usize = 30_000;
pub const RICH_MAX_BLOCKS: usize = 450;
pub const RICH_MAX_TABLE_COLS: usize = 20;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct InputRichMessage {
    pub blocks: Vec<InputRichBlock>,
}

impl InputRichMessage {
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Rough count of all blocks including nested children (Telegram cap: 500).
    pub fn total_block_count(&self) -> usize {
        self.blocks.iter().map(InputRichBlock::nested_count).sum()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputRichBlock {
    Paragraph {
        text: RichText,
    },
    Heading {
        text: RichText,
        size: u8,
    },
    Pre {
        text: RichText,
        #[serde(skip_serializing_if = "Option::is_none")]
        language: Option<String>,
    },
    Divider,
    MathematicalExpression {
        expression: String,
    },
    List {
        items: Vec<InputRichBlockListItem>,
    },
    Blockquote {
        blocks: Vec<InputRichBlock>,
    },
    ExpandableBlockquote {
        blocks: Vec<InputRichBlock>,
    },
    Table {
        cells: Vec<Vec<RichBlockTableCell>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        is_bordered: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        is_striped: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        is_compact: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        caption: Option<RichText>,
    },
}

impl InputRichBlock {
    fn nested_count(&self) -> usize {
        match self {
            Self::Paragraph { .. }
            | Self::Heading { .. }
            | Self::Pre { .. }
            | Self::Divider
            | Self::MathematicalExpression { .. } => 1,
            Self::List { items } => {
                1 + items
                    .iter()
                    .map(|it| 1 + it.blocks.iter().map(Self::nested_count).sum::<usize>())
                    .sum::<usize>()
            }
            Self::Blockquote { blocks } | Self::ExpandableBlockquote { blocks } => {
                1 + blocks.iter().map(Self::nested_count).sum::<usize>()
            }
            Self::Table { cells, .. } => 1 + cells.len(),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct InputRichBlockListItem {
    pub blocks: Vec<InputRichBlock>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_checkbox: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_checked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<u32>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub item_type: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RichBlockTableCell {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<RichText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_header: Option<bool>,
    pub align: &'static str,
    pub valign: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(untagged)]
pub enum RichText {
    Plain(String),
    Seq(Vec<RichText>),
    Styled(Box<RichTextStyled>),
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RichTextStyled {
    Bold { text: RichText },
    Italic { text: RichText },
    Strikethrough { text: RichText },
    Code { text: RichText },
    Url { text: RichText, url: String },
    MathematicalExpression { expression: String },
}

impl RichText {
    pub fn plain(s: impl Into<String>) -> Self {
        Self::Plain(s.into())
    }

    fn from_parts(parts: Vec<RichText>) -> Self {
        let mut merged: Vec<RichText> = Vec::with_capacity(parts.len());
        for part in parts {
            match part {
                RichText::Plain(s) if s.is_empty() => continue,
                RichText::Plain(s) => {
                    if let Some(RichText::Plain(prev)) = merged.last_mut() {
                        prev.push_str(&s);
                    } else {
                        merged.push(RichText::Plain(s));
                    }
                }
                other => merged.push(other),
            }
        }
        match merged.len() {
            0 => RichText::Plain(String::new()),
            1 => merged.into_iter().next().unwrap(),
            _ => RichText::Seq(merged),
        }
    }
}

/// Converts a Markdown document into one or more `InputRichMessage` chunks that respect
/// Telegram Bot API 10.5 limits (32,768 chars and 500 blocks per message).
pub fn markdown_to_rich_messages(markdown: &str) -> Vec<InputRichMessage> {
    let trimmed = markdown.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let raw_chunks = if trimmed.chars().count() <= RICH_MAX_CHARS {
        vec![trimmed.to_string()]
    } else {
        crate::telegram::split_markdown_chunks(trimmed, RICH_MAX_CHARS)
    };

    let mut messages = Vec::new();
    for chunk in raw_chunks {
        let msg = markdown_to_rich_message(&chunk);
        if msg.is_empty() {
            continue;
        }
        if msg.total_block_count() <= RICH_MAX_BLOCKS {
            messages.push(msg);
        } else {
            // Partition blocks across multiple rich messages when exceeding 500-block cap.
            let mut cur_blocks = Vec::new();
            let mut cur_count = 0usize;
            for blk in msg.blocks {
                let cnt = blk.nested_count();
                if cur_count + cnt > RICH_MAX_BLOCKS && !cur_blocks.is_empty() {
                    messages.push(InputRichMessage {
                        blocks: std::mem::take(&mut cur_blocks),
                    });
                    cur_count = 0;
                }
                cur_blocks.push(blk);
                cur_count += cnt;
            }
            if !cur_blocks.is_empty() {
                messages.push(InputRichMessage { blocks: cur_blocks });
            }
        }
    }
    messages
}

/// Converts Markdown into a single `InputRichMessage` block tree.
pub fn markdown_to_rich_message(markdown: &str) -> InputRichMessage {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut blocks: Vec<InputRichBlock> = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // 1. Fenced code block ```lang ... ```
        if let Some(after_ticks) = trimmed.strip_prefix("```") {
            let lang_raw = after_ticks.trim();
            let language = if !lang_raw.is_empty()
                && lang_raw
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-' | '#'))
            {
                Some(lang_raw.to_string())
            } else {
                None
            };
            i += 1;
            let mut code_lines: Vec<&str> = Vec::new();
            while i < lines.len() {
                if lines[i].trim().starts_with("```") {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            let code_str = code_lines.join("\n");
            let pre_block = InputRichBlock::Pre {
                text: RichText::plain(code_str),
                language,
            };
            if code_lines.len() >= 12 {
                blocks.push(InputRichBlock::ExpandableBlockquote {
                    blocks: vec![pre_block],
                });
            } else {
                blocks.push(pre_block);
            }
            continue;
        }

        // 2. Display math block $$...$$
        if let Some(after_dollars) = trimmed.strip_prefix("$$") {
            let rest_same_line = after_dollars.trim();
            if let Some(expr) = rest_same_line.strip_suffix("$$") {
                let expr = expr.trim();
                if !expr.is_empty() {
                    blocks.push(InputRichBlock::MathematicalExpression {
                        expression: expr.to_string(),
                    });
                    i += 1;
                    continue;
                }
            } else {
                i += 1;
                let mut expr_lines: Vec<&str> = Vec::new();
                if !rest_same_line.is_empty() {
                    expr_lines.push(rest_same_line);
                }
                while i < lines.len() {
                    let l = lines[i].trim();
                    if let Some(before) = l.strip_suffix("$$") {
                        if !before.trim().is_empty() {
                            expr_lines.push(before.trim());
                        }
                        i += 1;
                        break;
                    }
                    expr_lines.push(lines[i]);
                    i += 1;
                }
                let expr = expr_lines.join("\n").trim().to_string();
                if !expr.is_empty() {
                    blocks.push(InputRichBlock::MathematicalExpression { expression: expr });
                }
                continue;
            }
        }

        // 3. Markdown Table
        if i + 1 < lines.len() && is_table_header_and_sep(lines[i], lines[i + 1]) {
            let headers = split_table_row(lines[i]);
            let alignments = parse_table_alignments(lines[i + 1], headers.len());
            let mut body_rows: Vec<Vec<String>> = Vec::new();
            i += 2;
            while i < lines.len() && is_table_body_row(lines[i]) {
                body_rows.push(split_table_row(lines[i]));
                i += 1;
            }
            if let Some(table_block) = build_rich_table(&headers, &alignments, &body_rows) {
                blocks.push(table_block);
            }
            continue;
        }

        // 4. Horizontal rule -> Divider
        if is_horizontal_rule(trimmed) {
            blocks.push(InputRichBlock::Divider);
            i += 1;
            continue;
        }

        // 5. Headings `# Title` .. `###### Title`
        if let Some((level, title)) = parse_heading(trimmed) {
            blocks.push(InputRichBlock::Heading {
                text: parse_rich_inline(title),
                size: level,
            });
            i += 1;
            continue;
        }

        // 6. Blockquote `> ...` (collapsible when >= 7 lines or > 600 chars)
        if trimmed.starts_with("> ") || trimmed == ">" {
            let mut quote_lines: Vec<&str> = Vec::new();
            let mut char_count = 0usize;
            while i < lines.len() {
                let t = lines[i].trim_start();
                if let Some(q) = t.strip_prefix("> ") {
                    char_count += q.chars().count();
                    quote_lines.push(q);
                    i += 1;
                } else if t == ">" {
                    quote_lines.push("");
                    i += 1;
                } else {
                    break;
                }
            }
            let inner_text = quote_lines.join("\n").trim().to_string();
            let inner_blocks = vec![InputRichBlock::Paragraph {
                text: parse_rich_inline(&inner_text),
            }];
            if quote_lines.len() >= 7 || char_count > 600 {
                blocks.push(InputRichBlock::ExpandableBlockquote {
                    blocks: inner_blocks,
                });
            } else {
                blocks.push(InputRichBlock::Blockquote {
                    blocks: inner_blocks,
                });
            }
            continue;
        }

        // 7. Lists (unordered `- ` / `* `, checkboxes `- [ ]` / `- [x]`, ordered `1. `)
        if parse_list_item_line(line).is_some() {
            let mut items: Vec<InputRichBlockListItem> = Vec::new();
            while i < lines.len() {
                if let Some(item) = parse_list_item_line(lines[i]) {
                    items.push(item);
                    i += 1;
                } else {
                    break;
                }
            }
            if !items.is_empty() {
                blocks.push(InputRichBlock::List { items });
            }
            continue;
        }

        // 8. Regular paragraph: merge consecutive plain lines until a blank line or block starter
        let mut para_lines: Vec<&str> = vec![line];
        i += 1;
        while i < lines.len() {
            let next = lines[i];
            let nt = next.trim();
            if nt.is_empty()
                || nt.starts_with("```")
                || nt.starts_with("$$")
                || nt.starts_with("> ")
                || nt == ">"
                || is_horizontal_rule(nt)
                || parse_heading(nt).is_some()
                || parse_list_item_line(next).is_some()
                || (i + 1 < lines.len() && is_table_header_and_sep(next, lines[i + 1]))
            {
                break;
            }
            para_lines.push(next);
            i += 1;
        }
        let joined = para_lines.join("\n");
        blocks.push(InputRichBlock::Paragraph {
            text: parse_rich_inline(&joined),
        });
    }

    InputRichMessage { blocks }
}

fn parse_heading(trimmed: &str) -> Option<(u8, &str)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        if let Some(rest) = trimmed[hashes..].strip_prefix(' ') {
            let title = rest.trim();
            if !title.is_empty() {
                return Some((hashes as u8, title));
            }
        }
    }
    None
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

fn parse_list_item_line(line: &str) -> Option<InputRichBlockListItem> {
    let trimmed = line.trim_start();
    // Unordered or checkbox: `- `, `* `
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
    {
        let (has_checkbox, is_checked, content) = if let Some(c) = rest.strip_prefix("[ ] ") {
            (Some(true), None, c)
        } else if let Some(c) = rest
            .strip_prefix("[x] ")
            .or_else(|| rest.strip_prefix("[X] "))
        {
            (Some(true), Some(true), c)
        } else {
            (None, None, rest)
        };
        let content = content.trim();
        if content.is_empty() {
            return None;
        }
        return Some(InputRichBlockListItem {
            blocks: vec![InputRichBlock::Paragraph {
                text: parse_rich_inline(content),
            }],
            has_checkbox,
            is_checked,
            value: None,
            item_type: None,
        });
    }

    // Ordered: `1. item`
    let digit_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 && digit_len <= 4 {
        let after_digits = &trimmed[digit_len..];
        if let Some(content) = after_digits.strip_prefix(". ") {
            let content = content.trim();
            if !content.is_empty() {
                if let Ok(num) = trimmed[..digit_len].parse::<u32>() {
                    return Some(InputRichBlockListItem {
                        blocks: vec![InputRichBlock::Paragraph {
                            text: parse_rich_inline(content),
                        }],
                        has_checkbox: None,
                        is_checked: None,
                        value: Some(num),
                        item_type: Some("1"),
                    });
                }
            }
        }
    }

    None
}

fn is_table_header_and_sep(header: &str, sep: &str) -> bool {
    if !header.contains('|') || !sep.contains('|') {
        return false;
    }
    let header_cells = split_table_row(header);
    let sep_cells = split_table_row(sep);
    if header_cells.is_empty() || sep_cells.len() != header_cells.len() {
        return false;
    }
    if header_cells.len() == 1 && !(header.trim().starts_with('|') && header.trim().ends_with('|')) {
        return false;
    }
    sep_cells.iter().all(|c| is_table_sep_cell(c))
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
        || trimmed.starts_with('>')
        || trimmed.starts_with("```")
        || parse_heading(trimmed).is_some()
        || is_horizontal_rule(trimmed)
    {
        return false;
    }
    !split_table_row(line).is_empty()
}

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

    if trimmed.starts_with('|') && cells.first().is_some_and(String::is_empty) {
        cells.remove(0);
    }
    if trimmed.ends_with('|')
        && !trimmed.ends_with("\\|")
        && cells.last().is_some_and(String::is_empty)
    {
        cells.pop();
    }
    cells
}

fn parse_table_alignments(sep_line: &str, col_count: usize) -> Vec<&'static str> {
    let sep_cells = split_table_row(sep_line);
    (0..col_count)
        .map(|idx| {
            let t = sep_cells.get(idx).map(|s| s.trim()).unwrap_or("");
            match (t.starts_with(':'), t.ends_with(':')) {
                (true, true) => "center",
                (false, true) => "right",
                _ => "left",
            }
        })
        .collect()
}

fn build_rich_table(
    headers: &[String],
    alignments: &[&'static str],
    body_rows: &[Vec<String>],
) -> Option<InputRichBlock> {
    let col_count = headers.len().min(RICH_MAX_TABLE_COLS);
    if col_count == 0 {
        return None;
    }

    let mut cells: Vec<Vec<RichBlockTableCell>> = Vec::with_capacity(body_rows.len() + 1);

    let header_row: Vec<RichBlockTableCell> = (0..col_count)
        .map(|c| {
            let raw = headers.get(c).map(String::as_str).unwrap_or("");
            RichBlockTableCell {
                text: Some(parse_rich_inline(raw)),
                is_header: Some(true),
                align: alignments.get(c).copied().unwrap_or("left"),
                valign: "middle",
            }
        })
        .collect();
    cells.push(header_row);

    for row in body_rows {
        let r: Vec<RichBlockTableCell> = (0..col_count)
            .map(|c| {
                let raw = row.get(c).map(String::as_str).unwrap_or("");
                let text = if raw.trim().is_empty() {
                    Some(RichText::plain(""))
                } else {
                    Some(parse_rich_inline(raw))
                };
                RichBlockTableCell {
                    text,
                    is_header: None,
                    align: alignments.get(c).copied().unwrap_or("left"),
                    valign: "top",
                }
            })
            .collect();
        cells.push(r);
    }

    Some(InputRichBlock::Table {
        cells,
        is_bordered: Some(true),
        is_striped: Some(true),
        is_compact: if col_count >= 4 { Some(true) } else { None },
        caption: None,
    })
}

/// Parses inline Markdown into a `RichText` tree:
/// `` `code` ``, `[label](https://...)`, `$math$`, `***bold italic***`, `**bold**`,
/// `~~strike~~`, `*italic*`, `_italic_`.
pub fn parse_rich_inline(input: &str) -> RichText {
    parse_rich_inline_depth(input, 0)
}

fn parse_rich_inline_depth(input: &str, depth: usize) -> RichText {
    if input.is_empty() || depth >= 8 {
        return RichText::plain(input);
    }

    let mut parts: Vec<RichText> = Vec::new();
    let mut plain_buf = String::new();
    let mut rest = input;

    let flush_plain = |buf: &mut String, out: &mut Vec<RichText>| {
        if !buf.is_empty() {
            out.push(RichText::Plain(std::mem::take(buf)));
        }
    };

    while !rest.is_empty() {
        // 1. Inline code `...`
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                if end > 0 {
                    flush_plain(&mut plain_buf, &mut parts);
                    parts.push(RichText::Styled(Box::new(RichTextStyled::Code {
                        text: RichText::plain(&after[..end]),
                    })));
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }

        // 2. Link [label](https://...)
        if let Some(after_br) = rest.strip_prefix('[') {
            if let Some(close_br) = after_br.find("](") {
                let label = &after_br[..close_br];
                let after_paren = &after_br[close_br + 2..];
                if let Some(close_paren) = after_paren.find(')') {
                    let url = &after_paren[..close_paren];
                    let valid_url = (url.starts_with("https://") || url.starts_with("http://"))
                        && !url.chars().any(char::is_whitespace);
                    if valid_url && !label.is_empty() {
                        flush_plain(&mut plain_buf, &mut parts);
                        parts.push(RichText::Styled(Box::new(RichTextStyled::Url {
                            text: parse_rich_inline_depth(label, depth + 1),
                            url: url.to_string(),
                        })));
                        rest = &after_paren[close_paren + 1..];
                        continue;
                    }
                }
            }
        }

        // 3. Inline math $expr$ (no leading/trailing whitespace, not $$)
        if let Some(after) = rest.strip_prefix('$') {
            if !after.starts_with('$') && !after.starts_with(char::is_whitespace) {
                if let Some(end) = after.find('$') {
                    let expr = &after[..end];
                    if !expr.is_empty()
                        && !expr.ends_with(char::is_whitespace)
                        && !expr.contains('\n')
                        && !expr.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',')
                    {
                        flush_plain(&mut plain_buf, &mut parts);
                        parts.push(RichText::Styled(Box::new(
                            RichTextStyled::MathematicalExpression {
                                expression: expr.to_string(),
                            },
                        )));
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
        }

        // 4. ***bold italic***
        if let Some(after) = rest.strip_prefix("***") {
            if !after.is_empty() && !after.starts_with(char::is_whitespace) {
                if let Some(end) = after.find("***") {
                    let inner = &after[..end];
                    if !inner.is_empty() && !inner.ends_with(char::is_whitespace) {
                        flush_plain(&mut plain_buf, &mut parts);
                        parts.push(RichText::Styled(Box::new(RichTextStyled::Bold {
                            text: RichText::Styled(Box::new(RichTextStyled::Italic {
                                text: parse_rich_inline_depth(inner, depth + 1),
                            })),
                        })));
                        rest = &after[end + 3..];
                        continue;
                    }
                }
            }
        }

        // 5. **bold**
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(mut end) = after.find("**") {
                if after[end..].starts_with("***") {
                    end += 1;
                }
                let inner = &after[..end];
                if !inner.is_empty() {
                    flush_plain(&mut plain_buf, &mut parts);
                    parts.push(RichText::Styled(Box::new(RichTextStyled::Bold {
                        text: parse_rich_inline_depth(inner, depth + 1),
                    })));
                    rest = &after[end + 2..];
                    continue;
                }
            }
        }

        // 6. ~~strikethrough~~
        if let Some(after) = rest.strip_prefix("~~") {
            if let Some(end) = after.find("~~") {
                let inner = &after[..end];
                if !inner.is_empty() {
                    flush_plain(&mut plain_buf, &mut parts);
                    parts.push(RichText::Styled(Box::new(RichTextStyled::Strikethrough {
                        text: parse_rich_inline_depth(inner, depth + 1),
                    })));
                    rest = &after[end + 2..];
                    continue;
                }
            }
        }

        // 7. *italic*
        if let Some(after) = rest.strip_prefix('*') {
            if !after.is_empty() && !after.starts_with(char::is_whitespace) {
                if let Some(end) = after.find('*') {
                    let inner = &after[..end];
                    if !inner.is_empty() && !inner.ends_with(char::is_whitespace) {
                        flush_plain(&mut plain_buf, &mut parts);
                        parts.push(RichText::Styled(Box::new(RichTextStyled::Italic {
                            text: parse_rich_inline_depth(inner, depth + 1),
                        })));
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
        }

        // 8. _italic_ (only at word boundaries so snake_case stays intact)
        if let Some(after) = rest.strip_prefix('_') {
            let prev_is_word = plain_buf
                .chars()
                .last()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
            if !prev_is_word
                && !after.is_empty()
                && !after.starts_with(char::is_whitespace)
                && !after.starts_with('_')
            {
                if let Some(end) = after.find('_') {
                    let inner = &after[..end];
                    let after_close = &after[end + 1..];
                    let next_is_word = after_close
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_');
                    if !inner.is_empty()
                        && !inner.ends_with(char::is_whitespace)
                        && !next_is_word
                    {
                        flush_plain(&mut plain_buf, &mut parts);
                        parts.push(RichText::Styled(Box::new(RichTextStyled::Italic {
                            text: parse_rich_inline_depth(inner, depth + 1),
                        })));
                        rest = after_close;
                        continue;
                    }
                }
            }
        }

        // Consume one UTF-8 character as plain text
        let ch = rest.chars().next().unwrap();
        plain_buf.push(ch);
        rest = &rest[ch.len_utf8()..];
    }

    flush_plain(&mut plain_buf, &mut parts);
    RichText::from_parts(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_markdown_table_to_native_rich_table_with_alignments() {
        let md = "| Service | Status | Port |\n| :--- | :---: | ---: |\n| veron-bridge | **active** | `4567` |\n| nginx | stopped | `80` |";
        let msg = markdown_to_rich_message(md);
        assert_eq!(msg.blocks.len(), 1);
        let json = serde_json::to_value(&msg).unwrap();
        let tbl = &json["blocks"][0];
        assert_eq!(tbl["type"], "table");
        assert_eq!(tbl["is_bordered"], true);
        assert_eq!(tbl["is_striped"], true);
        assert!(tbl.get("is_compact").is_none());

        let header = &tbl["cells"][0];
        assert_eq!(header[0]["is_header"], true);
        assert_eq!(header[0]["align"], "left");
        assert_eq!(header[1]["align"], "center");
        assert_eq!(header[2]["align"], "right");
        assert_eq!(header[0]["valign"], "middle");

        let row1 = &tbl["cells"][1];
        assert_eq!(row1[0]["text"], "veron-bridge");
        assert_eq!(row1[1]["text"]["type"], "bold");
        assert_eq!(row1[1]["text"]["text"], "active");
        assert_eq!(row1[2]["text"]["type"], "code");
        assert_eq!(row1[2]["text"]["text"], "4567");
    }

    #[test]
    fn converts_headings_lists_checkboxes_math_code_and_quotes() {
        let md = "## Overview\n\n- [x] Done task\n- [ ] Pending task\n\n1. First\n2. Second\n\n$$\nE = mc^2\n$$\n\nInline $a^2 + b^2 = c^2$ and price $100.\n\n> quoted line\n\n---\n\n```rust\nfn main() {}\n```";
        let msg = markdown_to_rich_message(md);
        let json = serde_json::to_value(&msg).unwrap();
        let blocks = json["blocks"].as_array().unwrap();

        assert_eq!(blocks[0]["type"], "heading");
        assert_eq!(blocks[0]["size"], 2);
        assert_eq!(blocks[0]["text"], "Overview");

        assert_eq!(blocks[1]["type"], "list");
        assert_eq!(blocks[1]["items"][0]["has_checkbox"], true);
        assert_eq!(blocks[1]["items"][0]["is_checked"], true);
        assert_eq!(blocks[1]["items"][1]["has_checkbox"], true);
        assert!(blocks[1]["items"][1].get("is_checked").is_none());

        assert_eq!(blocks[2]["type"], "list");
        assert_eq!(blocks[2]["items"][0]["value"], 1);
        assert_eq!(blocks[2]["items"][0]["type"], "1");

        assert_eq!(blocks[3]["type"], "mathematical_expression");
        assert_eq!(blocks[3]["expression"], "E = mc^2");

        assert_eq!(blocks[4]["type"], "paragraph");
        let para_str = blocks[4].to_string();
        assert!(para_str.contains("\"type\":\"mathematical_expression\""));
        assert!(para_str.contains("$100"));

        assert_eq!(blocks[5]["type"], "blockquote");
        assert_eq!(blocks[6]["type"], "divider");
        assert_eq!(blocks[7]["type"], "pre");
        assert_eq!(blocks[7]["language"], "rust");
    }

    #[test]
    fn collapses_long_code_and_long_quotes_into_expandable_blockquote() {
        let long_code = (0..14)
            .map(|i| format!("let x{} = {};", i, i))
            .collect::<Vec<_>>()
            .join("\n");
        let md = format!("```rust\n{}\n```", long_code);
        let msg = markdown_to_rich_message(&md);
        let json = serde_json::to_value(&msg).unwrap();
        assert_eq!(json["blocks"][0]["type"], "expandable_blockquote");
        assert_eq!(json["blocks"][0]["blocks"][0]["type"], "pre");
    }

    #[test]
    fn handles_nested_inline_formatting_links_and_snake_case() {
        let rt = parse_rich_inline(
            "***hi*** **bold *it*** ~~old~~ _em_ snake_case [Veron](https://example.com/a*b)",
        );
        let json = serde_json::to_value(&rt).unwrap();
        let s = json.to_string();
        assert!(s.contains("\"type\":\"bold\""));
        assert!(s.contains("\"type\":\"italic\""));
        assert!(s.contains("\"type\":\"strikethrough\""));
        assert!(s.contains("snake_case"));
        assert!(s.contains("\"url\":\"https://example.com/a*b\""));
    }
}
