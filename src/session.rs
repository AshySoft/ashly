use std::fs;
use std::io::ErrorKind;
use std::ops::Range;
use std::path::PathBuf;

use ashly::{Entered, Error};

use crate::history::rewritten_whole;

pub(crate) const USER: &str = "user";

pub(crate) struct Session {
    pub(crate) file: Option<PathBuf>,
    forms: Vec<Kept>,
    changed: bool,
}

struct Kept {
    text: String,
    defined: Vec<String>,
}

pub(crate) struct Form {
    pub(crate) span: Range<usize>,
    pub(crate) line: u32,
    pub(crate) column: u32,
}

impl Session {
    pub(crate) fn new(file: Option<PathBuf>) -> Self {
        Self { file, forms: Vec::new(), changed: false }
    }

    pub(crate) fn saved(&self) -> Result<Option<String>, String> {
        let Some(path) = &self.file else { return Ok(None) };
        match fs::read_to_string(path) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("session: {}: {error}", path.display())),
        }
    }

    pub(crate) fn keep(&mut self, text: &str, entered: Vec<Entered>) {
        for entered in entered.into_iter().filter(|entered| entered.module == USER && !entered.defined.is_empty()) {
            let span = offset(text, entered.start)..offset(text, entered.end);
            self.add(Kept { text: text[span].to_owned(), defined: entered.defined });
        }
    }

    pub(crate) fn ran(&mut self, text: &str, entered: Vec<Entered>, failed: bool) {
        self.changed = true;
        let defined: Vec<String> = if failed {
            named(text).into_iter().collect()
        } else {
            entered.into_iter().filter(|entered| entered.module == USER).flat_map(|entered| entered.defined).collect()
        };
        if failed || !defined.is_empty() {
            self.add(Kept { text: text.to_owned(), defined });
        }
    }

    fn add(&mut self, kept: Kept) {
        self.changed = true;
        let replaced: Vec<usize> = (0..self.forms.len()).filter(|&at| kept.replaces(&self.forms[at])).collect();
        let Some((&first, rest)) = replaced.split_first() else { return self.forms.push(kept) };
        self.forms[first] = kept;
        for &at in rest.iter().rev() {
            self.forms.remove(at);
        }
    }

    pub(crate) fn text(&self) -> String {
        let (giving, others): (Vec<&Kept>, Vec<&Kept>) = self.forms.iter().partition(|kept| kept.gives());
        let forms: Vec<&str> = giving.iter().chain(&others).map(|kept| kept.text.as_str()).collect();
        format!("{}\n", forms.join("\n\n"))
    }

    pub(crate) fn save(&self) -> Option<String> {
        if !self.changed || self.forms.is_empty() {
            return None;
        }
        let path = self.file.as_ref()?;
        let error = rewritten_whole(path, &self.text()).err()?;
        Some(format!("session: {}: {error}", path.display()))
    }
}

impl Kept {
    fn replaces(&self, held: &Self) -> bool {
        !held.defined.is_empty() && held.defined.iter().all(|key| self.defined.contains(key))
    }

    fn gives(&self) -> bool {
        !self.defined.is_empty()
            && self.defined.iter().all(|key| key.starts_with("require ") || key.starts_with("shadow "))
    }
}

fn named(text: &str) -> Option<String> {
    let mut words = text.strip_prefix('(')?.split(|next: char| next.is_whitespace() || "()[]{}\"';".contains(next));
    let kind = match words.next()?.to_lowercase().as_str() {
        "fn" | "macro" | "test" | "record" => "fn",
        "const" => "const",
        "type-group" => "group",
        _ => return None,
    };
    let name = words.find(|word| !word.is_empty())?;
    Some(format!("{kind} {}", name.to_lowercase()))
}

fn offset(text: &str, (line, column): (u32, u32)) -> usize {
    let line: usize = text.split_inclusive('\n').take(line.saturating_sub(1) as usize).map(str::len).sum();
    let skipped = column.saturating_sub(1) as usize;
    text[line..].char_indices().nth(skipped).map_or(text.len(), |(found, _)| line + found)
}

pub(crate) fn forms(text: &str) -> Result<Vec<Form>, Error> {
    let spans = ashly::top_level_forms(text)?;
    Ok(spans
        .into_iter()
        .map(|span| Form { line: line(text, span.start), column: column(text, span.start), span })
        .collect())
}

fn line(text: &str, at: usize) -> u32 {
    u32::try_from(text[..at].matches('\n').count() + 1).unwrap_or(u32::MAX)
}

