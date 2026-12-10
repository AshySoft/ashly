use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use ashly::{Interpreter, Origin, Signatures};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::terminal;

use crate::editor::{Below, Done, Editor, Helper, Key};
use crate::history::History;
use crate::reference::{self, Reference};
use crate::screen::{Screen, lay};
use crate::session::{self, Session};

const CORE: &str = "ashly";
const WIDTH: usize = 80;

pub(crate) struct Editing {
    editor: Editor,
    reference: Reference,
    session: Session,
}

struct Asking<'a> {
    interpreter: &'a mut Interpreter,
    reference: &'a Reference,
    width: usize,
}

struct Raw;

impl Editing {
    pub(crate) fn new(history: Option<PathBuf>, session: Option<PathBuf>) -> (Self, Option<String>) {
        let (history, told) = History::open(history);
        let editing =
            Self { editor: Editor::new(history), reference: Reference::new(), session: Session::new(session) };
        (editing, told)
    }

    pub(crate) fn offer(
        &mut self,
        interpreter: &mut Interpreter,
        out: &mut impl Write,
        errors: &mut impl Write,
    ) -> io::Result<()> {
        let text = match self.session.saved() {
            Ok(Some(text)) => text,
            Ok(None) => return Ok(()),
            Err(told) => return writeln!(errors, "{told}"),
        };
        let path = self.session.file.as_ref().map(|path| path.display().to_string()).unwrap_or_default();
        let forms = match session::forms(&text) {
            Ok(forms) => forms,
            Err(error) => return writeln!(errors, "{path}:{error}"),
        };
        let plural = if forms.len() == 1 { "" } else { "s" };
        if forms.is_empty() {
            return Ok(());
        }
        write!(out, "Load the {} definition{plural} of the last session? (y or n) ", forms.len())?;
        out.flush()?;
        let answer = answer()?;
        writeln!(out, "{}", answer.unwrap_or_default())?;
        if !matches!(answer, Some('y' | 'Y')) {
            return Ok(());
        }
        for form in forms {
            let written = &text[form.span];
            interpreter.stop_flag().store(false, Ordering::Relaxed);
            let loaded = interpreter.load_at(session::USER, form.line, form.column, written);
            if let Err(error) = &loaded {
                writeln!(errors, "{path}:{error}")?;
            }
            self.session.ran(written, interpreter.take_entered(), loaded.is_err());
        }
        Ok(())
    }

    pub(crate) fn kept(&mut self, entry: &str, interpreter: &mut Interpreter) {
        self.session.keep(entry, interpreter.take_entered());
    }

    pub(crate) fn save(&self) -> Option<String> {
        self.session.save()
    }

    pub(crate) fn read(
        &mut self,
        prompt: &str,
        interpreter: &mut Interpreter,
        out: &mut impl Write,
        errors: &mut impl Write,
    ) -> io::Result<Option<String>> {
        let mut raw = Some(Raw::enter()?);
        let mut screen = Screen::default();
        let mut asking = Asking { interpreter, reference: &self.reference, width: width() };
        self.editor.start();
        let sent = loop {
            asking.width = width();
            let below = self.editor.below(&mut asking);
            screen.draw(out, &lay(prompt, &self.editor.text, self.editor.cursor, &below, asking.width))?;
            let Some(key) = key(event::read()?) else { continue };
            let waiting = matches!(key, Key::Enter | Key::Ctrl('j')) && event::poll(Duration::ZERO)?;
            match self.editor.key(key, waiting, &mut asking) {
                Some(Done::Send) => break true,
                Some(Done::End) => break false,
                Some(Done::Drop) => {
                    left(&mut self.editor, &mut screen, prompt, out, "^C")?;
                    self.editor.start();
                }
                Some(Done::Print(text)) => screen.above(out, &text)?,
                Some(Done::Clear) => screen.clear(out)?,
                Some(Done::Suspend) if cfg!(unix) => {
                    left(&mut self.editor, &mut screen, prompt, out, "")?;
                    drop(raw.take());
                    stopped();
                    raw = Some(Raw::enter()?);
                }
                None | Some(Done::Suspend) => {}
            }
        };
        left(&mut self.editor, &mut screen, prompt, out, "")?;
        drop(raw);
        if !sent {
            return Ok(None);
        }
        let entry = std::mem::take(&mut self.editor.text);
        if let Some(told) = self.editor.history.add(&entry) {
            writeln!(errors, "{told}")?;
        }
        Ok(Some(entry))
    }
}

