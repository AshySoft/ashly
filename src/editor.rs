use std::mem;

use crate::history::History;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Char(char),
    Ctrl(char),
    Alt(char),
    Enter,
    AltEnter,
    Tab,
    Backspace,
    AltBackspace,
    Delete,
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    Home,
    End,
    Help,
    Undo,
    Paste(String),
}

pub(crate) trait Helper {
    fn whole(&mut self, text: &str) -> bool;
    fn indent(&mut self, before: &str) -> Option<usize>;
    fn names(&mut self) -> Vec<String>;
    fn signatures(&mut self, name: &str) -> Option<Vec<String>>;
    fn documentation(&mut self, name: &str) -> String;
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Done {
    Send,
    Drop,
    End,
    Print(String),
    Clear,
    Suspend,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Below {
    Nothing,
    Line(String),
    List(Vec<String>),
}

struct Search {
    query: String,
    found: Option<usize>,
    failed: bool,
    before: (String, usize),
}

pub(crate) struct Editor {
    pub(crate) history: History,
    pub(crate) text: String,
    pub(crate) cursor: usize,
    killed: String,
    undone: Vec<(String, usize)>,
    typing: bool,
    goal: Option<usize>,
    walked: Option<usize>,
    draft: String,
    search: Option<Search>,
    listed: Vec<String>,
}

impl Editor {
    pub(crate) fn new(history: History) -> Self {
        Self {
            history,
            text: String::new(),
            cursor: 0,
            killed: String::new(),
            undone: Vec::new(),
            typing: false,
            goal: None,
            walked: None,
            draft: String::new(),
            search: None,
            listed: Vec::new(),
        }
    }

    pub(crate) fn start(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.undone.clear();
        self.typing = false;
        self.goal = None;
        self.walked = None;
        self.draft.clear();
        self.search = None;
        self.listed.clear();
    }

    pub(crate) fn key(&mut self, key: Key, waiting: bool, helper: &mut impl Helper) -> Option<Done> {
        if self.search.is_some() && self.searched(&key) {
            return None;
        }
        let vertical = matches!(key, Key::Ctrl('p' | 'n'));
        if !vertical {
            self.goal = None;
        }
        if key != Key::Tab {
            self.listed.clear();
        }
        let typed = matches!(key, Key::Char(_));
        let done = self.act(key, waiting, helper);
        self.typing = typed;
        done
    }

    fn act(&mut self, key: Key, waiting: bool, helper: &mut impl Helper) -> Option<Done> {
        match key {
            Key::Char(typed) => self.insert(&typed.to_string()),
            Key::Paste(pasted) => self.insert(&pasted.replace("\r\n", "\n").replace('\r', "\n")),
            Key::Enter | Key::Ctrl('j') if waiting => self.insert("\n"),
            Key::Enter | Key::Ctrl('j') if helper.whole(&self.text) => return Some(Done::Send),
            Key::Enter | Key::Ctrl('j') | Key::AltEnter => self.newline(helper),
            Key::Tab => self.tab(helper),
            Key::Ctrl('c') => return Some(Done::Drop),
            Key::Ctrl('d') if self.text.is_empty() => return Some(Done::End),
            Key::Ctrl('l') => return Some(Done::Clear),
            Key::Ctrl('z') => return Some(Done::Suspend),
            Key::Help | Key::Alt('h') => return self.help(helper),
            Key::Ctrl('r') => self.begin_search(),
            Key::Up => self.walk(true),
            Key::Down => self.walk(false),
            Key::Undo => self.undo(),
            _ => self.edit(&key),
        }
        None
    }

    fn edit(&mut self, key: &Key) {
        match key {
            Key::Left | Key::Ctrl('b') => self.cursor = before(&self.text, self.cursor),
            Key::Right | Key::Ctrl('f') => self.cursor = after(&self.text, self.cursor),
            Key::WordLeft | Key::Alt('b') => self.cursor = word_start(&self.text, self.cursor),
            Key::WordRight | Key::Alt('f') => self.cursor = word_end(&self.text, self.cursor),
            Key::Home | Key::Ctrl('a') => self.cursor = line_start(&self.text, self.cursor),
            Key::End | Key::Ctrl('e') => self.cursor = line_end(&self.text, self.cursor),
            Key::Ctrl('p') => self.vertical(true),
            Key::Ctrl('n') => self.vertical(false),
            Key::Backspace | Key::Ctrl('h') => self.delete(before(&self.text, self.cursor), self.cursor, false),
            Key::Delete | Key::Ctrl('d') => self.delete(self.cursor, after(&self.text, self.cursor), false),
            Key::Alt('d') => self.delete(self.cursor, word_end(&self.text, self.cursor), true),
            Key::AltBackspace | Key::Ctrl('w') => self.delete(word_start(&self.text, self.cursor), self.cursor, true),
            Key::Ctrl('k') => {
                let end = line_end(&self.text, self.cursor);
                let end = if end == self.cursor { after(&self.text, end) } else { end };
                self.delete(self.cursor, end, true);
            }
            Key::Ctrl('u') => self.delete(line_start(&self.text, self.cursor), self.cursor, true),
            Key::Ctrl('y') => self.insert(&self.killed.clone()),
            _ => {}
        }
    }

    pub(crate) fn below(&mut self, helper: &mut impl Helper) -> Below {
        if let Some(search) = &self.search {
            let failing = if search.failed { "failing " } else { "" };
            return Below::Line(format!("{failing}search: {}", search.query));
        }
        if !self.listed.is_empty() {
            return Below::List(self.listed.clone());
        }
        let (opened, _) = opened(&self.text[..self.cursor]);
        for &open in opened.iter().rev() {
            if self.text[open..].starts_with('(')
                && let Some(name) = operator(&self.text[open + 1..])
                && let Some(signatures) = helper.signatures(&name).filter(|found| !found.is_empty())
            {
                return Below::Line(signatures.join("  "));
            }
        }
        Below::Nothing
    }

    pub(crate) fn finished(&mut self) {
        self.search = None;
        self.listed.clear();
    }

    fn change(&mut self, start: usize, end: usize, with: &str) {
        if !(self.typing && with.chars().count() == 1 && start == end) {
            self.undone.push((self.text.clone(), self.cursor));
        }
        self.text.replace_range(start..end, with);
        self.cursor = start + with.len();
    }

    fn insert(&mut self, text: &str) {
        self.change(self.cursor, self.cursor, text);
    }

    fn delete(&mut self, start: usize, end: usize, kills: bool) {
        if start == end {
            return;
        }
        if kills {
            self.killed = self.text[start..end].to_owned();
        }
        self.typing = false;
        self.change(start, end, "");
    }

    fn undo(&mut self) {
        if let Some((text, cursor)) = self.undone.pop() {
            self.text = text;
            self.cursor = cursor;
        }
    }

    fn newline(&mut self, helper: &mut impl Helper) {
        self.typing = false;
        let Some(indent) = helper.indent(&self.text[..self.cursor]) else { return self.insert("\n") };
        let start = self.text[..self.cursor].trim_end_matches(' ').len();
        let end =
            self.cursor + (self.text[self.cursor..].len() - self.text[self.cursor..].trim_start_matches(' ').len());
        self.change(start, end, &format!("\n{}", " ".repeat(indent)));
    }

    fn tab(&mut self, helper: &mut impl Helper) {
        let start = line_start(&self.text, self.cursor);
        if self.text[start..self.cursor].trim_start_matches(' ').is_empty() {
            let indent = if start == 0 { Some(0) } else { helper.indent(&self.text[..start - 1]) };
            let Some(indent) = indent else { return };
            let spaces = self.text[start..].len() - self.text[start..].trim_start_matches(' ').len();
            if spaces != indent {
                self.typing = false;
                self.change(start, start + spaces, &" ".repeat(indent));
            }
            self.cursor = start + indent;
        } else {
            self.complete(helper);
        }
    }

    fn complete(&mut self, helper: &mut impl Helper) {
        if opened(&self.text[..self.cursor]).1 {
            return;
        }
        let start = token_start(&self.text, self.cursor);
        let part = self.text[start..self.cursor].to_lowercase();
        if part.is_empty() {
            return;
        }
        let mut found: Vec<String> = helper.names().into_iter().filter(|name| name.starts_with(&part)).collect();
        found.sort_unstable();
        found.dedup();
        let shared = shared(&found);
        if shared.len() > part.len() || (found.len() == 1 && shared != self.text[start..self.cursor]) {
            self.typing = false;
            self.change(start, self.cursor, &shared);
        } else if found.len() > 1 {
            self.listed = found;
        }
    }

    fn help(&mut self, helper: &mut impl Helper) -> Option<Done> {
        let start = token_start(&self.text, self.cursor);
        let end = token_end(&self.text, self.cursor);
        let named = Some(self.text[start..end].to_owned()).filter(|name| {
            !name.is_empty() && !name.starts_with(['#', ':']) && !name.starts_with(|next: char| next.is_ascii_digit())
        });
        let called = || {
            let (opened, _) = opened(&self.text[..self.cursor]);
            let mut calls = opened.into_iter().rev().filter(|&open| self.text[open..].starts_with('('));
            calls.find_map(|open| operator(&self.text[open + 1..]))
        };
        let name = named.or_else(called)?;
        Some(Done::Print(helper.documentation(&name)))
    }

    fn vertical(&mut self, up: bool) {
        let start = line_start(&self.text, self.cursor);
        let goal = *self.goal.get_or_insert_with(|| self.text[start..self.cursor].chars().count());
        let target = if up {
            if start == 0 {
                return;
            }
            line_start(&self.text, start - 1)
        } else {
            let end = line_end(&self.text, self.cursor);
            if end == self.text.len() {
                return;
            }
            end + 1
        };
        let line = &self.text[target..line_end(&self.text, target)];
        self.cursor = target + line.char_indices().nth(goal).map_or(line.len(), |(at, _)| at);
    }

    fn walk(&mut self, back: bool) {
        let count = self.history.entries().len();
        let next = match (self.walked, back) {
            (None, true) if count > 0 => Some(count - 1),
            (Some(at), true) if at > 0 => Some(at - 1),
            (Some(at), false) if at + 1 < count => Some(at + 1),
            (Some(_), false) => None,
            _ => return,
        };
        if self.walked.is_none() {
            self.draft = self.text.clone();
        }
        self.walked = next;
        self.text = match next {
            Some(at) => self.history.entries()[at].clone(),
            None => mem::take(&mut self.draft),
        };
        self.cursor = self.text.len();
        self.undone.clear();
    }

    fn begin_search(&mut self) {
        let before = (self.text.clone(), self.cursor);
        self.search = Some(Search { query: String::new(), found: None, failed: false, before });
    }

    fn searched(&mut self, key: &Key) -> bool {
        let Some(search) = &mut self.search else { return false };
        let newest = self.history.entries().len();
        let from = match key {
            Key::Char(typed) => {
                search.query.push(*typed);
                search.found.map_or(newest, |found| found + 1)
            }
            Key::Backspace => {
                search.query.pop();
                newest
            }
            Key::Ctrl('r') => search.found.unwrap_or(newest),
            Key::Ctrl('g') => {
                let (text, cursor) = mem::take(&mut search.before);
                (self.text, self.cursor) = (text, cursor);
                self.search = None;
                return true;
            }
            _ => {
                if let Some(found) = search.found {
                    self.walked = Some(found);
                    self.draft = mem::take(&mut search.before.0);
                }
                self.search = None;
                return false;
            }
        };
        let query = search.query.clone();
        let entries = self.history.entries();
        let found = (0..from).rev().find(|&at| entries[at].contains(&query));
        let Some(search) = &mut self.search else { return true };
        search.failed = found.is_none() && !query.is_empty();
        if let Some(at) = found.filter(|_| !query.is_empty()) {
            search.found = Some(at);
            self.text = entries[at].clone();
            self.cursor = self.text.find(&query).unwrap_or(self.text.len());
        }
        true
    }
}

fn opened(before: &str) -> (Vec<usize>, bool) {
    let mut open = Vec::new();
    let mut characters = before.char_indices();
    while let Some((at, next)) = characters.next() {
        let closes = match next {
            '"' => '"',
            ';' => '\n',
            '(' | '[' | '{' => {
                open.push(at);
                continue;
            }
            ')' | ']' | '}' => {
                open.pop();
                continue;
            }
            _ => continue,
        };
        loop {
            match characters.next() {
                None => return (open, true),
                Some((_, '\\')) if closes == '"' => {
                    characters.next();
                }
                Some((_, found)) if found == closes => break,
                Some(_) => {}
            }
        }
    }
    (open, false)
}

fn operator(after: &str) -> Option<String> {
    let after = after.trim_start();
    let end = after.find(ends_token).unwrap_or(after.len());
    let name = &after[..end];
    let first = name.chars().next()?;
    (!first.is_ascii_digit() && first != '#' && !name.starts_with(':')).then(|| name.to_lowercase())
}

fn ends_token(next: char) -> bool {
    next.is_whitespace() || matches!(next, '(' | ')' | '{' | '}' | '[' | ']' | '\'' | '`' | ',' | '"' | ';')
}

fn token_start(text: &str, at: usize) -> usize {
    text[..at].trim_end_matches(|next| !ends_token(next)).len()
}

fn token_end(text: &str, at: usize) -> usize {
    text[at..].find(ends_token).map_or(text.len(), |found| at + found)
}

fn shared(names: &[String]) -> String {
    let Some(first) = names.first() else { return String::new() };
    let mut end = first.len();
    for name in names {
        let differs = first.char_indices().zip(name.chars()).find(|((_, mine), theirs)| mine != theirs);
        end = end.min(differs.map_or(name.len(), |((at, _), _)| at));
    }
    first[..end].to_owned()
}

fn before(text: &str, at: usize) -> usize {
    text[..at].char_indices().next_back().map_or(0, |(found, _)| found)
}

fn after(text: &str, at: usize) -> usize {
    text[at..].chars().next().map_or(at, |next| at + next.len_utf8())
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |found| found + 1)
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |found| at + found)
}