fn column(text: &str, at: usize) -> u32 {
    let start = text[..at].rfind('\n').map_or(0, |found| found + 1);
    u32::try_from(text[start..at].chars().count() + 1).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ashly::Entered;

    use super::{Session, forms};

    fn entered(line: u32, column: u32, end: u32, module: &str, defined: &[&str]) -> Entered {
        let defined = defined.iter().map(ToString::to_string).collect();
        Entered { start: (line, column), end: (line, end), module: module.to_owned(), defined }
    }

    #[test]
    fn a_session_keeps_the_latest_text_of_each_definition_entered_in_user() {
        let mut session = Session::new(None);
        let text = "(fn f () 1) (+ 1 2) (const a 1)";
        session.keep(text, vec![entered(1, 1, 12, "user", &["fn f"]), entered(1, 13, 20, "user", &[])]);
        session.keep(text, vec![entered(1, 21, 32, "pkg/game", &["const a"])]);
        session.keep("(require (pkg x))", vec![entered(1, 1, 18, "user", &["require x"])]);
        session.keep("(macro m () 1)", vec![entered(1, 1, 15, "user", &["fn m"])]);
        session.keep("(fn f () (x:g))", vec![entered(1, 1, 16, "user", &["fn f"])]);
        session.keep("(begin (fn m () 2) (fn n () 3))", vec![entered(1, 1, 32, "user", &["fn m", "fn n"])]);
        assert_eq!(session.text(), "(require (pkg x))\n\n(fn f () (x:g))\n\n(begin (fn m () 2) (fn n () 3))\n");
    }

    #[test]
    fn a_saved_form_that_fails_is_kept_and_one_that_defines_nothing_is_not() {
        let mut session = Session::new(None);
        session.ran("(fn f () (y:g))", Vec::new(), true);
        session.ran("(print 1)", vec![entered(1, 1, 10, "user", &[])], false);
        session.ran("(const Limit (y:h))", Vec::new(), true);
        session.ran("(fn g () 1)", vec![entered(1, 1, 12, "user", &["fn g"])], false);
        session.ran("(begin (z:f))", Vec::new(), true);
        assert_eq!(session.text(), "(fn f () (y:g))\n\n(const Limit (y:h))\n\n(fn g () 1)\n\n(begin (z:f))\n");
        session.keep("(fn f () 2)", vec![entered(1, 1, 12, "user", &["fn f"])]);
        session.keep("(const limit 3)", vec![entered(1, 1, 16, "user", &["const limit"])]);
        assert_eq!(session.text(), "(fn f () 2)\n\n(const limit 3)\n\n(fn g () 1)\n\n(begin (z:f))\n");
    }

    #[test]
    fn saving_replaces_the_file_only_when_the_session_defined_something() {
        let directory = std::env::temp_dir().join(format!("ashly-session-{}", std::process::id()));
        let file = directory.join("deeper/session.ash");
        let session = Session::new(Some(file.clone()));
        assert_eq!(session.save(), None);
        assert!(!file.exists());
        let mut session = Session::new(Some(file.clone()));
        session.keep("(fn f () 1)", vec![entered(1, 1, 12, "user", &["fn f"])]);
        assert_eq!(session.save(), None);
        assert_eq!(fs::read_to_string(&file).expect("the session is saved"), "(fn f () 1)\n");
        assert_eq!(session.saved(), Ok(Some("(fn f () 1)\n".to_owned())));
        fs::remove_dir_all(directory).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_saved_session_is_private_and_keeps_a_mode_its_user_set() {
        use std::os::unix::fs::PermissionsExt;

        let directory = std::env::temp_dir().join(format!("ashly-session-mode-{}", std::process::id()));
        let file = directory.join("deeper/session.ash");
        let mode = |path: &std::path::Path| fs::metadata(path).expect("the path is there").permissions().mode() & 0o777;
        let mut session = Session::new(Some(file.clone()));
        session.keep("(fn f () 1)", vec![entered(1, 1, 12, "user", &["fn f"])]);
        assert_eq!(session.save(), None);
        assert_eq!((mode(&file), mode(file.parent().expect("a directory"))), (0o600, 0o700));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).expect("the mode is set");
        assert_eq!(session.save(), None);
        assert_eq!(mode(&file), 0o640);
        fs::remove_dir_all(directory).ok();
    }

    #[test]
    fn a_saved_text_parts_into_its_top_level_forms_with_their_places() {
        let text = "; saved\n(fn f (x)\n  \"a ) b\" ; (\n  x)\n\n'(1 2) #\"\\d\" `(a ,b) [1 {a 2}] name";
        let read = forms(text).expect("the text reads");
        let parts: Vec<(&str, u32, u32)> =
            read.into_iter().map(|form| (&text[form.span], form.line, form.column)).collect();
        assert_eq!(
            parts,
            [
                ("(fn f (x)\n  \"a ) b\" ; (\n  x)", 2, 1),
                ("'(1 2)", 6, 1),
                ("#\"\\d\"", 6, 8),
                ("`(a ,b)", 6, 14),
                ("[1 {a 2}]", 6, 22),
                ("name", 6, 32)
            ]
        );
        assert_eq!(forms("(f)\n(g (x)").err().map(|error| error.to_string()), Some("2:1: unclosed list".to_owned()));
    }
}