fn left(editor: &mut Editor, screen: &mut Screen, prompt: &str, out: &mut impl Write, mark: &str) -> io::Result<()> {
    editor.finished();
    let text = &editor.text;
    screen.leave(out, &lay(prompt, text, text.len(), &Below::Nothing, width()), mark)
}

impl Raw {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        #[cfg(unix)]
        crossterm::execute!(io::stdout(), event::EnableBracketedPaste)?;
        Ok(Self)
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        restore();
    }
}

fn restore() {
    #[cfg(unix)]
    crossterm::execute!(io::stdout(), event::DisableBracketedPaste).ok();
    terminal::disable_raw_mode().ok();
}

pub(crate) fn abandon() {
    if terminal::is_raw_mode_enabled().unwrap_or(false) {
        restore();
    }
}

impl Asking<'_> {
    fn module(&self) -> String {
        self.interpreter.prompt_module().to_owned()
    }

    fn paged(&mut self, name: &str) -> Option<String> {
        let module = self.module();
        let plain = name.rsplit([':', '/']).next().unwrap_or(name).to_lowercase();
        match self.interpreter.signatures(&module, name).ok()? {
            Signatures::Core => Some(plain),
            Signatures::Standard(whole) => Some(paged(&whole)),
            Signatures::Defined(_) => {
                let origins = self.interpreter.definitions(&module, name).ok()?;
                origins.iter().find_map(|origin| match origin {
                    Origin::Core { module, .. } => Some(paged(&format!("{module}:{plain}"))),
                    _ => None,
                })
            }
        }
    }
}

impl Helper for Asking<'_> {
    fn whole(&mut self, text: &str) -> bool {
        !matches!(self.interpreter.read(text), Err(error) if error.is_unfinished())
    }

    fn indent(&mut self, before: &str) -> Option<usize> {
        self.interpreter.indent(before)
    }

    fn names(&mut self) -> Vec<String> {
        let module = self.module();
        let mut names = self.interpreter.core_names(&module).unwrap_or_default();
        names.extend(self.interpreter.completions(&module).unwrap_or_default().into_iter().map(|(name, _)| name));
        names
    }

    fn signatures(&mut self, name: &str) -> Option<Vec<String>> {
        let calls = self.paged(name).map(|paged| self.reference.calls(&paged)).unwrap_or_default();
        if !calls.is_empty() {
            return Some(calls);
        }
        let module = self.module();
        match self.interpreter.signatures(&module, name).ok()? {
            Signatures::Defined(shapes) => Some(shapes),
            _ => None,
        }
    }

    fn documentation(&mut self, name: &str) -> String {
        if let Some(text) = self.paged(name).and_then(|paged| self.reference.entry(&paged)) {
            return reference::render(text, self.width);
        }
        let module = self.module();
        let mut lines = match self.interpreter.signatures(&module, name) {
            Ok(Signatures::Defined(shapes)) => shapes,
            _ => Vec::new(),
        };
        let places = self.interpreter.definitions(&module, name).unwrap_or_default();
        lines.extend(places.iter().filter_map(|origin| match origin {
            Origin::File { path, line, column } => Some(format!("defined at {path}:{line}:{column}")),
            Origin::Prompt { .. } => Some("defined at the prompt".to_owned()),
            Origin::Core { module, line, column } => Some(format!("defined at {module}:{line}:{column}")),
            Origin::Rust => None,
        }));
        if lines.is_empty() { format!("not defined: {name}") } else { lines.join("\n") }
    }
}

fn answer() -> io::Result<Option<char>> {
    let _raw = Raw::enter()?;
    loop {
        match key(event::read()?) {
            Some(Key::Char(typed)) => return Ok(Some(typed)),
            Some(_) => return Ok(None),
            None => {}
        }
    }
}

fn paged(whole: &str) -> String {
    let (module, name) = whole.rsplit_once(':').unwrap_or(("", whole));
    match module.rsplit('/').next() {
        Some(last) if module != CORE && !last.is_empty() => format!("{last}:{name}"),
        _ => name.to_owned(),
    }
}

fn width() -> usize {
    terminal::size().map_or(WIDTH, |(columns, _)| usize::from(columns)).max(1)
}

