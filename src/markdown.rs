use crate::{
    core::{Highlight, MAX_DOCUMENT_BYTES, MAX_TOOL_BYTES, Result},
    syntax::{Role, Style},
};
use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, TextMergeStream};
use regex::Regex;
use std::{
    collections::HashMap,
    sync::LazyLock,
    time::{Duration, Instant},
};

pub const HEADING: u8 = 6;
pub const CODE_BLOCK: u8 = 21;
pub const STRIKE_INDICATOR: usize = 22;

pub fn styles() -> [Style; 256] {
    let mut styles = [Style::default(); 256];
    let make = |role, bold, italic, underline, shaded| Style {
        role,
        bold,
        italic,
        underline,
        shaded,
    };
    for id in [2, 3] {
        styles[id] = make(Role::Strong, true, false, false, false);
    }
    for id in [4, 5] {
        styles[id] = make(Role::Emphasis, false, true, false, false);
    }
    styles[6..=11].fill(make(Role::Heading, true, false, false, false));
    for id in [13, 14, 17, 26] {
        styles[id] = make(Role::Marker, true, false, false, false);
    }
    styles[15] = make(Role::Quote, false, true, false, false);
    styles[16] = make(Role::Muted, false, false, false, false);
    styles[18] = make(Role::Link, false, false, true, false);
    for id in [19, 20, 21] {
        styles[id] = make(Role::Code, false, false, false, true);
    }
    styles[22] = make(Role::Strong, true, true, false, false);
    styles[23] = make(Role::Heading, true, true, false, false);
    styles[24] = make(Role::Link, true, false, true, false);
    styles[25] = make(Role::Link, false, true, true, false);
    styles[27] = make(Role::Tag, false, false, false, false);
    styles
}

/// Renders the document body as HTML for the viewer window. Raw HTML passes through:
/// the viewer, not this function, is what keeps scripts and remote content from loading.
pub fn render(text: &str) -> Result<String> {
    if text.len() > MAX_TOOL_BYTES {
        return Err("The Markdown viewer is limited to 16 MiB documents.".into());
    }
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut events = Vec::new();
    let mut anchors: HashMap<String, usize> = HashMap::new();
    let mut heading: Option<(usize, String)> = None;
    // Links, images, code and metadata, inside which a bare URL stays as written.
    let mut literal = 0usize;
    for event in TextMergeStream::new(Parser::new_ext(text, options)) {
        match &event {
            Event::Start(Tag::Heading { .. }) => heading = Some((events.len(), String::new())),
            Event::End(TagEnd::Heading(_)) => {
                if let Some((start, title)) = heading.take()
                    && let Event::Start(Tag::Heading { id, .. }) = &mut events[start]
                {
                    *id = Some(anchor(&title, &mut anchors).into());
                }
            }
            Event::Start(
                Tag::Link { .. } | Tag::Image { .. } | Tag::CodeBlock(_) | Tag::MetadataBlock(_),
            ) => literal += 1,
            Event::End(
                TagEnd::Link | TagEnd::Image | TagEnd::CodeBlock | TagEnd::MetadataBlock(_),
            ) => literal -= 1,
            Event::Text(part) | Event::Code(part) => {
                if let Some((_, title)) = &mut heading {
                    title.push_str(part);
                }
            }
            _ => {}
        }
        match event {
            Event::Text(part) if literal == 0 && part.contains("://") => {
                link_urls(&part, &mut events)
            }
            event => events.push(event),
        }
    }
    let mut html = String::with_capacity(text.len() * 3 / 2);
    pulldown_cmark::html::push_html(&mut html, events.into_iter());
    Ok(html)
}

/// The GitHub-style anchor for a heading: `API & Usage` is `api--usage`, and a repeated
/// heading gets a numeric suffix.
fn anchor(title: &str, used: &mut HashMap<String, usize>) -> String {
    let slug: String = title
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c => c.is_alphanumeric().then_some(c),
        })
        .collect();
    let count = used.entry(slug.clone()).or_insert(0);
    *count += 1;
    match *count {
        1 => slug,
        n => format!("{slug}-{}", n - 1),
    }
}

