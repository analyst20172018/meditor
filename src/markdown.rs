//! A rendered document carries source coordinates in JavaScript UTF-16 units.
//! Only generated tags reach the webview. Markdown URLs are inert data attributes.

use pulldown_cmark::{Alignment, Event, LinkType, Options, Parser, Tag, TagEnd};
use std::{fmt::Write, ops::Range};

struct Located<'a> {
    event: Event<'a>,
    bytes: Range<usize>,
    next: usize,
}

struct Document<'a> {
    source: &'a str,
    utf16: Vec<usize>,
    nodes: Vec<Located<'a>>,
    definitions: Vec<Range<usize>>,
}

#[derive(Clone, Copy, Default)]
struct Context {
    verbatim: bool,
    in_link: bool,
}

fn column_widths(comment: &str, columns: usize) -> Option<Vec<u32>> {
    let values = comment
        .strip_prefix("<!-- meditor-widths: ")?
        .strip_suffix(" -->")?;
    let widths = values
        .split(',')
        .map(|value| {
            if !value.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            value.parse().ok().filter(|w| (1..=1_000_000).contains(w))
        })
        .collect::<Option<Vec<_>>>()?;
    (widths.len() == columns).then_some(widths)
}

pub fn render(source: &str) -> String {
    let profile =
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let parser = Parser::new_ext(source, profile);
    let mut definitions: Vec<_> = parser
        .reference_definitions()
        .iter()
        .map(|(_, def)| def.span.clone())
        .collect();
    definitions.sort_by_key(|r| r.start);
    let mut utf16 = Vec::new();
    if !source.is_ascii() {
        utf16.resize(source.len() + 1, 0);
        let mut units = 0;
        for (byte, ch) in source.char_indices() {
            utf16[byte] = units;
            units += ch.len_utf16();
        }
        utf16[source.len()] = units;
    }

    // Keep an iterative index so deep nesting can fall back to a literal block.
    let mut nodes: Vec<Located> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for (event, mut bytes) in parser.into_offset_iter() {
        // The parser can split ordinary punctuation into adjacent text events,
        // including underscores inside a URL. Merge contiguous literal slices.
        if let (Event::Text(current), Some(previous)) = (&event, nodes.last_mut())
            && let Event::Text(before) = &previous.event
            && previous.bytes.end == bytes.start
            && std::ptr::eq(before.as_ref(), &source[previous.bytes.clone()])
            && source[bytes.clone()] == **current
        {
            previous.bytes.end = bytes.end;
            previous.event = Event::Text((&source[previous.bytes.clone()]).into());
            continue;
        }
        let next = nodes.len() + 1;
        match event {
            Event::Start(_) => open.push(nodes.len()),
            Event::End(tag) => {
                let start = open.pop().expect("balanced parser events");
                if matches!(tag, TagEnd::List(_) | TagEnd::Item) {
                    // The parser includes following blank lines in list ranges.
                    // Leave those lines for gap(), keeping all child content
                    // (including line breaks inside a fenced code block).
                    let child_end = if nodes.len() == start + 1 {
                        bytes.start
                    } else {
                        nodes.last().unwrap().bytes.end
                    };
                    bytes.end = list_content_end(source, child_end, bytes.end);
                    nodes[start].bytes.end = bytes.end;
                }
                nodes[start].next = next;
            }
            _ => {}
        }
        nodes.push(Located { event, bytes, next });
    }
    let doc = Document {
        source,
        utf16,
        nodes,
        definitions,
    };
    let mut html = String::with_capacity(source.len() + doc.nodes.len() * 32);
    let mut last = 0;
    let mut index = 0;
    while index < doc.nodes.len() {
        let node = &doc.nodes[index];
        doc.gap(&mut html, last..node.bytes.start);
        doc.node(&mut html, index, Context::default(), 0);
        last = node.bytes.end;
        index = node.next;
    }
    doc.gap(&mut html, last..source.len());
    if source.is_empty() || source.ends_with(['\r', '\n']) {
        doc.blank(&mut html, source.len()..source.len());
    }
    html
}

fn list_content_end(source: &str, child_end: usize, end: usize) -> usize {
    let tail = &source[child_end..end];
    let content_end = child_end + tail.trim_end_matches([' ', '\t', '\r', '\n']).len();
    if source[..content_end].ends_with('\n') {
        return content_end;
    }
    // Keep the terminating newline of the last nonblank line.
    source[content_end..end]
        .find('\n')
        .map_or(end, |offset| content_end + offset + 1)
}

fn escape(out: &mut String, text: &str) {
    let mut start = 0;
    for (i, byte) in text.bytes().enumerate() {
        let escaped = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&#39;",
            0 => "�",
            _ => continue,
        };
        out.push_str(&text[start..i]);
        out.push_str(escaped);
        start = i + 1;
    }
    out.push_str(&text[start..]);
}

