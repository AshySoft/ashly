use std::mem;
use std::ops::Range;

use crate::error::{Error, Fault, Position};
use crate::reader::{DEPTH_LIMIT, ends_token};

pub(crate) const DOTS: &str = "...";
const SHEBANG: &str = "#!";
const PREFIXES: [&str; 5] = [",@", "#'", "'", "`", ","];

pub(crate) struct Comment {
    pub(crate) text: String,
    pub(crate) blank: bool,
}

pub(crate) struct Item {
    pub(crate) node: Node,
    pub(crate) span: Range<usize>,
    pub(crate) column: usize,
    pub(crate) dots: bool,
    pub(crate) newline: bool,
    pub(crate) blank: bool,
    pub(crate) comments: Vec<Comment>,
    pub(crate) remark: Option<(usize, String)>,
}

pub(crate) enum Node {
    Atom(String),
    Prefixed(&'static str, Box<Node>),
    Group(Box<Group>),
}

pub(crate) struct Group {
    pub(crate) open: char,
    pub(crate) items: Vec<Item>,
    pub(crate) trailing: Vec<Comment>,
}

pub(crate) struct Outline<'a> {
    pub(crate) shebang: Option<&'a str>,
    pub(crate) top: Group,
}

struct Scanner<'a> {
    text: &'a str,
    offset: usize,
    position: Position,
    depth: usize,
    backquotes: usize,
}

pub(crate) fn outline(text: &str) -> Result<Outline<'_>, Error> {
    let (shebang, offset) = match text.strip_prefix(SHEBANG) {
        Some(_) => {
            let end = text.find('\n').unwrap_or(text.len());
            (Some(&text[..end]), end)
        }
        None => (None, 0),
    };
    let mut scanner = Scanner { text, offset, position: Position::start(0), depth: 0, backquotes: 0 };
    Ok(Outline { shebang, top: scanner.sequence(None)? })
}

pub fn top_level_forms(text: &str) -> Result<Vec<Range<usize>>, Error> {
    Ok(outline(text)?.top.items.into_iter().map(|item| item.span).collect())
}

pub(crate) fn closer(open: char) -> char {
    match open {
        '(' => ')',
        '[' => ']',
        '{' | '#' => '}',
        _ => ' ',
    }
}

pub(crate) fn opener(open: char) -> &'static str {
    match open {
        '(' => "(",
        '[' => "[",
        '{' => "{",
        '#' => "#{",
        _ => "",
    }
}

pub(crate) fn all_dots(node: &Node) -> bool {
    matches!(node, Node::Atom(text) if text.chars().all(|next| next == '.'))
}