/// Pushes `text`, turning bare web addresses into links as GitHub does.
fn link_urls(text: &str, events: &mut Vec<Event<'_>>) {
    static URL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\bhttps?://[^\s<>]+").expect("static pattern"));
    let mut end = 0;
    for found in URL.find_iter(text) {
        let mut url = found.as_str();
        // Sentence punctuation, and a parenthesis that opened before the address, are
        // not part of it: "(see https://a.b/c_(d))." links https://a.b/c_(d)
        loop {
            let trimmed = url.trim_end_matches(['.', ',', ':', ';', '!', '?', '\'', '"', '*', '_']);
            let unbalanced = trimmed.ends_with(')')
                && trimmed.matches(')').count() > trimmed.matches('(').count();
            let next = if unbalanced {
                &trimmed[..trimmed.len() - 1]
            } else {
                trimmed
            };
            if next.len() == url.len() {
                break;
            }
            url = next;
        }
        if url.ends_with("//") {
            continue;
        }
        events.push(Event::Text(text[end..found.start()].to_owned().into()));
        events.push(Event::Start(Tag::Link {
            link_type: LinkType::Autolink,
            dest_url: url.to_owned().into(),
            title: CowStr::Borrowed(""),
            id: CowStr::Borrowed(""),
        }));
        events.push(Event::Text(url.to_owned().into()));
        events.push(Event::End(TagEnd::Link));
        end = found.start() + url.len();
    }
    events.push(Event::Text(text[end..].to_owned().into()));
}