fn attr(out: &mut String, name: &str, value: &str) {
    write!(out, " {name}=\"").unwrap();
    escape(out, value);
    out.push('"');
}

impl Document<'_> {
    fn position(&self, byte: usize) -> usize {
        if self.utf16.is_empty() {
            byte
        } else {
            self.utf16[byte]
        }
    }

    fn coordinates(&self, out: &mut String, block: bool, range: &Range<usize>) {
        let (start, end) = if block { ("bs", "be") } else { ("s", "e") };
        write!(
            out,
            " data-{start}=\"{}\" data-{end}=\"{}\"",
            self.position(range.start),
            self.position(range.end)
        )
        .unwrap();
    }

    fn start(&self, out: &mut String, tag: &str, range: &Range<usize>) {
        write!(out, "<{tag}").unwrap();
        self.coordinates(out, true, range);
    }

    fn empty(&self, out: &mut String, byte: usize) {
        out.push_str("<span");
        self.coordinates(out, false, &(byte..byte));
        out.push_str("><br></span>");
    }

    fn blank(&self, out: &mut String, range: Range<usize>) {
        self.start(out, "p", &range);
        out.push_str(" class=\"blank\">");
        self.empty(out, range.start);
        out.push_str("</p>");
    }

    fn gap(&self, out: &mut String, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        let mut start = range.start;
        for line in self.source[range.clone()].split_inclusive('\n') {
            let end = start + line.len();
            let body = line.trim_end_matches(['\r', '\n']);
            if !body.trim().is_empty() {
                self.literal_block(out, start..start + body.len());
            } else if (start == 0 || self.source[..start].ends_with(['\r', '\n']))
                && (line.ends_with(['\r', '\n']) || end == self.source.len())
            {
                self.blank(out, start..end);
            }
            start = end;
        }
    }

    fn literal_block(&self, out: &mut String, range: Range<usize>) {
        self.start(out, "p", &range);
        out.push_str(" class=\"literal\">");
        self.literal(out, range);
        out.push_str("</p>");
    }

    fn literal(&self, out: &mut String, r: Range<usize>) {
        let text = &self.source[r.clone()];
        out.push_str("<span");
        self.coordinates(out, false, &r);
        if text.contains('\r') {
            let mut offsets = vec![self.position(r.start)];
            let mut chars = text.chars().peekable();
            let mut pos = self.position(r.start);
            while let Some(ch) = chars.next() {
                if ch == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                    pos += 1;
                }
                for _ in 0..ch.len_utf16() {
                    pos += 1;
                    offsets.push(pos);
                }
            }
            attr(
                out,
                "data-map",
                &serde_json::to_string(&offsets).expect("integer coordinates"),
            );
        }
        out.push('>');
        escape(out, &text.replace("\r\n", "\n").replace('\r', "\n"));
        out.push_str("</span>");
    }

    fn children(&self, out: &mut String, parent: usize, ctx: Context, depth: usize) {
        let n = &self.nodes[parent];
        let mut i = parent + 1;
        let mut last = n.bytes.start;
        while i < n.next - 1 {
            self.definition_gap(out, last..self.nodes[i].bytes.start);
            self.node(out, i, ctx, depth + 1);
            last = self.nodes[i].bytes.end;
            i = self.nodes[i].next;
        }
        self.definition_gap(out, last..n.bytes.end);
    }

    fn definition_gap(&self, out: &mut String, gap: Range<usize>) {
        if gap.is_empty() {
            return;
        }
        let index = self.definitions.partition_point(|r| r.start < gap.start);
        for r in &self.definitions[index..] {
            if r.end > gap.end {
                break;
            }
            self.literal_block(out, r.clone());
        }
    }

    fn node(&self, out: &mut String, i: usize, mut ctx: Context, depth: usize) {
        let n = &self.nodes[i];
        let r = n.bytes.clone();
        if depth > 80 {
            self.literal(out, r);
            return;
        }
        match &n.event {
            Event::Start(Tag::Table(alignments)) => self.table(out, i, alignments, depth),
            Event::Start(Tag::Image {
                dest_url, title, ..
            }) => {
                let mut alt = String::new();
                for n in &self.nodes[i + 1..n.next - 1] {
                    match &n.event {
                        Event::Text(t) | Event::Code(t) | Event::InlineHtml(t) => alt.push_str(t),
                        Event::HardBreak | Event::SoftBreak => alt.push(' '),
                        _ => {}
                    }
                }
                out.push_str("<img contenteditable=\"false\"");
                self.coordinates(out, false, &r);
                attr(out, "data-image", dest_url);
                attr(out, "alt", &alt);
                if !title.is_empty() {
                    attr(out, "title", title);
                }
                out.push('>');
            }
            Event::Start(tag) => {
                let name = match tag {
                    Tag::Paragraph => "p",
                    Tag::Heading { level, .. } => {
                        ["h1", "h2", "h3", "h4", "h5", "h6"][*level as usize - 1]
                    }
                    Tag::BlockQuote(_) => "blockquote",
                    Tag::CodeBlock(_) | Tag::HtmlBlock => "pre",
                    Tag::List(Some(_)) => "ol",
                    Tag::List(None) => "ul",
                    Tag::Item => "li",
                    Tag::Emphasis => "em",
                    Tag::Strong => "strong",
                    Tag::Strikethrough => "del",
                    Tag::Link { .. } => "a",
                    _ => {
                        self.literal(out, r);
                        return;
                    }
                };
                self.start(out, name, &r);
                match tag {
                    Tag::List(Some(start)) if *start != 1 => {
                        write!(out, " start=\"{start}\"").unwrap()
                    }
                    Tag::HtmlBlock => out.push_str(" class=\"literal\""),
                    Tag::Link {
                        dest_url,
                        link_type,
                        title,
                        ..
                    } => {
                        let destination = if *link_type == LinkType::Email {
                            format!("mailto:{dest_url}")
                        } else {
                            dest_url.to_string()
                        };
                        attr(out, "data-href", &destination);
                        out.push_str(" role=\"link\"");
                        if !title.is_empty() {
                            attr(out, "title", title);
                        }
                        ctx.in_link = true;
                    }
                    _ => {}
                }
                out.push('>');
                let code_block = matches!(tag, Tag::CodeBlock(_));
                if code_block {
                    ctx.verbatim = true;
                    out.push_str("<code>");
                }
                if n.next == i + 2 {
                    self.definition_gap(out, r.clone());
                    let raw = &self.source[r.clone()];
                    let anchor = if code_block {
                        raw.find('\n').map_or(raw.len(), |n| n + 1)
                    } else if matches!(tag, Tag::Link { .. }) {
                        1.min(raw.len())
                    } else {
                        raw.trim_end_matches(['\r', '\n']).len()
                    };
                    self.empty(out, r.start + anchor);
                } else {
                    self.children(out, i, ctx, depth);
                }
                if code_block {
                    out.push_str("</code>");
                }
                if matches!(tag, Tag::Item)
                    && let Some(sibling) = self.nodes.get(n.next)
                    && matches!(sibling.event, Event::Start(Tag::Item))
                {
                    // Blank lines between sibling items belong to one Markdown
                    // list until prose is typed there. Keep its numbering intact.
                    let between = r.end..sibling.bytes.start;
                    let gap = &self.source[between.clone()];
                    if gap.contains('\n') && gap.trim().is_empty() {
                        out.push_str("<div class=\"list-gap\">");
                        self.gap(out, between);
                        out.push_str("</div>");
                    }
                }
                write!(out, "</{name}>").unwrap();
            }
            Event::Text(value) => self.parser_text(out, i, r, value, ctx),
            Event::Code(value) => {
                self.start(out, "code", &r);
                out.push('>');
                let raw = &self.source[r.clone()];
                let fence = raw.bytes().take_while(|b| *b == b'`').count();
                let mut inner = r.start + fence..r.end - fence;
                let raw = &self.source[inner.clone()];
                if raw.starts_with(' ') && raw.ends_with(' ') && raw.chars().any(|c| c != ' ') {
                    inner.start += 1;
                    inner.end -= 1;
                }
                self.text(out, inner, value, false);
                out.push_str("</code>");
            }
            Event::Html(_) | Event::InlineHtml(_) => self.literal(out, r),
            Event::SoftBreak => {
                let (s, e) = (self.position(r.start), self.position(r.end));
                write!(
                    out,
                    "<span data-s=\"{s}\" data-e=\"{e}\" data-map=\"[{s},{e}]\"> </span>"
                )
                .unwrap();
            }
            Event::HardBreak => {
                out.push_str("<br");
                self.coordinates(out, false, &r);
                out.push('>');
            }
            Event::TaskListMarker(checked) => {
                out.push_str("<input type=\"checkbox\" contenteditable=\"false\" aria-label=\"Task complete\"");
                self.coordinates(out, false, &r);
                if *checked {
                    out.push_str(" checked");
                }
                out.push('>');
            }
            Event::Rule => {
                self.start(out, "hr", &r);
                self.coordinates(out, false, &r);
                out.push_str(" contenteditable=\"false\"");
                out.push('>');
            }
            Event::End(_) => {}
            _ => self.literal(out, r),
        }
    }

    fn unclaimed_escape(&self, i: usize, slash: usize) -> bool {
        if i == 0 {
            return true;
        }
        let previous = &self.nodes[i - 1];
        matches!(previous.event, Event::Start(_)) || previous.bytes.end <= slash
    }

    fn parser_text(
        &self,
        out: &mut String,
        i: usize,
        mut r: Range<usize>,
        value: &str,
        ctx: Context,
    ) {
        let raw = &self.source[r.clone()];
        if r.start > 0
            && ((raw.starts_with('\n') && self.source.as_bytes()[r.start - 1] == b'\r')
                || (!ctx.verbatim
                    && raw.starts_with(|c: char| c.is_ascii_punctuation())
                    && self.source.as_bytes()[r.start - 1] == b'\\'
                    && raw == value
                    && self.unclaimed_escape(i, r.start - 1)))
        {
            r.start -= 1;
        }
        self.text(out, r, value, !ctx.in_link && !ctx.verbatim);
    }

    fn text(&self, out: &mut String, range: Range<usize>, value: &str, linkify: bool) {
        let raw = &self.source[range.clone()];
        let start = self.position(range.start);
        let map = if raw == value {
            None
        } else {
            match boundary_map(raw, value, start) {
                Some(map) => Some(map),
                None => {
                    // Complex multiline code spans can contain block-quote/list prefixes.
                    // Present the original spelling when selection would otherwise be lossy.
                    self.literal(out, range);
                    return;
                }
            }
        };
        let mut units = 0;
        let mut emit = |out: &mut String, text: &str, url: Option<&str>| {
            let end = units
                + if self.utf16.is_empty() && map.is_none() {
                    text.len()
                } else {
                    text.encode_utf16().count()
                };
            let boundaries = map.as_ref().map(|m| &m[units..=end]);
            let s = boundaries.map_or(start + units, |m| m[0]);
            let e = boundaries.map_or(start + end, |m| m[m.len() - 1]);
            if let Some(url) = url {
                write!(out, "<a role=\"link\" data-bs=\"{s}\" data-be=\"{e}\"").unwrap();
                attr(out, "data-href", url);
                out.push('>');
            }
            write!(out, "<span data-s=\"{s}\" data-e=\"{e}\"").unwrap();
            if let Some(points) = boundaries {
                attr(
                    out,
                    "data-map",
                    &serde_json::to_string(points).expect("integer coordinates"),
                );
            }
            out.push('>');
            escape(out, text);
            out.push_str("</span>");
            if url.is_some() {
                out.push_str("</a>");
            }
            units = end;
        };
        let mut last = 0;
        let email = linkify && value.contains('@');
        if email || (linkify && (value.contains("://") || value.contains("www."))) {
            let mut cursor = 0;
            while cursor < value.len() {
                let ch = value[cursor..].chars().next().unwrap();
                let previous = value[..cursor].chars().next_back();
                let boundary = previous.is_none_or(|c| c.is_whitespace() || "*_~(".contains(c));
                let may_be_email = email && previous.is_none_or(|c| !domain_char(c) && c != '+');
                if boundary
                    && let Some((length, destination)) = autolink(&value[cursor..], may_be_email)
                {
                    if last < cursor {
                        emit(out, &value[last..cursor], None);
                    }
                    emit(out, &value[cursor..cursor + length], Some(&destination));
                    cursor += length;
                    last = cursor;
                    continue;
                }
                cursor += ch.len_utf8();
            }
        }
        if last < value.len() {
            emit(out, &value[last..], None);
        }
    }

    fn table(&self, out: &mut String, table: usize, align: &[Alignment], depth: usize) {
        let t = &self.nodes[table];
        let head = &self.nodes[table + 1];
        let mut last_header = table + 2;
        while self.nodes[last_header].next < head.next - 1 {
            last_header = self.nodes[last_header].next;
        }
        let field = &self.nodes[last_header];
        let last_child = &self.nodes[field.next - 2];
        let widths = match &last_child.event {
            Event::InlineHtml(comment) => column_widths(comment, align.len()),
            _ => None,
        };
        let width_range = if widths.is_some() {
            let mut range = last_child.bytes.clone();
            let preceding = &self.source[field.bytes.start..range.start];
            // The writer includes a space to separate the metadata from inline
            // syntax and keep a trailing backslash from escaping the comment.
            if preceding.ends_with(' ') {
                range.start -= 1;
            }
            range
        } else {
            let raw = &self.source[field.bytes.clone()];
            let text = raw.trim_end_matches([' ', '\t']);
            let offset = text.len() + usize::from(text.is_empty() && !raw.is_empty());
            let pos = field.bytes.start + offset;
            pos..pos
        };
        out.push_str("<div class=\"table-scroll table-wrap\">");
        self.start(out, "table", &t.bytes);
        write!(
            out,
            " data-width-start=\"{}\" data-width-end=\"{}\"",
            self.position(width_range.start),
            self.position(width_range.end)
        )
        .unwrap();
        if let Some(widths) = &widths {
            let total = widths.iter().map(|&w| u64::from(w)).sum::<u64>() + 2;
            write!(out, " class=\"sized\" style=\"width:{total}px\"").unwrap();
        }
        out.push_str("><colgroup>");
        for col in 0..align.len() {
            if let Some(widths) = &widths {
                write!(out, "<col style=\"width:{}px\">", widths[col]).unwrap();
            } else {
                out.push_str("<col>");
            }
        }
        out.push_str("</colgroup>");
        let mut row = table + 1;
        while row < t.next - 1 {
            let n = &self.nodes[row];
            let header = matches!(n.event, Event::Start(Tag::TableHead));
            if header {
                out.push_str("<thead>");
            }
            self.start(out, "tr", &n.bytes);
            out.push('>');
            let end = n.bytes.start
                + self.source[n.bytes.clone()]
                    .trim_end_matches(['\r', '\n'])
                    .len();
            let mut last_field_end = n.bytes.start;
            let mut cell = row + 1;
            let mut col = 0;
            let mut missing = 0;
            while cell < n.next - 1 {
                let c = &self.nodes[cell];
                let padded = c.bytes.is_empty() && c.bytes.start == n.bytes.end;
                let r = if padded { end..end } else { c.bytes.clone() };
                let tag = if header { "th" } else { "td" };
                self.start(out, tag, &r);
                if header {
                    out.push_str(" scope=\"col\"");
                }
                let alignment = match align.get(col) {
                    Some(Alignment::Left) => "left",
                    Some(Alignment::Center) => "center",
                    Some(Alignment::Right) => "right",
                    _ => "",
                };
                if !alignment.is_empty() {
                    write!(out, " style=\"text-align:{alignment}\"").unwrap();
                }
                if padded {
                    missing += 1;
                    // A final escaped pipe belongs to the previous cell.
                    let mut prefix = if self.source[last_field_end..end].trim() == "|" {
                        " ".to_owned()
                    } else {
                        " | ".to_owned()
                    };
                    write!(out, " data-pad=\"{missing}\"").unwrap();
                    if missing <= 16 {
                        prefix.push_str(&"| ".repeat(missing - 1));
                    } else {
                        // Serialize wide ragged rows in linear space; expand only on edit.
                        write!(out, " data-extra=\"{}\"", missing - 1).unwrap();
                    }
                    attr(out, "data-prefix", &prefix);
                } else {
                    last_field_end = r.end;
                }
                out.push('>');
                // Width metadata belongs to the layout. Leave cell content and
                // its source runs editable, including an otherwise empty header.
                let sized_header = cell == last_header && widths.is_some();
                let children_end = c.next - 1 - usize::from(sized_header);
                if children_end == cell + 1 {
                    let visible_end = if sized_header {
                        width_range.start
                    } else {
                        r.end
                    };
                    let anchor = r.start
                        + usize::from(self.source[r.start..visible_end].starts_with([' ', '\t']));
                    self.empty(out, anchor);
                } else if !sized_header {
                    self.children(out, cell, Context::default(), depth + 1);
                } else {
                    let mut child = cell + 1;
                    while child < children_end {
                        let node = &self.nodes[child];
                        if node.bytes.end > width_range.start
                            && let Event::Text(text) = &node.event
                            && let Some(text) = text.strip_suffix(' ')
                        {
                            if !text.is_empty() {
                                self.parser_text(
                                    out,
                                    child,
                                    node.bytes.start..width_range.start,
                                    text,
                                    Context::default(),
                                );
                            }
                        } else {
                            self.node(out, child, Context::default(), depth + 2);
                        }
                        child = node.next;
                    }
                }
                write!(out, "</{tag}>").unwrap();
                cell = c.next;
                col += 1;
            }
            out.push_str("</tr>");
            if header {
                out.push_str("</thead><tbody>");
            }
            row = n.next;
        }
        out.push_str("</tbody></table></div>");
    }
}

