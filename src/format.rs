use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::{iter, ptr};

use crate::Interpreter;
use crate::analyzer::RESERVED;
use crate::builtins::Builtin;
use crate::error::{Error, Position, home};
use crate::files::Space;
use crate::hash::HashMap;
use crate::outline::{Comment, DOTS, Group, Item, Node, Outline, closer, opener, outline};
use crate::reader::COLON;
use crate::value::{CORE_HOME, Inside};

const WIDTH: usize = 100;
const BODY: usize = 2;
const BUILTIN: &str = "ashly";
const MARK: &str = "\u{1}";

enum Piece {
    Text(String),
    Spaces(usize),
    Laid(Rc<Vec<Piece>>),
}

#[derive(Clone)]
struct Laid {
    text: Rc<Vec<Piece>>,
    first: usize,
    end: usize,
    lines: bool,
    fits: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Code,
    Data,
    Bindings,
    Binding,
    Rows,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Call(Option<usize>),
    Set,
    Define(usize),
    Body(usize),
    Flet,
    Aligned,
    Data,
}

struct Plan {
    units: Vec<(Range<usize>, bool)>,
    indent: usize,
    moved: usize,
    follows: bool,
    spans: bool,
    second: Context,
    others: Context,
}

struct Out {
    text: Vec<Piece>,
    column: usize,
    first: Option<usize>,
    fits: bool,
    remarked: bool,
}

#[derive(Default)]
struct Survey {
    own: HashMap<String, usize>,
    base: Option<String>,
    wanted: Vec<(String, String)>,
}

struct Layout<'a> {
    interpreter: &'a Interpreter,
    own: HashMap<String, usize>,
    modules: HashMap<String, usize>,
    base: Option<String>,
    prompt: Option<usize>,
    locals: Vec<(String, usize)>,
    memo: HashMap<(usize, usize, usize), Laid>,
}

impl Interpreter {
    pub fn format(&mut self, text: &str, path: Option<&str>) -> Result<String, Error> {
        let text = text.replace("\r\n", "\n");
        let placed = |error: Error| match path {
            Some(path) => error.placed(&[Arc::from(path)]),
            None => error,
        };
        let Outline { shebang, top } = outline(&text).map_err(placed)?;
        Ok(self.layout(&top, None).top(shebang, &top))
    }

    pub fn indent(&mut self, before: &str) -> Option<usize> {
        let before = before.replace("\r\n", "\n");
        let text = format!("{before}\n{MARK}{}", closers(&before)?);
        let Outline { top, .. } = outline(&text).ok()?;
        let prompt = self.prompt;
        Some(self.layout(&top, Some(prompt)).indent(&top, 0, Context::Code))
    }

    fn layout(&mut self, top: &Group, prompt: Option<usize>) -> Layout<'_> {
        let mut survey = Survey::default();
        survey.group(top);
        self.ready_all();
        let mut modules = HashMap::default();
        for (name, path) in survey.wanted {
            let Ok((module, _)) = self.find(Space::Builtin, &path, 0) else { continue };
            if let Ok(source) = self.load_once(&module, None, Position::start(0), 0) {
                modules.insert(name, home(source));
            }
        }
        Layout {
            interpreter: self,
            own: survey.own,
            modules,
            base: survey.base,
            prompt,
            locals: Vec::new(),
            memo: HashMap::default(),
        }
    }
}

impl Out {
    fn at(column: usize) -> Self {
        Self { text: Vec::new(), column, first: None, fits: true, remarked: false }
    }

    fn write(&mut self, text: &str) {
        match self.text.last_mut() {
            Some(Piece::Text(last)) => last.push_str(text),
            _ => self.text.push(Piece::Text(text.to_owned())),
        }
    }

    fn put(&mut self, text: &str) {
        self.write(text);
        self.column += text.chars().count();
    }

    fn newline(&mut self, indent: usize, blank: bool) {
        if !self.remarked && self.column > WIDTH {
            self.fits = false;
        }
        self.remarked = false;
        self.first.get_or_insert(self.column);
        self.write(if blank { "\n\n" } else { "\n" });
        self.text.push(Piece::Spaces(indent));
        self.column = indent;
    }

