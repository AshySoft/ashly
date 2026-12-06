use std::collections::HashMap;
use std::mem;

use unicode_width::UnicodeWidthStr;

const PAGES: [&str; 2] =
    [include_str!("../site/content/core-reference.md"), include_str!("../site/content/standard-library.md")];
const FENCE: &str = "```";
const CODE: &str = "  ";

pub(crate) struct Reference {
    entries: Vec<Entry>,
    names: HashMap<String, usize>,
}

struct Entry {
    spans: Vec<String>,
    text: &'static str,
}

impl Reference {
    pub(crate) fn new() -> Self {
        let mut reference = Self { entries: Vec::new(), names: HashMap::new() };
        for page in PAGES {
            let starts: Vec<usize> = page
                .match_indices('\n')
                .map(|(at, _)| at + 1)
                .filter(|&at| page[at..].starts_with("## ") || page[at..].starts_with("### "))
                .chain([page.len()])
                .collect();
            for pair in starts.windows(2) {
                let text = page[pair[0]..pair[1]].trim_end();
                if let Some(heading) = text.lines().next().and_then(|line| line.strip_prefix("### ")) {
                    reference.add(heading, text);
                }
            }
        }
        reference
    }

    fn add(&mut self, heading: &str, text: &'static str) {
        let spans = spans(heading);
        for span in &spans {
            if let Some(name) = named(span) {
                self.names.entry(name.to_owned()).or_insert(self.entries.len());
            }
        }
        self.entries.push(Entry { spans, text });
    }

    pub(crate) fn entry(&self, name: &str) -> Option<&'static str> {
        self.names.get(name).map(|&at| self.entries[at].text)
    }

    pub(crate) fn calls(&self, name: &str) -> Vec<String> {
        let Some(&at) = self.names.get(name) else { return Vec::new() };
        let spans = self.entries[at].spans.iter();
        spans.filter(|span| span.starts_with('(') && named(span) == Some(name)).cloned().collect()
    }
}

fn spans(text: &str) -> Vec<String> {
    let mut spans = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        let ticks = rest[start..].len() - rest[start..].trim_start_matches('`').len();
        let fence = &rest[start..start + ticks];
        let inside = &rest[start + ticks..];
        let Some(end) = inside.find(fence) else { break };
        let span = &inside[..end];
        let span = if span.starts_with(' ') && span.ends_with(' ') && span.len() > 1 {
            &span[1..span.len() - 1]
        } else {
            span
        };
        spans.push(span.to_owned());
        rest = &inside[end + ticks..];
    }
    spans
}

fn named(span: &str) -> Option<&str> {
    match span.strip_prefix('(') {
        Some(call) => call.split([' ', ')']).next().filter(|name| !name.is_empty()),
        None if span.starts_with(['\'', '`', ',']) => None,
        None => Some(span),
    }
}

pub(crate) fn render(text: &str, width: usize) -> String {
    let width = width.max(20);
    let mut lines = text.lines();
    let mut out: Vec<String> = Vec::new();
    if let Some(heading) = lines.next() {
        let heading = heading.trim_start_matches('#').trim();
        let heading = heading.rsplit_once(" {#").map_or(heading, |(before, _)| before);
        out.extend(heading.split("<br>").map(|part| spans(part).join(" ")));
    }
    let mut block: Vec<&str> = Vec::new();
    let mut fenced = false;
    for line in lines {
        if line.starts_with(FENCE) {
            flush(&mut out, &mut block, width);
            fenced = !fenced;
            continue;
        }
        if fenced {
            out.push(format!("{CODE}{line}").trim_end().to_owned());
        } else if line.trim().is_empty() {
            flush(&mut out, &mut block, width);
            if out.last().is_some_and(|last| !last.is_empty()) {
                out.push(String::new());
            }
        } else {
            block.push(line);
        }
    }
    flush(&mut out, &mut block, width);
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out.join("\n")
}

fn flush(out: &mut Vec<String>, block: &mut Vec<&str>, width: usize) {
    if block.is_empty() {
        return;
    }
    if out.last().is_some_and(|last| !last.is_empty()) {
        out.push(String::new());
    }
    let mut item = String::new();
    let mut hanging = 0;
    for line in mem::take(block) {
        if line.starts_with('|') {
            wrapped(out, &mem::take(&mut item), hanging, width);
            out.push(inline(line));
        } else if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix(": ")) {
            wrapped(out, &mem::take(&mut item), hanging, width);
            item = format!("{}{}", &line[..2], inline(rest));
            hanging = 2;
        } else if item.is_empty() {
            item = inline(line);
            hanging = 0;
        } else {
            item.push(' ');
            item.push_str(&inline(line));
        }
    }
    wrapped(out, &item, hanging, width);
}

fn wrapped(out: &mut Vec<String>, text: &str, hanging: usize, width: usize) {
    if text.is_empty() {
        return;
    }
    let mut line = String::new();
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        if !line.is_empty() && line.width() + 1 + word.width() > width {
            out.push(mem::take(&mut line));
            line = " ".repeat(hanging);
        }
        if !line.trim().is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    out.push(line);
}

fn inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|at| open + at) else { break };
        let Some(end) = rest[close..].find(')').map(|at| close + at) else { break };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..close]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out.replace("**", "").replace("<br>", " ")
}

#[cfg(test)]
mod tests {
    use super::{Reference, render};

    #[test]
    fn every_name_of_a_heading_finds_its_entry_and_its_calls() {
        let reference = Reference::new();
        assert_eq!(reference.calls("map"), ["(map function series)"]);
        assert_eq!(reference.calls("remove"), ["(remove function series)"]);
        assert_eq!(reference.calls("require"), ["(require path)", "(require path :as name)"]);
        assert_eq!(reference.calls("os:time"), ["(os:time)"]);
        assert!(reference.calls("int8-max").is_empty());
        assert!(reference.entry("int8-max").is_some_and(|text| text.contains("{#limits}")));
        assert!(reference.entry("math:pi").is_some());
        assert!(reference.entry("backquote").is_some());
        assert!(reference.entry("nothing-at-all").is_none());
    }

    #[test]
    fn an_entry_shows_as_text_wrapped_to_the_width_with_links_as_their_text() {
        let reference = Reference::new();
        let shown = render(reference.entry("map").expect("map has an entry"), 40);
        let lines: Vec<&str> = shown.lines().collect();
        assert_eq!(lines[..3], ["(map function series)", "", "Gives a list of the function's values."]);
        assert!(lines.contains(&"  (map 'abs '(-1 2 -3))                   ; (1 2 3)"), "{shown}");
        let shown = render(reference.entry("filter").expect("filter has an entry"), 30);
        assert!(shown.starts_with("(filter function series)\n(remove function series)\n\nGive the items"), "{shown}");
        assert!(shown.lines().all(|line| line.starts_with("  ") || line.len() <= 30), "{shown}");
        assert!(!shown.contains("](#"));
    }
}