/// Absolute source boundaries for parser transformations. The ends of a
/// multi-scalar named entity delimit its whole spelling as one editable unit.
fn boundary_map(raw: &str, value: &str, start: usize) -> Option<Vec<usize>> {
    let length = value.encode_utf16().count();
    if length > 0
        && raw.starts_with('&')
        && raw.ends_with(';')
        && raw[1..raw.len() - 1]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'#')
    {
        let mut points = vec![start; length];
        points.push(start + raw.len());
        return Some(points);
    }
    let mut points = vec![start];
    let mut chars = raw.chars().peekable();
    let mut position = start;
    for wanted in value.chars() {
        let mut next = chars.next()?;
        let begin = position;
        position += next.len_utf16();
        if next == '\\' && wanted.is_ascii_punctuation() && chars.peek() == Some(&wanted) {
            next = chars.next()?;
            position += next.len_utf16();
        } else if next == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
                position += 1;
            }
            next = '\n';
        }
        if next != wanted && !(next == '\n' && wanted == ' ') {
            return None;
        }
        if wanted.len_utf16() == 2 {
            points.push(begin + 1);
        }
        points.push(position);
    }
    chars.next().is_none().then_some(points)
}

fn domain_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')
}

fn valid_domain(domain: &str, email: bool) -> bool {
    let mut labels = domain.rsplit('.');
    let (Some(last), Some(previous)) = (labels.next(), labels.next()) else {
        return false;
    };
    if last.is_empty() || previous.is_empty() || labels.any(str::is_empty) {
        return false;
    }
    if email {
        !last.ends_with(['-', '_'])
    } else {
        !last.contains('_') && !previous.contains('_')
    }
}