    fn line(&mut self, blank: bool) {
        if !self.text.is_empty() {
            self.newline(0, blank);
        }
    }

    fn add(&mut self, laid: &Laid) {
        if laid.lines {
            self.first.get_or_insert(laid.first);
        }
        self.text.push(Piece::Laid(Rc::clone(&laid.text)));
        self.column = laid.end;
        self.fits &= laid.fits;
    }

    fn comment(&mut self, text: &str) {
        if self.column > WIDTH {
            self.fits = false;
        }
        self.write(text);
        self.remarked = true;
    }

    fn remark(&mut self, (gap, text): &(usize, String)) {
        if self.column > WIDTH {
            self.fits = false;
        }
        self.text.push(Piece::Spaces(*gap));
        self.write(text);
        self.remarked = true;
    }

    fn comments(&mut self, comments: &[Comment], indent: usize) {
        for comment in comments {
            self.newline(indent, comment.blank);
            self.comment(&comment.text);
        }
    }

    fn finish(self, after: usize) -> Laid {
        let fits = self.fits && self.column + after <= WIDTH;
        Laid {
            first: self.first.unwrap_or(self.column),
            end: self.column,
            lines: self.first.is_some(),
            fits,
            text: Rc::new(self.text),
        }
    }
}

fn flattened(pieces: &[Piece]) -> String {
    let mut out = String::new();
    let mut stack = vec![pieces.iter()];
    while let Some(next) = stack.last_mut() {
        match next.next() {
            Some(Piece::Text(text)) => out.push_str(text),
            Some(Piece::Spaces(count)) => out.extend(iter::repeat_n(' ', *count)),
            Some(Piece::Laid(inner)) => stack.push(inner.iter()),
            None => drop(stack.pop()),
        }
    }
    out
}

impl Plan {
    fn context(&self, at: usize) -> Context {
        if at == 1 { self.second } else { self.others }
    }
}

impl Survey {
    fn group(&mut self, group: &Group) {
        for item in &group.items {
            let mut node = &item.node;
            while let Node::Prefixed(_, inner) = node {
                node = inner;
            }
            if let Node::Group(inner) = node {
                self.defines(inner);
                self.group(inner);
            }
        }
    }

    fn defines(&mut self, group: &Group) {
        let parts: Vec<&Node> = group.items.iter().map(|item| &item.node).collect();
        match (name(parts.first().copied()).as_deref(), parts.as_slice()) {
            (Some(definer @ ("fn" | "macro" | "method")), [_, defined, Node::Group(parameters), ..]) => {
                if let Some(defined) = name(Some(defined)) {
                    self.own.insert(defined, required(parameters, definer == "method"));
                }
            }
            (Some("require"), [_, Node::Group(path), rest @ ..]) => {
                let path: Vec<Option<String>> = path.items.iter().map(|item| name(Some(&item.node))).collect();
                if let [Some(space), Some(path)] = path.as_slice()
                    && space == BUILTIN
                {
                    let given = match rest {
                        [Node::Atom(keyword), named] if keyword.eq_ignore_ascii_case(":as") => name(Some(named)),
                        _ => None,
                    };
                    let short = given.unwrap_or_else(|| path.rsplit('/').next().unwrap_or(path).to_owned());
                    self.wanted.push((short, path.clone()));
                }
            }
            (Some("shadow"), [_, _, Node::Atom(keyword), named]) if keyword.eq_ignore_ascii_case(":as") => {
                self.base = name(Some(named));
            }
            _ => {}
        }
    }
}