fn word_end(text: &str, at: usize) -> usize {
    let rest = &text[at..];
    let start = rest.find(char::is_alphanumeric).unwrap_or(rest.len());
    at + rest[start..].find(|next: char| !next.is_alphanumeric()).map_or(rest.len(), |found| start + found)
}

fn word_start(text: &str, at: usize) -> usize {
    text[..at].trim_end_matches(|next: char| !next.is_alphanumeric()).trim_end_matches(char::is_alphanumeric).len()
}

#[cfg(test)]
mod tests {
    use super::{Below, Done, Editor, Helper, Key};
    use crate::history::History;

    struct Fake;

    impl Helper for Fake {
        fn whole(&mut self, text: &str) -> bool {
            text.matches('(').count() <= text.matches(')').count()
        }

        fn indent(&mut self, before: &str) -> Option<usize> {
            before.matches('"').count().is_multiple_of(2).then_some(2)
        }

        fn names(&mut self) -> Vec<String> {
            ["map", "max", "macro", "filter"].map(String::from).to_vec()
        }

        fn signatures(&mut self, name: &str) -> Option<Vec<String>> {
            (name == "map").then(|| vec!["(map function series)".to_owned()])
        }

        fn documentation(&mut self, name: &str) -> String {
            format!("about {name}")
        }
    }