fn autolink(input: &str, may_be_email: bool) -> Option<(usize, String)> {
    let web = ["https://", "http://", "www."]
        .into_iter()
        .find(|p| input.starts_with(p));
    if let Some(prefix) = web {
        let host = &input[if prefix == "www." { 0 } else { prefix.len() }..];
        let domain_end = host.find(|c| !domain_char(c)).unwrap_or(host.len());
        if !valid_domain(host[..domain_end].trim_end_matches('.'), false) {
            return None;
        }
        let end = input
            .find(|c: char| c.is_whitespace() || c == '<')
            .unwrap_or(input.len());
        let mut link = input[..end].trim_end_matches(['?', '!', '.', ',', ':', '*', '_', '~']);
        if link.ends_with(')') {
            let extra = link
                .bytes()
                .filter(|b| *b == b')')
                .count()
                .saturating_sub(link.bytes().filter(|b| *b == b'(').count());
            let trailing = link.len() - link.trim_end_matches(')').len();
            link = &link[..link.len() - extra.min(trailing)];
        }
        if link.ends_with(';')
            && let Some(at) = link.rfind('&')
        {
            let name = &link[at + 1..link.len() - 1];
            if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphabetic()) {
                link = &link[..at];
            }
        }
        let destination = if prefix == "www." {
            format!("http://{link}")
        } else {
            link.to_owned()
        };
        return Some((link.len(), destination));
    }
    if !may_be_email {
        return None;
    }
    let scheme = ["mailto:", "xmpp:"]
        .into_iter()
        .find(|s| input.starts_with(s))
        .unwrap_or("");
    let address = &input[scheme.len()..];
    let at = address.find(|c: char| !domain_char(c) && c != '+')?;
    if at == 0 || !address[at..].starts_with('@') {
        return None;
    }
    let tail = &address[at + 1..];
    let end = tail.find(|c| !domain_char(c)).unwrap_or(tail.len());
    let host = tail[..end].trim_end_matches('.');
    if !valid_domain(host, true) {
        return None;
    }
    let mut length = scheme.len() + at + 1 + host.len();
    if scheme == "xmpp:" && input[length..].starts_with('/') {
        let resource = &input[length + 1..];
        length += 1 + resource
            .find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '@' | '.'))
            .unwrap_or(resource.len());
    }
    let link = &input[..length];
    let destination = if scheme.is_empty() {
        format!("mailto:{link}")
    } else {
        link.to_owned()
    };
    Some((length, destination))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
        tag.split_once(&format!(" {name}=\""))?
            .1
            .split_once('"')
            .map(|(value, _)| value)
    }

    fn check_coordinates(source: &str, html: &str) {
        let length = source.encode_utf16().count();
        for node in html.split('<') {
            let Some((tag, body)) = node.split_once('>') else {
                continue;
            };
            for (s, e) in [("data-s", "data-e"), ("data-bs", "data-be")] {
                if let Some(start) = attribute(tag, s) {
                    let start = start.parse::<usize>().unwrap();
                    let end = attribute(tag, e).unwrap().parse::<usize>().unwrap();
                    assert!(start <= end && end <= length, "{source:?} {tag}");
                }
            }
            if let Some(map) = attribute(tag, "data-map") {
                let points: Vec<usize> = serde_json::from_str(map).unwrap();
                let text = body
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&#39;", "'")
                    .replace("&quot;", "\"")
                    .replace("&amp;", "&");
                assert_eq!(
                    points.len(),
                    text.encode_utf16().count() + 1,
                    "{source:?} {tag}"
                );
                assert!(points.windows(2).all(|pair| pair[0] <= pair[1]));
                assert_eq!(
                    points.first().copied(),
                    attribute(tag, "data-s").unwrap().parse().ok()
                );
                assert_eq!(
                    points.last().copied(),
                    attribute(tag, "data-e").unwrap().parse().ok()
                );
            }
        }
    }

    #[test]
    fn escaped_table_text_keeps_its_spelling_and_utf16_boundaries() {
        let source = "| 😃 | é |\r\n|:---|---:|\r\n| A\\|B &amp; C | 𐐷 |\r\n";
        let html = render(source);
        check_coordinates(source, &html);
        let pipe = source[..source.find('\\').unwrap()].encode_utf16().count();
        let entity = source[..source.find("&amp;").unwrap()]
            .encode_utf16()
            .count();
        assert!(html.contains(&format!(
            "data-map=\"[{pipe},{},{},{}]\">|B ",
            pipe + 2,
            pipe + 3,
            pipe + 4
        )));
        assert!(html.contains(&format!("data-map=\"[{entity},{}]\">&amp;", entity + 5)));
        assert!(html.contains("scope=\"col\" style=\"text-align:left\""));
        assert!(html.contains("style=\"text-align:right\""));
    }

    #[test]
    fn column_width_patches_round_trip_in_header_source_coordinates() {
        for (source, before, values) in [
            ("Name|\r\n|---:|", "Name", "160"),
            (
                "> - | 🧭 | **é**  |\r\n>   |:-|--:|\r\n>   |x|y|",
                "**é**",
                "160,240",
            ),
            ("|a|    |\n|-|-|", "|a| ", "48,200"),
            ("||\n|-|", "|", "4096"),
            ("| A | path\\  |\n|-|-|", "path\\", "150,175"),
            ("| A | `x`|\n|-|-|", "`x`", "160,240"),
            ("| A | A\\|B|\n|-|-|", "A\\|B", "160,240"),
        ] {
            let pos = source.find(before).unwrap() + before.len();
            let units = source[..pos].encode_utf16().count();
            let html = render(source);
            assert!(
                html.contains(&format!(
                    "data-width-start=\"{units}\" data-width-end=\"{units}\""
                )),
                "{html}"
            );
            assert!(!html.contains("class=\"sized\""));
            let metadata = format!(" <!-- meditor-widths: {values} -->");
            let sized = format!("{}{metadata}{}", &source[..pos], &source[pos..]);
            let html = render(&sized);
            check_coordinates(&sized, &html);
            let end = units + metadata.len();
            assert!(
                html.contains(&format!(
                    "data-width-start=\"{units}\" data-width-end=\"{end}\""
                )),
                "{html}"
            );
            let widths: Vec<u32> = values.split(',').map(|n| n.parse().unwrap()).collect();
            let total = widths.iter().sum::<u32>() + 2;
            assert!(html.contains(&format!("class=\"sized\" style=\"width:{total}px\"")));
            assert_eq!(html.matches("scope=\"col\"").count(), widths.len());
            for width in widths {
                assert!(html.contains(&format!("<col style=\"width:{width}px\">")));
            }
            assert!(!html.contains("meditor-widths"));
            if source.starts_with("||") || source.starts_with("|a|    |") {
                assert!(html.contains(&format!("data-s=\"{units}\" data-e=\"{units}\"><br>")));
            }
            if before.ends_with('\\') {
                assert!(html.contains(&format!("data-e=\"{units}\">path\\</span>")));
            }
            for tag in html.split('<') {
                if let Some(start) = attribute(tag, "data-s") {
                    let start: usize = start.parse().unwrap();
                    let finish: usize = attribute(tag, "data-e").unwrap().parse().unwrap();
                    assert!(
                        finish <= units || start >= end,
                        "metadata in editable run: {tag}"
                    );
                }
            }
        }
        let unspaced = "|Name<!-- meditor-widths: 160 -->|\n|-|";
        assert!(
            render(unspaced)
                .contains("data-width-start=\"5\" data-width-end=\"33\" class=\"sized\"")
        );
    }

    #[test]
    fn column_widths_only_consume_a_valid_trailing_header_comment() {
        for (head, row) in [
            ("<!-- meditor-widths: 160,240 -->| B", "x|y"),
            ("A| B<!-- meditor-widths: 160,240 -->tail", "x|y"),
            ("A| B<!-- meditor-widths: 240 -->", "x|y"),
            ("A| B<!-- meditor-widths: 0,160 -->", "x|y"),
            ("A| B<!-- meditor-widths: 1000001,160 -->", "x|y"),
            ("A| B<!-- meditor-widths: +42,160 -->", "x|y"),
            ("A| B`<!-- meditor-widths: 160,240 -->`", "x|y"),
            ("A|B", "x|y<!-- meditor-widths: 160,240 -->"),
        ] {
            let source = format!("|{head}|\n|-|-|\n|{row}|");
            let html = render(&source);
            assert!(!html.contains("class=\"sized\""), "{source}");
            assert!(html.contains("&lt;!-- meditor-widths: "), "{source}");
        }
    }

    #[test]
    fn ragged_rows_offer_an_insertable_anchor_for_every_missing_cell() {
        for (row, prefix) in [("|a", " | | "), ("|a|", " | "), ("|a\\|", " | | ")] {
            let source = format!("|x|y|z|\n|-|-|-|\n{row}\r\n");
            let html = render(&source);
            let anchor = source.len() - 2;
            assert!(html.contains(&format!(
                "data-bs=\"{anchor}\" data-be=\"{anchor}\" data-pad=\"2\" data-prefix=\"{prefix}\""
            )));
            let filled = format!("{}{prefix}new{}", &source[..anchor], &source[anchor..]);
            let result = render(&filled);
            assert_eq!(result.matches("<td ").count(), 3);
            assert!(result.contains(">new</span></td></tr>"));
        }
        let wide = format!("{}|\n{}|\n|a|\n", "|x".repeat(72), "|-".repeat(72));
        assert!(render(&wide).contains("data-pad=\"71\" data-extra=\"70\" data-prefix=\" \""));
    }

    #[test]
    fn blank_documents_lines_and_empty_headings_accept_the_caret() {
        for (source, at) in [("", 0), ("\n\n", 2), ("## ", 3), ("word\r\n", 6), ("- ", 2)] {
            let html = render(source);
            assert!(
                html.contains(&format!("data-s=\"{at}\" data-e=\"{at}\"><br>")),
                "{html}"
            );
        }
    }

    #[test]
    fn list_blank_lines_have_caret_anchors_where_they_are_displayed() {
        let first = "1. 🧭\r\n";
        let second = "2. More\r\n   - 子\r\n";
        let source = format!("{first}\r\n{second}\r\n\r\nAfter");
        let html = render(&source);
        check_coordinates(&source, &html);
        let (list, after_list) = html.split_once("</ol>").unwrap();
        let anchor = |at| format!("data-s=\"{at}\" data-e=\"{at}\"><br>");
        let between = first.encode_utf16().count();
        let after = between + 2 + second.encode_utf16().count();
        assert!(list.contains(&anchor(between)), "{html}");
        assert_eq!(list.matches("class=\"blank\"").count(), 1, "{html}");
        for at in [after, after + 2] {
            assert!(after_list.contains(&anchor(at)), "{html}");
        }

        // An open fence consumes the indented blank lines as code.
        let source = "1. ```\n   code\n   \n   \n";
        let html = render(source);
        let (list, after_list) = html.split_once("</ol>").unwrap();
        assert!(
            list.contains("<code>") && !list.contains("class=\"blank\""),
            "{html}"
        );
        assert_eq!(after_list.matches("class=\"blank\"").count(), 1, "{html}");
        assert!(after_list.contains(&anchor(source.len())), "{html}");
    }

    #[test]
    fn urls_images_and_raw_html_are_inert() {
        let html = render(
            "![**A** &amp; B](<https://a.example/x.png>) [link](javascript:void)\n\n<script>alert(1)</script>\n",
        );
        assert!(html.contains("data-image=\"https://a.example/x.png\" alt=\"A &amp; B\""));
        assert!(html.contains("data-href=\"javascript:void\""));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        for forbidden in ["<script", " href=", " src=", " onload="] {
            assert!(!html.contains(forbidden));
        }
    }

    #[test]
    fn task_lists_nested_formatting_and_reference_definitions_remain_editable() {
        let source = "> - [x] [**manual**][guide]\n>   - `code`\n\n[guide]: readme.md\n\n~~old~~";
        let html = render(source);
        assert!(html.contains("<blockquote "));
        assert_eq!(html.matches("<ul ").count(), 2);
        assert!(html.contains("data-s=\"4\" data-e=\"7\" checked"));
        assert!(html.contains("data-href=\"readme.md\""));
        assert!(html.contains("<strong "));
        assert!(html.contains("<del "));
        assert_eq!(html.matches("[guide]: readme.md").count(), 1);
        assert!(!html.contains("[**manual**][guide]"));
    }

    #[test]
    fn bare_links_exclude_trailing_punctuation_code_and_existing_link_labels() {
        let html = render(
            "Visit (https://a.example/path_(here)). Contact a+b@c.example.\n\n`www.code.test` [www.label.test](https://other.example)",
        );
        for expected in [
            "https://a.example/path_(here)",
            "mailto:a+b@c.example",
            "https://other.example",
        ] {
            assert!(
                html.contains(&format!("data-href=\"{expected}\"")),
                "{html}"
            );
        }
        assert_eq!(html.matches("data-href=").count(), 3);
    }

    #[test]
    fn mixed_syntax_produces_monotone_in_bounds_source_maps() {
        let atoms = [
            "a",
            "\\*",
            "\r\n",
            " 😄",
            "&amp;",
            "|",
            "> ",
            "`",
            "**",
            " \n",
            "&#x1F600;",
            "&NotEqualTilde;",
            "~~",
            "[",
            "]",
            "(",
            ")",
            "\\",
            ">",
            "漢",
        ];
        let mut seed = 49u32;
        for _ in 0..600 {
            let mut source = String::new();
            for _ in 0..28 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                source.push_str(atoms[((seed >> 8) as usize) % atoms.len()]);
            }
            check_coordinates(&source, &render(&source));
        }
    }
}