impl Layout<'_> {
    fn top(&mut self, shebang: Option<&str>, top: &Group) -> String {
        let mut out = Out::at(0);
        if let Some(shebang) = shebang {
            out.put(shebang);
        }
        for item in &top.items {
            for comment in &item.comments {
                out.line(comment.blank);
                out.comment(&comment.text);
            }
            out.line(item.blank);
            let laid = self.item(item, 0, 0, Context::Code);
            out.add(&laid);
            if let Some(remark) = &item.remark {
                out.remark(remark);
            }
        }
        for comment in &top.trailing {
            out.line(comment.blank);
            out.comment(&comment.text);
        }
        if !out.text.is_empty() {
            out.write("\n");
        }
        flattened(&out.text)
    }

    fn item(&mut self, item: &Item, column: usize, after: usize, context: Context) -> Laid {
        let tail = if item.dots { after + DOTS.len() } else { after };
        let mut laid = self.node(&item.node, column, tail, context);
        if item.dots {
            laid.text = Rc::new(vec![Piece::Laid(laid.text), Piece::Text(DOTS.to_owned())]);
            laid.end += DOTS.len();
            if !laid.lines {
                laid.first = laid.end;
            }
        }
        laid
    }

    fn node(&mut self, node: &Node, column: usize, after: usize, context: Context) -> Laid {
        match node {
            Node::Atom(text) => atom(text, column, after),
            Node::Prefixed(prefix, inner) => {
                let context = match *prefix {
                    "'" => Context::Data,
                    "#'" => context,
                    _ => Context::Code,
                };
                let mut laid = self.node(inner, column + prefix.len(), after, context);
                laid.text = Rc::new(vec![Piece::Text((*prefix).to_owned()), Piece::Laid(laid.text)]);
                laid
            }
            Node::Group(group) => {
                let key = (ptr::from_ref::<Group>(group) as usize, column, after);
                if let Some(laid) = self.memo.get(&key) {
                    return laid.clone();
                }
                let laid = self.group(group, column, after, context);
                self.memo.insert(key, laid.clone());
                laid
            }
        }
    }

    fn group(&mut self, group: &Group, column: usize, after: usize, context: Context) -> Laid {
        let shape = self.shape_in(group, context);
        if shape == Shape::Data {
            return self.data(group, column, after);
        }
        let scoped = shape == Shape::Flet;
        if scoped {
            self.enter(group);
        }
        let plan = self.plan(group, shape, column, context);
        let rows = context == Context::Rows && group.items.len() > 1;
        let laid = match self.one_line(group, column, after, &plan).filter(|_| !rows) {
            Some(laid) => laid,
            None => self.place(group, column, after, &plan),
        };
        if scoped {
            self.leave(group);
        }
        laid
    }

    fn shape_in(&self, group: &Group, context: Context) -> Shape {
        match (group.open, context) {
            ('[' | '#', _) | ('(', Context::Data) => Shape::Data,
            ('{', _) | (_, Context::Bindings | Context::Rows) => Shape::Aligned,
            (_, Context::Binding) => Shape::Define(1),
            _ => self.shape(group),
        }
    }

    fn indent(&mut self, group: &Group, column: usize, context: Context) -> usize {
        let shape = self.shape_in(group, context);
        if shape == Shape::Flet {
            self.enter(group);
        }
        let inside = column + opener(group.open).len();
        let Some(last) = group.items.last() else { return inside };
        let at = group.items.len() - 1;
        let top = group.open == ' ';
        let plan = (shape != Shape::Data && !top).then(|| self.plan(group, shape, column, context));
        let within = match &plan {
            _ if top => Context::Code,
            Some(plan) => plan.context(at),
            None => Context::Data,
        };
        let mut inner = (&last.node, last.column, within);
        while let (Node::Prefixed(prefix, node), start, within) = inner {
            let within = match *prefix {
                "'" => Context::Data,
                "#'" => within,
                _ => Context::Code,
            };
            inner = (&**node, start + prefix.len(), within);
        }
        match (inner, plan) {
            ((Node::Group(open), start, within), _) => self.indent(open, start, within),
            _ if top => 0,
            _ if at == 0 => inside,
            (_, None) => {
                let call = group.open == '(' && name(group.items.first().map(|item| &item.node)).is_some();
                let second = &group.items[1];
                if call && at > 1 && !second.newline { second.column } else { inside }
            }
            (_, Some(plan)) => indented(group, at, shape, &plan),
        }
    }

    fn head(&self, group: &Group) -> Option<String> {
        let name = name(group.items.first().map(|item| &item.node))?;
        match (name.split_once(':'), &self.base) {
            (Some((prefix, plain)), Some(base)) if prefix == base => Some(plain.to_owned()),
            _ => Some(name),
        }
    }

    fn shape(&self, group: &Group) -> Shape {
        let Some(head) = self.head(group) else { return Shape::Aligned };
        let defined = group.items.get(1).is_some_and(|item| name(Some(&item.node)).is_some());
        match head.as_str() {
            "export" | "declare" => Shape::Data,
            "set" => Shape::Set,
            "fn" if defined && group.items.len() > 2 => Shape::Define(2),
            "fn" | "test" => Shape::Define(1),
            "macro" | "method" => Shape::Define(2),
            "flet" if bindings(group).is_some() => Shape::Flet,
            "flet" | "let" | "for" | "while" | "until" | "block" | "case" | "typecase" | "record" | "type-group"
            | "with-gensyms" | "once-only" => Shape::Body(1),
            "begin" | "defer" => Shape::Body(0),
            _ => Shape::Call(self.required(&head)),
        }
    }

    fn required(&self, name: &str) -> Option<usize> {
        if let Some((_, count)) = self.locals.iter().rev().find(|(local, _)| local == name) {
            return Some(*count);
        }
        let shorts = self.prompt.map(|prompt| &self.interpreter.modules[prompt].shorts);
        match name.split_once(':').filter(|(prefix, _)| !prefix.is_empty()) {
            Some((prefix, plain)) if self.base.as_deref() == Some(prefix) => self.core(plain),
            Some((prefix, plain)) => match self.modules.get(prefix).copied().or_else(|| shorts?.get(prefix)) {
                Some(CORE_HOME) => self.core(plain),
                found => Some(found.and_then(|home| self.defined(home, plain)).unwrap_or(0)),
            },
            None => match self.own.get(name) {
                Some(&count) => Some(count),
                None => self.prompt.and_then(|prompt| self.defined(prompt, name)).or_else(|| self.core(name)),
            },
        }
    }

    fn core(&self, name: &str) -> Option<usize> {
        match name {
            "require" | "shadow" => Some(1),
            _ if RESERVED.contains(&name) => None,
            _ => Some(self.defined(CORE_HOME, name).unwrap_or(0)),
        }
    }

    fn defined(&self, home: usize, name: &str) -> Option<usize> {
        let interpreter = self.interpreter;
        let symbol = interpreter.symbols.find(home, name)?;
        if let Some(made) = interpreter.macros.get(symbol) {
            return Some(made.code.required);
        }
        if let Some(function) = interpreter.operators.get(symbol) {
            return match &*function.global().inside.borrow() {
                Inside::Code(code, _) => Some(code.required),
                Inside::Methods(methods) => Some(methods.count()),
                Inside::Builtin(builtin) => builtin.arity().map(|(least, _)| least),
                Inside::Nothing => None,
            };
        }
        symbol.builtin().and_then(Builtin::arity).map(|(least, _)| least)
    }

    fn enter(&mut self, group: &Group) {
        for (named, parameters) in bindings(group).into_iter().flatten() {
            self.locals.push((named, required(parameters, false)));
        }
    }

    fn leave(&mut self, group: &Group) {
        let count = bindings(group).map_or(0, Iterator::count);
        self.locals.truncate(self.locals.len() - count);
    }

    fn plan(&self, group: &Group, shape: Shape, column: usize, context: Context) -> Plan {
        let count = group.items.len();
        let inner = if context == Context::Data { Context::Data } else { Context::Code };
        let (second, others) = match (shape, context) {
            (_, Context::Bindings) => (Context::Binding, Context::Binding),
            (Shape::Flet, _) => (Context::Bindings, Context::Code),
            (Shape::Body(_), _) if self.head(group).as_deref() == Some("let") => (Context::Rows, Context::Code),
            (Shape::Call(_), _) if self.head(group).as_deref() == Some("shadow") => (Context::Data, Context::Code),
            _ => (inner, inner),
        };
        let head =
            column + 1 + group.items.first().map_or(0, |item| self.flat(&item.node).map_or(0, |text| width(&text))) + 1;
        let (op, starts, indent) = match shape {
            Shape::Call(required) => match pairs(&group.items, required.map(|required| required + 1)) {
                1 => (3, 1, head),
                starts => (2, starts, head),
            },
            Shape::Set => (3, 1, head),
            Shape::Define(distinguished) | Shape::Body(distinguished) => (1 + distinguished, count, column + BODY),
            Shape::Flet => (2, count, column + BODY),
            Shape::Aligned | Shape::Data if group.open == '{' => (2, 0, column + 1),
            Shape::Aligned | Shape::Data => (1, count, column + 1),
        };
        let paired = starts < op && op <= count;
        let op = op.min(count);
        let starts = starts.max(op).min(count);
        let mut units = vec![(0..op, paired)];
        units.extend((op..starts).map(|at| (at..at + 1, false)));
        let mut at = starts;
        while at < count {
            let end = (at + 2).min(count);
            units.push((at..end, end - at == 2));
            at = end;
        }
        let (moved, follows) = match shape {
            Shape::Call(_) | Shape::Set => (column + 1, true),
            Shape::Body(_) | Shape::Flet => (column + 2 * BODY, false),
            Shape::Define(_) | Shape::Aligned | Shape::Data => (indent, false),
        };
        let spans = !matches!(shape, Shape::Define(_) | Shape::Body(_) | Shape::Flet);
        Plan { units, indent, moved, follows, spans, second, others }
    }

    fn one_line(&mut self, group: &Group, column: usize, after: usize, plan: &Plan) -> Option<Laid> {
        if self.hard(group) {
            return None;
        }
        let mut out = Out::at(column);
        out.put(opener(group.open));
        let count = group.items.len();
        for (at, item) in group.items.iter().enumerate() {
            if at > 0 {
                out.put(" ");
            }
            match self.flat_item(item) {
                Some(text) => {
                    out.put(&text);
                    if out.column > WIDTH {
                        return None;
                    }
                }
                None if at + 1 == count && plan.spans => {
                    let laid = self.item(item, out.column, after + 1, plan.context(at));
                    out.add(&laid);
                }
                None => return None,
            }
        }
        out.put(&closer(group.open).to_string());
        let laid = out.finish(after);
        laid.fits.then_some(laid)
    }

    fn hard(&self, group: &Group) -> bool {
        let items = &group.items;
        items.iter().skip(1).any(|item| item.newline)
            || items.iter().any(|item| !item.comments.is_empty() || item.remark.is_some())
            || !group.trailing.is_empty()
            || (group.open == '(' && items.len() > 3 && self.head(group).as_deref() == Some("set"))
            || (group.open == '(' && self.head(group).as_deref() == Some("let") && rows(items.get(1)))
    }

    fn flat_item(&self, item: &Item) -> Option<String> {
        let mut text = self.flat(&item.node)?;
        if item.dots {
            text.push_str(DOTS);
        }
        Some(text)
    }

    fn flat(&self, node: &Node) -> Option<String> {
        match node {
            Node::Atom(text) => (!text.contains('\n')).then(|| text.clone()),
            Node::Prefixed(prefix, inner) => Some(format!("{prefix}{}", self.flat(inner)?)),
            Node::Group(group) if self.hard(group) => None,
            Node::Group(group) => {
                let parts: Option<Vec<String>> = group.items.iter().map(|item| self.flat_item(item)).collect();
                Some(format!("{}{}{}", opener(group.open), parts?.join(" "), closer(group.open)))
            }
        }
    }

    fn place(&mut self, group: &Group, column: usize, after: usize, plan: &Plan) -> Laid {
        let items = &group.items;
        let mut out = Out::at(column);
        out.put(opener(group.open));
        let mut key = column + 1;
        let mut indent = plan.indent;
        for (unit, (range, pair)) in plan.units.iter().enumerate() {
            for at in range.clone() {
                let item = &items[at];
                let tail = if at + 1 == items.len() && item.remark.is_none() { after + 1 } else { 0 };
                let starts = (unit > 0 && at == range.start)
                    || (at > range.start && (!item.comments.is_empty() || items[at - 1].remark.is_some()));
                if at == 0 {
                    lead(&mut out, item, column + 1);
                } else if starts {
                    let here = if unit == 0 { plan.moved } else { indent };
                    if unit == 0 && plan.follows {
                        indent = plan.moved;
                    }
                    out.comments(&item.comments, here);
                    out.newline(here, item.blank);
                } else {
                    let laid = self.item(item, out.column + 1, tail, plan.context(at));
                    let value = *pair && at + 1 == range.end && at > range.start;
                    if value && too_wide(&laid) {
                        out.newline(key, false);
                    } else {
                        out.put(" ");
                        key = out.column;
                        out.add(&laid);
                        if let Some(remark) = &item.remark {
                            out.remark(remark);
                        }
                        continue;
                    }
                }
                key = out.column;
                let laid = self.item(item, out.column, tail, plan.context(at));
                out.add(&laid);
                if let Some(remark) = &item.remark {
                    out.remark(remark);
                }
            }
        }
        out.comments(&group.trailing, indent);
        if out.remarked {
            out.newline(indent, false);
        }
        out.put(&closer(group.open).to_string());
        out.finish(after)
    }

    fn data(&mut self, group: &Group, column: usize, after: usize) -> Laid {
        let items = &group.items;
        let mut out = Out::at(column);
        out.put(opener(group.open));
        let call = group.open == '(' && name(items.first().map(|item| &item.node)).is_some();
        let mut indent = column + opener(group.open).len();
        for (at, item) in items.iter().enumerate() {
            let tail = if at + 1 == items.len() && item.remark.is_none() { after + 1 } else { 0 };
            if at == 0 {
                lead(&mut out, item, indent);
            } else if item.newline || !item.comments.is_empty() || items[at - 1].remark.is_some() {
                out.comments(&item.comments, indent);
                out.newline(indent, item.blank);
            } else {
                let laid = self.item(item, out.column + 1, tail, Context::Data);
                if too_wide(&laid) {
                    out.newline(indent, false);
                } else {
                    out.put(" ");
                    if at == 1 && call && out.first.is_none() {
                        indent = out.column;
                    }
                    out.add(&laid);
                    if let Some(remark) = &item.remark {
                        out.remark(remark);
                    }
                    continue;
                }
            }
            let laid = self.item(item, out.column, tail, Context::Data);
            out.add(&laid);
            if let Some(remark) = &item.remark {
                out.remark(remark);
            }
        }
        out.comments(&group.trailing, indent);
        if out.remarked {
            out.newline(indent, false);
        }
        out.put(&closer(group.open).to_string());
        out.finish(after)
    }
}