    fn editor(entries: &[&str]) -> Editor {
        let (mut history, _) = History::open(None);
        for entry in entries {
            history.add(entry);
        }
        Editor::new(history)
    }

    fn typed(editor: &mut Editor, keys: &[Key]) -> Vec<Done> {
        keys.iter().filter_map(|key| editor.key(key.clone(), false, &mut Fake)).collect()
    }

    fn text(keys: &str) -> Vec<Key> {
        keys.chars().map(Key::Char).collect()
    }

    fn shown(editor: &Editor) -> String {
        let mut shown = editor.text.clone();
        shown.insert(editor.cursor, '|');
        shown
    }

    #[test]
    fn enter_sends_a_whole_entry_wherever_the_cursor_is_and_otherwise_starts_an_indented_line() {
        let mut editor = editor(&[]);
        assert!(typed(&mut editor, &text("(f a  ")).is_empty());
        typed(&mut editor, &[Key::Left, Key::Enter]);
        assert_eq!(shown(&editor), "(f a\n  |");
        typed(&mut editor, &[Key::End, Key::Char(')'), Key::Home]);
        assert_eq!(typed(&mut editor, &[Key::Enter]), [Done::Send]);
        let mut editor = super::Editor::new(History::open(None).0);
        typed(&mut editor, &text("(f)"));
        typed(&mut editor, &[Key::AltEnter]);
        assert_eq!(shown(&editor), "(f)\n  |");
        let mut editor = super::Editor::new(History::open(None).0);
        typed(&mut editor, &text("(print \"a"));
        typed(&mut editor, &[Key::Enter]);
        assert_eq!(shown(&editor), "(print \"a\n|");
    }