pub fn highlight(text: &str) -> Result<Highlight> {
    if text.len() > MAX_DOCUMENT_BYTES {
        return Err("Markdown exceeds the document size limit.".into());
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    let mut styles = vec![0; text.len()];
    let mut strikes = Vec::new();
    let mut stack: Vec<(u8, bool, bool)> = Vec::new();
    let mut line_offsets = vec![0usize];
    let mut offset = 0;
    while offset < text.len() {
        if text.as_bytes()[offset] == b'\r' {
            offset += 1;
            if text.as_bytes().get(offset) == Some(&b'\n') {
                offset += 1;
            }
            line_offsets.push(offset);
        } else if text.as_bytes()[offset] == b'\n' {
            offset += 1;
            line_offsets.push(offset);
        } else {
            offset += 1;
        }
    }
    let mut fold_changes = vec![0i32; line_offsets.len()];
    let mut heading_stack: Vec<(usize, usize)> = Vec::new();
    for (index, (event, range)) in Parser::new_ext(text, options)
        .into_offset_iter()
        .enumerate()
    {
        if index.is_multiple_of(1024) && Instant::now() > deadline {
            return Err("Markdown highlighting exceeded its time budget.".into());
        }
        let inherited = stack.last().copied().unwrap_or((0, false, false));
        match event {
            Event::Start(tag) => {
                if stack.len() >= 256 {
                    return Err("Markdown nesting exceeds 256 levels.".into());
                }
                let mut state = inherited;
                let mut paint = true;
                match tag {
                    Tag::Heading { level, .. } => {
                        let level = level as usize;
                        state = (HEADING + level as u8 - 1, true, false);
                        let line = line_offsets.partition_point(|start| *start <= range.start) - 1;
                        while heading_stack
                            .last()
                            .is_some_and(|(depth, _)| *depth >= level)
                        {
                            heading_stack.pop();
                            fold_changes[line] -= 1;
                        }
                        heading_stack.push((level, line));
                        if line + 1 < fold_changes.len() {
                            fold_changes[line + 1] += 1;
                        }
                    }
                    Tag::Strong => {
                        state.1 = true;
                        state.0 = if matches!(inherited.0, 6..=11 | 23) {
                            inherited.0
                        } else if inherited.0 == 18 {
                            24
                        } else if inherited.2 {
                            22
                        } else {
                            2
                        };
                    }
                    Tag::Emphasis => {
                        state.2 = true;
                        state.0 = if matches!(inherited.0, 6..=11 | 23) {
                            23
                        } else if inherited.0 == 18 {
                            25
                        } else if inherited.1 {
                            22
                        } else {
                            4
                        };
                    }
                    Tag::Strikethrough => {
                        state.0 = 16;
                        strikes.push(range.clone());
                    }
                    Tag::Link { .. } | Tag::Image { .. } => {
                        state.0 = if inherited.1 {
                            24
                        } else if inherited.2 {
                            25
                        } else {
                            18
                        }
                    }
                    Tag::CodeBlock(_) => {
                        state = (CODE_BLOCK, false, false);
                        let begin = line_offsets.partition_point(|start| *start <= range.start) - 1;
                        let end = line_offsets
                            .partition_point(|start| *start < range.end)
                            .saturating_sub(1);
                        if end > begin {
                            fold_changes[begin + 1] += 1;
                            if end + 1 < fold_changes.len() {
                                fold_changes[end + 1] -= 1;
                            }
                        }
                    }
                    Tag::BlockQuote(_) => state = (15, false, true),
                    Tag::Item => {
                        let marker = text[range.clone()].find(char::is_whitespace).unwrap_or(0);
                        if marker > 0 {
                            let end = (range.start + marker).min(range.end);
                            styles[range.start..end].fill(13);
                        }
                        paint = false;
                    }
                    Tag::TableHead => state = (2, true, false),
                    Tag::HtmlBlock => state = (27, false, false),
                    _ => paint = false,
                }
                if paint {
                    styles[range.clone()].fill(state.0);
                }
                stack.push(state);
            }
            Event::End(_) => {
                stack.pop();
            }
            Event::Code(_) => styles[range].fill(19),
            Event::Html(_) | Event::InlineHtml(_) => styles[range].fill(27),
            Event::Rule => styles[range].fill(17),
            Event::TaskListMarker(_) => styles[range].fill(26),
            Event::FootnoteReference(_) => styles[range].fill(18),
            _ => {}
        }
    }
    let mut level = 0i32;
    let mut folds = Vec::with_capacity(fold_changes.len());
    for (line, change) in fold_changes.iter().enumerate() {
        level = (level + change).max(0);
        let next = fold_changes.get(line + 1).copied().unwrap_or(0);
        folds.push((0x400 + level.min(0xbff) as usize) | if next > 0 { 0x2000 } else { 0 });
    }
    if Instant::now() > deadline {
        return Err("Markdown highlighting exceeded its time budget.".into());
    }
    Ok(Highlight {
        styles,
        folds,
        strikes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn common_markdown_constructs_have_semantic_styles() {
        let text = include_str!("../tests/fixtures/highlighting.md");
        let output = highlight(text).unwrap();
        for (needle, style) in [
            ("visible heading", 6),
            ("bold words", 2),
            ("italic words", 4),
            ("the documentation", 18),
            ("inline_code", 19),
            ("fn example", 21),
            ("tilde-fenced", 21),
            ("quoted paragraph", 15),
        ] {
            assert_eq!(output.styles[text.find(needle).unwrap()], style, "{needle}");
        }
        assert_eq!(output.styles[text.find("Plain body").unwrap()], 0);
        assert!(!output.strikes.is_empty());
        assert_ne!(output.folds[0] & 0x2000, 0);
    }
    #[test]
    fn nested_emphasis_and_unfinished_fences_are_safe() {
        let text = "## *Heading*\n\n***combined***\n\n```rs\nlet x = 1;\n";
        let output = highlight(text).unwrap();
        assert_eq!(output.styles[text.find("Heading").unwrap()], 23);
        assert_eq!(output.styles[text.find("combined").unwrap()], 22);
        assert_eq!(output.styles[text.find("let x").unwrap()], 21);
        assert_eq!(output.styles.len(), text.len());
    }
    #[test]
    fn unicode_cr_line_endings_and_plain_edits_preserve_byte_spans() {
        let text = "# Caf\u{e9}\r\r**\u{1f680}** and `\u{4e2d}`\r";
        let output = highlight(text).unwrap();
        assert_eq!(output.folds.len(), 4);
        assert_eq!(output.styles[text.find('\u{1f680}').unwrap()], 2);
        assert_eq!(output.styles[text.find('\u{4e2d}').unwrap()], 19);
        let plain = highlight("No formatting now").unwrap();
        assert!(plain.styles.iter().all(|style| *style == 0));
        assert!(plain.strikes.is_empty());
    }

    #[test]
    fn viewer_renders_github_markdown() {
        let html = render(concat!(
            "---\ntitle: hidden\n---\n# API & `Usage`\n\n# Repeat\n\n# Repeat\n\n",
            "| a | b |\n|---|:-:|\n| 1 | ~~2~~ |\n\n- [x] done\n\n",
            "> [!WARNING]\n> careful\n\n```rust\nlet a = \"<b>\"; // https://code.example\n```\n",
        ))
        .unwrap();
        for expected in [
            "<h1 id=\"api--usage\">",
            "<h1 id=\"repeat\">",
            "<h1 id=\"repeat-1\">",
            "<th style=\"text-align: center\">",
            "<del>2</del>",
            "type=\"checkbox\" checked",
            "markdown-alert-warning",
            "<pre><code class=\"language-rust\">let a = \"&lt;b&gt;\"; // https://code.example",
        ] {
            assert!(html.contains(expected), "{expected} not in {html}");
        }
        assert!(!html.contains("hidden"));
    }

    #[test]
    fn viewer_links_bare_addresses() {
        let html =
            render("(see https://a.example/c_(d)). [x](https://b.example) https:// é").unwrap();
        assert_eq!(
            html,
            "<p>(see <a href=\"https://a.example/c_(d)\">https://a.example/c_(d)</a>). \
             <a href=\"https://b.example\">x</a> https:// é</p>\n"
        );
    }

    #[test]
    fn viewer_rejects_oversized_documents() {
        assert!(render(&"a".repeat(MAX_TOOL_BYTES + 1)).is_err());
    }
}