fn indented(group: &Group, at: usize, shape: Shape, plan: &Plan) -> usize {
    let items = &group.items;
    let unit = plan.units.iter().position(|(range, _)| range.contains(&at)).unwrap_or(0);
    let (range, pair) = &plan.units[unit];
    let followed = || plan.follows && items[1..plan.units[0].0.end].iter().any(|item| item.newline);
    match shape {
        _ if *pair && at + 1 == range.end && at > range.start => items[at - 1].column,
        _ if unit == 0 => plan.moved,
        _ if followed() => plan.moved,
        Shape::Call(_) | Shape::Set if !items[1].newline => items[1].column,
        _ => plan.indent,
    }
}

fn closers(text: &str) -> Option<String> {
    let mut open = Vec::new();
    let mut characters = text.chars().peekable();
    while let Some(next) = characters.next() {
        match next {
            '"' => loop {
                match characters.next()? {
                    '"' => break,
                    '\\' => {
                        characters.next()?;
                    }
                    _ => {}
                }
            },
            ';' => while characters.next_if(|&next| next != '\n').is_some() {},
            '(' | '[' | '{' => open.push(next),
            ')' | ']' | '}' if open.pop().map(closer) != Some(next) => return None,
            _ => {}
        }
    }
    Some(open.into_iter().rev().map(closer).collect())
}