    #[test]
    fn an_enter_with_keys_already_waiting_is_a_plain_newline_and_a_paste_goes_in_as_it_is() {
        let mut editor = editor(&[]);
        typed(&mut editor, &text("(f)"));
        assert_eq!(editor.key(Key::Enter, true, &mut Fake), None);
        typed(&mut editor, &[Key::Paste("(g\r\n   x)".to_owned())]);
        assert_eq!(shown(&editor), "(f)\n(g\n   x)|");
    }

    #[test]
    fn ctrl_c_drops_the_entry_and_ctrl_d_ends_the_repl_only_when_the_entry_is_empty() {
        let mut editor = editor(&[]);
        assert_eq!(typed(&mut editor, &[Key::Ctrl('d')]), [Done::End]);
        typed(&mut editor, &text("ab"));
        typed(&mut editor, &[Key::Left, Key::Ctrl('d')]);
        assert_eq!(shown(&editor), "a|");
        assert_eq!(typed(&mut editor, &[Key::Ctrl('c')]), [Done::Drop]);
    }

    #[test]
    fn keys_move_by_characters_words_and_lines_as_emacs_moves() {
        let mut editor = editor(&[]);
        typed(&mut editor, &[Key::Paste("(take-while odd? xs)\n  (rest\n  ys)".to_owned())]);
        typed(&mut editor, &[Key::Ctrl('p'), Key::Ctrl('p'), Key::Ctrl('e')]);
        assert_eq!(shown(&editor), "(take-while odd? xs)|\n  (rest\n  ys)");
        typed(&mut editor, &[Key::Alt('b'), Key::Alt('b')]);
        assert_eq!(shown(&editor), "(take-while |odd? xs)\n  (rest\n  ys)");
        typed(&mut editor, &[Key::Ctrl('a'), Key::Alt('f'), Key::Ctrl('f')]);
        assert_eq!(shown(&editor), "(take-|while odd? xs)\n  (rest\n  ys)");
        typed(&mut editor, &[Key::Ctrl('n'), Key::Ctrl('n')]);
        assert_eq!(shown(&editor), "(take-while odd? xs)\n  (rest\n  ys)|");
        typed(&mut editor, &[Key::Ctrl('p')]);
        assert_eq!(shown(&editor), "(take-while odd? xs)\n  (res|t\n  ys)");
    }