fn key(event: Event) -> Option<Key> {
    let KeyEvent { code, modifiers, kind, .. } = match event {
        Event::Key(pressed) => pressed,
        Event::Paste(text) => return Some(Key::Paste(text)),
        _ => return None,
    };
    if kind == KeyEventKind::Release {
        return None;
    }
    let control = modifiers.contains(KeyModifiers::CONTROL);
    let alt = modifiers.contains(KeyModifiers::ALT);
    Some(match code {
        KeyCode::Char('7' | '_' | '/') if control => Key::Undo,
        KeyCode::Char(typed) if control => Key::Ctrl(typed.to_ascii_lowercase()),
        KeyCode::Char(typed) if alt => Key::Alt(typed.to_ascii_lowercase()),
        KeyCode::Char(typed) => Key::Char(typed),
        KeyCode::Enter if alt => Key::AltEnter,
        KeyCode::Enter => Key::Enter,
        KeyCode::Tab => Key::Tab,
        KeyCode::Backspace if alt || control => Key::AltBackspace,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Left if alt || control => Key::WordLeft,
        KeyCode::Right if alt || control => Key::WordRight,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::F(1) => Key::Help,
        _ => return None,
    })
}

#[cfg(unix)]
fn stopped() {
    use std::ffi::c_int;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    const SIGTSTP: c_int = 20;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const SIGTSTP: c_int = 18;

    unsafe extern "C" {
        fn raise(signal: c_int) -> c_int;
    }

    unsafe { raise(SIGTSTP) };
}

#[cfg(not(unix))]
fn stopped() {}

#[cfg(test)]
mod tests {
    use ashly::Interpreter;

    use super::Asking;
    use crate::editor::Helper;
    use crate::reference::Reference;

    fn asked(entries: &[&str], ask: impl FnOnce(&mut Asking<'_>)) {
        let mut interpreter = Interpreter::new(1000);
        interpreter.allow_modules(&ashly::BUILTIN_MODULES).expect("every builtin module is one");
        interpreter.set_grants(&ashly::Grants::everything());
        for entry in entries {
            interpreter.load_entry(entry).expect("the entry loads");
        }
        let reference = Reference::new();
        ask(&mut Asking { interpreter: &mut interpreter, reference: &reference, width: 60 });
    }

    #[test]
    fn an_entry_is_whole_unless_it_ends_inside_a_form() {
        asked(&[], |asking| {
            assert!(asking.whole("(+ 1 2)") && asking.whole("") && asking.whole(")"));
            assert!(!asking.whole("(+ 1") && !asking.whole("\"a"));
        });
    }

    #[test]
    fn the_names_are_cores_the_modules_own_and_those_of_modules_it_required() {
        let entries = ["(require (ashly os) :as system)", "(fn twice (x) (* x 2))"];
        asked(&entries, |asking| {
            let names = asking.names();
            for name in ["map", "if", "twice", "system:time"] {
                assert!(names.iter().any(|named| named == name), "{name}");
            }
        });
    }

    #[test]
    fn signatures_come_from_the_reference_pages_or_from_the_definitions() {
        let entries = ["(require (ashly os))", "(require (ashly random))", "(fn twice (x) (* x 2))", "(const limit 3)"];
        asked(&entries, |asking| {
            assert_eq!(asking.signatures("map"), Some(vec!["(map function series)".to_owned()]));
            assert_eq!(asking.signatures("os:time"), Some(vec!["(os:time)".to_owned()]));
            assert_eq!(asking.signatures("random:int8"), Some(vec!["(random:int8 rng)".to_owned()]));
            assert_eq!(asking.signatures("twice"), Some(vec!["(twice x)".to_owned()]));
            assert_eq!(asking.signatures("limit"), Some(Vec::new()));
            assert_eq!(asking.signatures("int8-max"), None);
        });
    }

    #[test]
    fn documentation_is_a_reference_entry_or_the_signatures_and_places_of_a_definition() {
        asked(&["(fn twice (x) (* x 2))"], |asking| {
            assert!(asking.documentation("map").starts_with("(map function series)\n\nGives a list"));
            assert_eq!(asking.documentation("twice"), "(twice x)\ndefined at the prompt");
            assert_eq!(asking.documentation("nothing"), "not defined: nothing");
        });
    }
}