fn lead(out: &mut Out, item: &Item, indent: usize) {
    for (at, comment) in item.comments.iter().enumerate() {
        if at > 0 {
            out.newline(indent, comment.blank);
        }
        out.comment(&comment.text);
    }
    if !item.comments.is_empty() {
        out.newline(indent, item.blank);
    }
}

fn pairs(items: &[Item], from: Option<usize>) -> usize {
    let Some(from) = from else { return items.len() };
    let keyword = |item: &Item| matches!(&item.node, Node::Atom(text) if text.len() > 1 && text.starts_with(':'));
    let Some(start) = items.iter().skip(from).position(keyword).map(|found| found + from) else {
        return items.len();
    };
    let rest = &items[start..];
    let alternates = rest.len().is_multiple_of(2) && rest.iter().step_by(2).all(keyword);
    if alternates { start } else { items.len() }
}

fn required(parameters: &Group, method: bool) -> usize {
    let mut count = 0;
    for parameter in &parameters.items {
        match &parameter.node {
            _ if parameter.dots => break,
            Node::Atom(text) if text.starts_with(':') || text.ends_with(DOTS) => break,
            Node::Group(written) if method && written.open == '[' => count += written.items.len().saturating_sub(1),
            Node::Group(written)
                if written.open == '('
                    && written.items.iter().any(|item| matches!(&item.node, Node::Atom(text) if text == COLON)) =>
            {
                match written.items.first().map(|item| &item.node) {
                    Some(Node::Atom(text)) if text.starts_with(':') => break,
                    _ => count += written.items.len().saturating_sub(2),
                }
            }
            _ => count += 1,
        }
    }
    count
}