    #[test]
    fn kills_put_back_by_ctrl_y_and_undo_takes_back_a_change_or_a_run_of_typing() {
        let mut editor = editor(&[]);
        typed(&mut editor, &text("(list one two)"));
        typed(&mut editor, &[Key::Left, Key::AltBackspace]);
        assert_eq!(shown(&editor), "(list one |)");
        typed(&mut editor, &[Key::Ctrl('a'), Key::Ctrl('k'), Key::Ctrl('y'), Key::Ctrl('y')]);
        assert_eq!(shown(&editor), "(list one )(list one )|");
        typed(&mut editor, &[Key::Undo, Key::Undo]);
        assert_eq!(shown(&editor), "|");
        typed(&mut editor, &[Key::Undo]);
        assert_eq!(shown(&editor), "|(list one )");
        typed(&mut editor, &[Key::Undo]);
        assert_eq!(shown(&editor), "(list one two|)");
        typed(&mut editor, &[Key::Undo]);
        assert_eq!(shown(&editor), "|");
    }

    #[test]
    fn tab_indents_a_line_with_only_spaces_before_the_cursor_and_completes_anywhere_else() {
        let mut editor = editor(&[]);
        typed(&mut editor, &[Key::Paste("(f\n     x)".to_owned()), Key::Home, Key::Tab]);
        assert_eq!(shown(&editor), "(f\n  |x)");
        let mut editor = super::Editor::new(History::open(None).0);
        typed(&mut editor, &text("(fi"));
        typed(&mut editor, &[Key::Tab]);
        assert_eq!(shown(&editor), "(filter|");
        typed(&mut editor, &[Key::Char(' '), Key::Char('M'), Key::Tab]);
        assert_eq!(shown(&editor), "(filter ma|");
        assert_eq!(editor.below(&mut Fake), Below::Nothing);
        typed(&mut editor, &[Key::Tab]);
        let listed = ["macro", "map", "max"].map(String::from).to_vec();
        assert_eq!(editor.below(&mut Fake), Below::List(listed));
        typed(&mut editor, &[Key::Char('p')]);
        assert_eq!(editor.below(&mut Fake), Below::Nothing);
        typed(&mut editor, &text(" \"fi"));
        typed(&mut editor, &[Key::Tab]);
        assert_eq!(shown(&editor), "(filter map \"fi|");
    }

