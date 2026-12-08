use std::io::{self, Write};
use std::mem;
use std::sync::atomic::Ordering;

use ashly::{Input, Interpreter, Shown, shown_module};

use crate::Budget;
use crate::editing::Editing;

const NOT_TEXT: &str = "stream did not contain valid UTF-8";

pub(crate) struct Console<I, O, E> {
    pub(crate) input: I,
    pub(crate) output: O,
    pub(crate) errors: E,
    pub(crate) prompts: bool,
    pub(crate) shows_values: bool,
    pub(crate) editing: Option<Editing>,
    pub(crate) budget: Budget,
}

impl<I: Input, O: Write, E: Write> Console<I, O, E> {
    pub(crate) fn run(&mut self, interpreter: &mut Interpreter) -> io::Result<Option<u8>> {
        if let Some(mut editing) = self.editing.take() {
            let ran = self.edit(&mut editing, interpreter);
            self.editing = Some(editing);
            return ran;
        }
        let mut entry = String::new();
        loop {
            let prompt = format!("{}> ", shown_module(interpreter.prompt_module()));
            self.prompt(&if entry.is_empty() { prompt } else { " ".repeat(prompt.len()) })?;
            let mut line = Vec::new();
            let ended = self.input.line(&mut line)? == 0;
            entry.push_str(str::from_utf8(&line).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, NOT_TEXT))?);
            if ended {
                self.prompt("\n")?;
            }
            if ended && entry.is_empty() {
                return Ok(None);
            }
            match interpreter.read(&entry) {
                Ok(forms) if forms.is_empty() => entry.clear(),
                Err(error) if error.is_unfinished() && !ended => {}
                _ => {
                    if let Some(status) = self.enter(interpreter, &mem::take(&mut entry))? {
                        return Ok(Some(status));
                    }
                }
            }
        }
    }

    fn edit(&mut self, editing: &mut Editing, interpreter: &mut Interpreter) -> io::Result<Option<u8>> {
        let ended = loop {
            let prompt = format!("{}> ", shown_module(interpreter.prompt_module()));
            let Some(entry) = editing.read(&prompt, interpreter, &mut self.output, &mut self.errors)? else {
                break None;
            };
            if matches!(interpreter.read(&entry), Ok(forms) if forms.is_empty()) {
                continue;
            }
            let status = self.enter(interpreter, &entry)?;
            editing.kept(&entry, interpreter);
            if status.is_some() {
                break status;
            }
        };
        if let Some(told) = editing.save() {
            writeln!(self.errors, "{told}")?;
        }
        Ok(ended)
    }

    fn prompt(&mut self, prompt: &str) -> io::Result<()> {
        if self.prompts {
            write!(self.output, "{prompt}")?;
        }
        self.output.flush()
    }

    fn enter(&mut self, interpreter: &mut Interpreter, entry: &str) -> io::Result<Option<u8>> {
        interpreter.stop_flag().store(false, Ordering::Relaxed);
        match self.budget.given(interpreter, |interpreter| interpreter.load_entry(entry)) {
            Ok(value) if self.shows_values => writeln!(self.output, "{}", Shown(&value)).map(|()| None),
            Ok(_) => Ok(None),
            Err(error) => match error.exit_status() {
                Some(status) => Ok(Some(status)),
                None => writeln!(self.errors, "{error}").map(|()| None),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::{self, Write};
    use std::rc::Rc;
    use std::sync::atomic::Ordering;

    use ashly::Interpreter;

    use super::Console;

    #[derive(Clone, Default)]
    struct Screen(Rc<RefCell<Vec<u8>>>);

    impl Write for Screen {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn typed_to(interpreter: &mut Interpreter, text: &str, prompts: bool, shows_values: bool) -> String {
        let screen = Screen::default();
        let (output, errors) = (screen.clone(), screen.clone());
        let budget = crate::Budget::default();
        let mut console =
            Console { input: text.as_bytes(), output, errors, prompts, shows_values, editing: None, budget };
        console.run(interpreter).expect("a screen takes every write");
        String::from_utf8(screen.0.take()).expect("text is written")
    }

    fn repl() -> Interpreter {
        let mut interpreter = Interpreter::new(1000);
        interpreter.allow_modules(&ashly::BUILTIN_MODULES).expect("every builtin module is one");
        interpreter.set_grants(&ashly::Grants::everything());
        interpreter.set_module_path(Some(concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/files").into()));
        interpreter
    }

    fn typed(text: &str) -> String {
        typed_to(&mut repl(), text, false, true)
    }

    #[test]
    fn each_entry_prints_its_last_value() {
        assert_eq!(typed("(+ 1 2)\n\"a\" 'b\n(list \"a\")\n"), "3\nb\n(\"a\")\n");
    }

    #[test]
    fn an_entry_reads_the_last_values() {
        assert_eq!(typed("(+ 1 2)\n(* #1 2)\n(list #1\n #2)\n"), "3\n6\n(6 3)\n");
    }

    #[test]
    fn an_entry_goes_on_until_its_forms_are_whole() {
        assert_eq!(typed("(+ 1\n\n   2)\n{a\n1}\n\"a\nb\"\n(list '\na)\n`\na\n"), "3\n{a 1}\n\"a\nb\"\n(a)\na\n");
        assert_eq!(typed("(const a 1) (list a\n  a)\n"), "(1 1)\n");
    }

    #[test]
    fn definitions_and_names_last() {
        assert_eq!(typed("(fn f (x) (+ x 1))\n(const a 4)\n(f a)\n"), "f\na\n5\n");
        assert_eq!(typed("(require (pkg user1/foo) :as foo)\n(foo:same 1 1)\n").lines().last(), Some("true"));
    }

    #[test]
    fn a_later_entry_defines_a_name_again() {
        assert_eq!(typed("(fn f () 1)\n(fn f () 2)\n(f)\n"), "f\nf\n2\n");
        assert_eq!(typed("(fn f () 1) (fn f () 2)\n"), "1:13: defined twice: f\n");
    }

    #[test]
    fn each_entry_gets_the_runners_steps_afresh() {
        let screen = Screen::default();
        let (output, errors) = (screen.clone(), screen.clone());
        let budget = crate::Budget::of(Some(300), None);
        let text = "(for (i 200) i) 1\n(for (i 200) i) 2\n(for (i 1000) i) 3\n(for (i 200) i) 4\n";
        let mut console = Console {
            input: text.as_bytes(),
            output,
            errors,
            prompts: false,
            shows_values: true,
            editing: None,
            budget,
        };
        let mut interpreter = repl();
        console.run(&mut interpreter).expect("a screen takes every write");
        assert_eq!(String::from_utf8(screen.0.take()).unwrap(), "1\n2\n1:6: out of steps\n4\n");
        assert_eq!(interpreter.steps_left(), None);
    }

    #[test]
    fn an_error_prints_and_the_next_entry_runs() {
        assert_eq!(
            typed("(first ())\n\n(list 1\n (nope))\n(+ 1 2)\n"),
            "1:1: first of ()\n2:2: undefined function: nope\n3\n"
        );
        assert_eq!(typed("(list 1 (list 2 '(3)... (first ())))\n(list 4)\n"), "1:25: first of ()\n(4)\n");
    }

    #[test]
    fn an_entry_that_cannot_be_finished_is_an_error_at_once() {
        assert_eq!(typed("(list ')\n)\n1)\n2\n"), "1:7: nothing after '\n1:1: unmatched )\n1:2: unmatched )\n2\n");
        assert_eq!(typed("(list .\n1\n"), "1:7: unreadable token: .\n1\n");
    }

    #[test]
    fn an_entry_with_no_forms_prints_nothing() {
        assert_eq!(typed("\n  \n; nothing\n1\n"), "1\n");
    }

    #[test]
    fn input_ending_inside_an_entry_is_the_error_of_its_unfinished_form() {
        assert_eq!(typed("(list 1\n  \"a"), "2:3: unclosed string\n");
        assert_eq!(typed("(+ 1 2)"), "3\n");
        assert_eq!(typed(""), "");
    }

    #[test]
    fn prompts_tell_a_new_entry_from_a_continued_one() {
        let mut interpreter = Interpreter::new(1000);
        assert_eq!(typed_to(&mut interpreter, "(+ 1\n2)\n\n", true, true), "user>       3\nuser> user> \n");
        assert_eq!(typed_to(&mut interpreter, "(+ 1\n", true, true), "user>       \n1:1: unclosed list\nuser> \n");
    }

    #[test]
    fn the_prompt_names_the_module_entries_are_in() {
        let typed = typed_to(&mut repl(), "(require (pkg user1/foo))\n(in-module 'foo)\n(list\n1)\n", true, true);
        assert_eq!(typed, "user> true\nuser> true\npkg/user1/foo>                (1)\npkg/user1/foo> \n");
        let mut interpreter = repl();
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/files/late.ash").replace('\\', "/");
        interpreter.load_file(&file, "1").expect("the file loads");
        let typed = typed_to(&mut interpreter, &format!("(in-module {file:?})\n"), true, true);
        assert_eq!(typed, format!("user> true\n{}> \n", file.trim_end_matches(".ash")));
    }

    #[test]
    fn an_entry_in_a_module_reads_and_defines_as_its_file() {
        let typed = typed(
            "(require (pkg user1/foo))\n(in-module 'foo)\n(fn twice (x) (* x 2))\n(list (same 1 1) hits (twice 2))\n",
        );
        assert_eq!(typed, "true\ntrue\ntwice\n(true 0 4)\n");
    }

    #[test]
    fn in_module_switches_the_forms_after_it_in_its_entry() {
        let typed = typed("(require (pkg user1/foo))\n(in-module 'foo) (same 1 2) (in-module)\n(fn same () 1)\n");
        assert_eq!(typed, "true\ntrue\nsame\n");
    }

    #[test]
    fn values_are_left_out_when_bytecode_stands_in_for_them() {
        assert_eq!(typed_to(&mut Interpreter::new(1000), "1\n(first ())\n", false, false), "1:1: first of ()\n");
    }

    #[test]
    fn a_stop_asked_for_at_the_prompt_is_forgotten() {
        let mut interpreter = Interpreter::new(1000);
        interpreter.stop_flag().store(true, Ordering::Relaxed);
        assert_eq!(typed_to(&mut interpreter, "(+ 1 2)\n", false, true), "3\n");
    }
}