fn name(node: Option<&Node>) -> Option<String> {
    match node? {
        Node::Atom(text) if !text.starts_with('"') && !text.starts_with("#\"") => Some(text.to_lowercase()),
        _ => None,
    }
}

fn atom(text: &str, column: usize, after: usize) -> Laid {
    if let (Some((first, _)), Some((_, last))) = (text.split_once('\n'), text.rsplit_once('\n')) {
        let (first, end) = (column + width(first), width(last));
        let text = Rc::new(vec![Piece::Text(text.to_owned())]);
        return Laid { text, first, end, lines: true, fits: first <= WIDTH && end + after <= WIDTH };
    }
    let end = column + width(text);
    Laid {
        text: Rc::new(vec![Piece::Text(text.to_owned())]),
        first: end,
        end,
        lines: false,
        fits: end + after <= WIDTH,
    }
}

fn width(text: &str) -> usize {
    text.chars().count()
}

fn bindings(group: &Group) -> Option<impl Iterator<Item = (String, &Group)>> {
    let Some(Node::Group(bindings)) = group.items.get(1).map(|item| &item.node) else { return None };
    let found: Option<Vec<(String, &Group)>> = bindings.items.iter().map(binding).collect();
    found.filter(|_| bindings.open == '(').map(Vec::into_iter)
}

fn binding(item: &Item) -> Option<(String, &Group)> {
    let Node::Group(binding) = &item.node else { return None };
    match binding.items.as_slice() {
        [named, Item { node: Node::Group(parameters), .. }, ..] if binding.open == '(' && parameters.open == '(' => {
            name(Some(&named.node)).map(|named| (named, &**parameters))
        }
        _ => None,
    }
}

fn rows(bindings: Option<&Item>) -> bool {
    matches!(bindings, Some(Item { node: Node::Group(bindings), .. }) if bindings.open == '(' && bindings.items.len() > 1)
}

fn too_wide(laid: &Laid) -> bool {
    laid.first > WIDTH || (!laid.lines && !laid.fits)
}