    #[test]
    fn up_and_down_walk_the_history_and_bring_back_the_entry_being_typed() {
        let mut editor = editor(&["(a)", "(b\n c)", "(a)"]);
        typed(&mut editor, &text("draft"));
        typed(&mut editor, &[Key::Up]);
        assert_eq!(shown(&editor), "(a)|");
        typed(&mut editor, &[Key::Up, Key::Up]);
        assert_eq!(shown(&editor), "(b\n c)|");
        typed(&mut editor, &[Key::Down, Key::Down]);
        assert_eq!(shown(&editor), "draft|");
    }

    #[test]
    fn ctrl_r_searches_back_through_the_history_and_ctrl_g_brings_back_the_entry() {
        let mut editor = editor(&["(map f xs)", "(filter g ys)", "(map h zs)"]);
        typed(&mut editor, &text("mine"));
        typed(&mut editor, &[Key::Ctrl('r'), Key::Char('m'), Key::Char('a')]);
        assert_eq!(shown(&editor), "(|map h zs)");
        assert_eq!(editor.below(&mut Fake), Below::Line("search: ma".to_owned()));
        typed(&mut editor, &[Key::Ctrl('r')]);
        assert_eq!(shown(&editor), "(|map f xs)");
        typed(&mut editor, &[Key::Ctrl('r')]);
        assert_eq!(editor.below(&mut Fake), Below::Line("failing search: ma".to_owned()));
        assert_eq!(shown(&editor), "(|map f xs)");
        typed(&mut editor, &[Key::Char('x')]);
        assert_eq!(editor.below(&mut Fake), Below::Line("failing search: max".to_owned()));
        typed(&mut editor, &[Key::Ctrl('g')]);
        assert_eq!(shown(&editor), "mine|");
        typed(&mut editor, &[Key::Ctrl('r'), Key::Char('g'), Key::Ctrl('e')]);
        assert_eq!(shown(&editor), "(filter g ys)|");
        typed(&mut editor, &[Key::Down]);
        assert_eq!(shown(&editor), "(map h zs)|");
    }

    #[test]
    fn help_names_the_name_at_the_cursor_else_the_operator_of_its_call() {
        let mut editor = editor(&[]);
        typed(&mut editor, &text("(map first "));
        assert_eq!(typed(&mut editor, &[Key::Help]), [Done::Print("about map".to_owned())]);
        typed(&mut editor, &[Key::Left, Key::Left]);
        assert_eq!(typed(&mut editor, &[Key::Alt('h')]), [Done::Print("about first".to_owned())]);
        let mut editor = super::Editor::new(History::open(None).0);
        assert_eq!(typed(&mut editor, &[Key::Help]), []);
    }

    #[test]
    fn the_line_below_shows_the_signatures_of_the_innermost_call_that_has_some() {
        let mut editor = editor(&[]);
        typed(&mut editor, &text("(map (fn (x) (other "));
        assert_eq!(editor.below(&mut Fake), Below::Line("(map function series)".to_owned()));
        typed(&mut editor, &text(") \"(other"));
        assert_eq!(editor.below(&mut Fake), Below::Line("(map function series)".to_owned()));
        typed(&mut editor, &text("\")) ; (other"));
        assert_eq!(editor.below(&mut Fake), Below::Nothing);
        let mut editor = super::Editor::new(History::open(None).0);
        typed(&mut editor, &text("(other"));
        assert_eq!(editor.below(&mut Fake), Below::Nothing);
    }
}