impl Scanner<'_> {
    fn peek(&self) -> Option<char> {
        self.text[self.offset..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let next = self.peek()?;
        self.offset += next.len_utf8();
        if next == '\n' {
            self.position.line = self.position.line.saturating_add(1);
            self.position.column = 1;
        } else {
            self.position.column = self.position.column.saturating_add(1);
        }
        Some(next)
    }

    fn sequence(&mut self, opened: Option<(char, Position)>) -> Result<Group, Error> {
        let mut group = Group { open: opened.map_or(' ', |(open, _)| open), items: Vec::new(), trailing: Vec::new() };
        let mut comments = Vec::new();
        let (mut newlines, mut broke, mut gap) = (0, false, 0);
        loop {
            match self.peek() {
                None => {
                    if let Some((open, at)) = opened {
                        return Err(unclosed(open).read_at(at));
                    }
                    group.trailing = comments;
                    return Ok(group);
                }
                Some('\n') => {
                    self.bump();
                    (newlines, broke, gap) = (newlines + 1, true, 0);
                }
                Some(next) if next.is_whitespace() => {
                    self.bump();
                    gap += 1;
                }
                Some(';') => {
                    let text = self.comment();
                    match group.items.last_mut() {
                        Some(last) if !broke => last.remark = Some((gap.max(1), text)),
                        _ => comments.push(Comment { text, blank: newlines > 1 }),
                    }
                    newlines = 0;
                }
                Some(closing @ (')' | ']' | '}')) => {
                    let at = self.position;
                    self.bump();
                    return match opened {
                        Some((open, _)) if closer(open) == closing => {
                            group.trailing = comments;
                            Ok(group)
                        }
                        _ => Err(unmatched(closing).read_at(at)),
                    };
                }
                Some(_) => {
                    let (start, column) = (self.offset, self.position.column.saturating_sub(1) as usize);
                    let (node, hoisted) = self.element()?;
                    let span = start..self.offset;
                    let spread = matches!(&node, Node::Atom(text) if text == DOTS);
                    match group.items.last_mut() {
                        Some(last)
                            if spread
                                && comments.is_empty()
                                && hoisted.is_empty()
                                && !last.dots
                                && last.remark.is_none()
                                && !all_dots(&last.node) =>
                        {
                            last.dots = true;
                            last.span.end = span.end;
                        }
                        _ => {
                            comments.extend(hoisted);
                            let comments = mem::take(&mut comments);
                            let (newline, blank, remark) = (broke, newlines > 1, None);
                            let item = Item { node, span, column, dots: false, newline, blank, comments, remark };
                            group.items.push(item);
                        }
                    }
                    (newlines, broke, gap) = (0, false, 0);
                }
            }
        }
    }

    fn comment(&mut self) -> String {
        let start = self.offset;
        while self.peek().is_some_and(|next| next != '\n') {
            self.bump();
        }
        self.text[start..self.offset].trim_end().to_owned()
    }

    fn element(&mut self) -> Result<(Node, Vec<Comment>), Error> {
        let (depth, backquotes) = (self.depth, self.backquotes);
        let (mut prefixes, mut hoisted) = (Vec::new(), Vec::new());
        let inner = self.prefixed(&mut prefixes, &mut hoisted);
        (self.depth, self.backquotes) = (depth, backquotes);
        let mut node = inner?;
        for prefix in prefixes.into_iter().rev() {
            node = Node::Prefixed(prefix, Box::new(node));
        }
        Ok((node, hoisted))
    }

    fn plain(&mut self) -> Result<Node, Error> {
        let at = self.position;
        let rest = &self.text[self.offset..];
        let node = match rest.chars().next() {
            Some(open @ ('(' | '[' | '{')) => {
                self.descend(at)?;
                self.bump();
                let group = self.sequence(Some((open, at)));
                self.depth -= 1;
                Node::Group(Box::new(group?))
            }
            Some('"') => self.string(at, false)?,
            _ if rest.starts_with("#{") => {
                self.descend(at)?;
                self.bump();
                self.bump();
                let group = self.sequence(Some(('#', at)));
                self.depth -= 1;
                Node::Group(Box::new(group?))
            }
            _ if rest.starts_with("#\"") => self.string(at, true)?,
            _ => self.token(),
        };
        Ok(node)
    }

    fn descend(&mut self, at: Position) -> Result<(), Error> {
        if self.depth == DEPTH_LIMIT {
            return Err(Fault::TooDeep.read_at(at));
        }
        self.depth += 1;
        Ok(())
    }

    fn prefixed(&mut self, prefixes: &mut Vec<&'static str>, hoisted: &mut Vec<Comment>) -> Result<Node, Error> {
        loop {
            let at = self.position;
            let rest = &self.text[self.offset..];
            let Some(prefix) = PREFIXES.into_iter().find(|prefix| rest.starts_with(prefix)) else {
                return self.plain();
            };
            let counted = !prefix.starts_with(',');
            if counted {
                self.descend(at)?;
            } else if self.backquotes == 0 {
                return Err(Fault::CommaOutsideBackquote.read_at(at));
            }
            self.backquotes = match prefix {
                "`" => self.backquotes + 1,
                _ if counted => self.backquotes,
                _ => self.backquotes - 1,
            };
            for _ in prefix.chars() {
                self.bump();
            }
            loop {
                match self.peek() {
                    Some(';') => hoisted.push(Comment { text: self.comment(), blank: false }),
                    Some(next) if next.is_whitespace() => {
                        self.bump();
                    }
                    _ => break,
                }
            }
            match self.peek() {
                None => return Err(Fault::EndsAfter(prefix).read_at(at)),
                Some(')' | ']' | '}') => return Err(Fault::MissingOperand(prefix).read_at(at)),
                Some(_) => prefixes.push(prefix),
            }
        }
    }

    fn string(&mut self, at: Position, raw: bool) -> Result<Node, Error> {
        let start = self.offset;
        self.bump();
        if raw {
            self.bump();
        }
        loop {
            match self.bump() {
                Some('"') => return Ok(Node::Atom(self.text[start..self.offset].to_owned())),
                Some('\\') if self.bump().is_none() => break,
                Some(_) => {}
                None => break,
            }
        }
        Err(Fault::UnclosedString.read_at(at))
    }

    fn token(&mut self) -> Node {
        let start = self.offset;
        while self.peek().is_some_and(|next| !ends_token(next)) {
            self.bump();
        }
        Node::Atom(self.text[start..self.offset].to_owned())
    }
}

fn unclosed(open: char) -> Fault {
    match open {
        '(' => Fault::UnclosedList,
        '[' => Fault::UnclosedVector,
        '#' => Fault::UnclosedSet,
        _ => Fault::UnclosedTable,
    }
}

fn unmatched(closing: char) -> Fault {
    match closing {
        ')' => Fault::UnmatchedParen,
        ']' => Fault::UnmatchedBracket,
        _ => Fault::UnmatchedBrace,
    }
}
