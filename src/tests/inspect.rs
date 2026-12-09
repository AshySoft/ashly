use super::{in_files, interpreter, module, packages};
use crate::{ErrorKind, HostValue, Inspection, Interpreter, Opens, Part};

fn rendered(view: &Inspection, from: usize, count: usize) -> Vec<String> {
    let lines = view.lines(from, count).into_iter().map(|line| {
        let opens = match line.opens {
            Opens::Nothing => String::new(),
            Opens::Part(number) => format!(" ->{number}"),
            Opens::Place { path, line, column } => format!(" @{}:{line}:{column}", in_files(&path)),
        };
        format!("{}: {}{opens}", line.label, line.text)
    });
    lines.collect()
}

fn whole(view: &Inspection) -> String {
    let lines = rendered(view, 0, view.line_count());
    format!("{} {}\n{}", view.title(), view.kind(), lines.join("\n"))
}

fn viewed(interpreter: &mut Interpreter, text: &str) -> Inspection {
    let value = interpreter.load(text).expect("the value is made");
    interpreter.inspect(&value).expect("the value is inspected")
}

fn inspected(text: &str) -> String {
    whole(&viewed(&mut interpreter(), text))
}

fn opened(interpreter: &mut Interpreter, view: &Inspection, number: usize) -> Inspection {
    match view.part(number).expect("the line is a part") {
        Part::Value(value) => interpreter.inspect(&value).expect("the part is inspected"),
        Part::Module(name) => interpreter.inspect_module(&name).expect("the module is inspected"),
    }
}

#[test]
fn a_list_shows_its_elements_by_position_a_page_at_a_time() {
    let view = viewed(&mut interpreter(), "(range 0 249)");
    assert_eq!((view.kind(), view.header_count(), view.line_count()), (":list", 0, 250));
    assert_eq!(rendered(&view, 0, 2), ["0: 0 ->0", "1: 1 ->1"]);
    assert_eq!(rendered(&view, 200, 100).len(), 50);
    assert_eq!(rendered(&view, 249, 100), ["249: 249 ->249"]);
    let Some(Part::Value(element)) = view.part(42) else { panic!("an element is a part") };
    assert_eq!(element.to_string(), "42");
    assert!(view.part(250).is_none());
    assert_eq!(inspected("()"), "() :list\n");
}

#[test]
fn a_title_is_the_value_on_one_line_cut_after_one_hundred_characters() {
    let view = viewed(&mut interpreter(), "(range 0 1000)");
    assert_eq!(view.title().chars().count(), 103);
    assert!(view.title().starts_with("(0 1 2 3") && view.title().ends_with("..."));
    assert_eq!(viewed(&mut interpreter(), "\"a\nb\"").title(), r#""a\nb""#);
    let exact = format!("\"{}\"", "x".repeat(98));
    assert_eq!(viewed(&mut interpreter(), &exact).title(), exact);
}

#[test]
fn a_vector_shows_its_element_type_and_length_then_its_elements() {
    let expected = "[1 2] (vector :uint8)\nelement type: :uint8\nlength: 2\n0: 1 ->2\n1: 2 ->3";
    assert_eq!(inspected("(vector :uint8 1 2)"), expected);
    let mut interpreter = interpreter();
    let view = viewed(&mut interpreter, "(record pt (x :uint8) (y :uint8)) (vector 'pt (list (pt :x 1 :y 2))...)");
    assert_eq!(rendered(&view, 0, 3), ["element type: pt", "length: 1", "0: #[pt :x 1 :y 2] ->2"]);
    assert_eq!(whole(&opened(&mut interpreter, &view, 2)), "#[pt :x 1 :y 2] pt\nx: 1 ->0\ny: 2 ->1");
}

#[test]
fn a_table_shows_its_count_then_each_key_labeling_its_value_in_order() {
    assert_eq!(inspected("{b 1 a '(2)}"), "{b 1 a (2)} :table\ncount: 2\nb: 1 ->1\na: (2) ->2");
    let text = "(let ((t {})) (for (n (range 20 1 :by -1)) (set t (put t n (* n n)))) (put t 7 0))";
    let view = viewed(&mut interpreter(), text);
    assert_eq!(view.line_count(), 21);
    assert_eq!(rendered(&view, 0, 1), ["count: 20"]);
    assert_eq!(rendered(&view, 1, 2), ["20: 400 ->1", "19: 361 ->2"]);
    assert_eq!(rendered(&view, 14, 1), ["7: 0 ->14"]);
}

#[test]
fn a_set_shows_its_count_then_each_member_by_its_place_in_order() {
    assert_eq!(inspected("#{b \"a\"}"), "#{b \"a\"} :set\ncount: 2\n0: b ->1\n1: \"a\" ->2");
    let view = viewed(&mut interpreter(), "(append (collect (range 20 1 :by -1) :as #{}) 7 0)");
    assert_eq!(view.line_count(), 22);
    assert_eq!(rendered(&view, 0, 2), ["count: 21", "0: 20 ->1"]);
    assert_eq!(rendered(&view, 21, 1), ["20: 0 ->21"]);
}

#[test]
fn an_inspected_table_or_set_shows_what_it_held_after_a_newer_version_grows_past_sixteen() {
    let mut interpreter = interpreter();
    let numbers: Vec<String> = (0..16).map(|n| n.to_string()).collect();
    let pairs: Vec<String> = numbers.iter().map(|n| format!("{n} {n}")).collect();
    let table = viewed(&mut interpreter, &format!("(const t {{{}}}) t", pairs.join(" ")));
    let set = viewed(&mut interpreter, &format!("(const s #{{{}}}) s", numbers.join(" ")));
    interpreter.load("(list (put t 16 16) (append s 16))").expect("both grow");
    assert_eq!((table.line_count(), rendered(&table, 16, 1)), (17, vec!["15: 15 ->16".to_owned()]));
    assert_eq!((set.line_count(), rendered(&set, 16, 1)), (17, vec!["15: 15 ->16".to_owned()]));
}

#[test]
fn a_string_shows_its_length_then_its_lines_none_a_part() {
    let expected = "\"héllo\\nwo\\u0001\\n\" :string\nlength: 10\n1: héllo\n2: wo\\u0001\n3: ";
    assert_eq!(inspected("\"héllo\nwo\u{1}\n\""), expected);
}

#[test]
fn an_integer_from_zero_up_shows_its_hexadecimal_and_binary() {
    assert_eq!(inspected("255"), "255 :uint8\nhexadecimal: 0xff\nbinary: 0b1111_1111");
    assert_eq!(inspected("-5"), "-5 :int8\n");
    let view = viewed(&mut interpreter(), "(* 1_000_000_000_000 1_000_000_000_000)");
    assert_eq!(rendered(&view, 0, 1), ["hexadecimal: 0xd3c2_1bce_cced_a100_0000"]);
    assert_eq!(inspected("1.5"), "1.5 :float64\n");
    assert_eq!(inspected(":go"), ":go :keyword\n");
}

#[test]
fn a_symbol_shows_its_module_and_what_its_name_defines_there() {
    let mut interpreter = interpreter();
    let text =
        "(record point (x :default 0) y) (const pi2 6.28) (macro twice (f) `(begin ,f ,f)) (type-group shape point)";
    interpreter.load(text).expect("the definitions load");
    let view = viewed(&mut interpreter, "'point");
    let expected = "point :symbol\nmodule: user ->0\nfunction: #[function point] ->1\nrecord: (point :x 0 :y y)";
    assert_eq!(whole(&view), expected);
    assert_eq!(whole(&viewed(&mut interpreter, "'pi2")), "pi2 :symbol\nmodule: user ->0\nconstant: 6.28 ->1");
    assert_eq!(whole(&viewed(&mut interpreter, "'twice")), "twice :symbol\nmodule: user ->0\nmacro: (twice f)");
    assert_eq!(whole(&viewed(&mut interpreter, "'shape")), "shape :symbol\nmodule: user ->0\ngroup: (point)");
    assert_eq!(rendered(&viewed(&mut interpreter, "(gensym)"), 0, 1), ["module: none, it is uninterned"]);
    let user = opened(&mut interpreter, &view, 0);
    assert_eq!((user.title(), user.kind()), ("user", "module"));
}

#[test]
fn a_module_shows_its_file_requires_exports_and_definitions() {
    let mut interpreter = packages();
    let text = "(require (ashly bits) :as b)\n(export area)\n(fn area (w h) (* w h))\n(const side 2)";
    module(&mut interpreter, "shapes", text).expect("the module loads");
    let shapes = interpreter.module_of("src/tests/files/shapes.ash");
    let view = interpreter.inspect_module(&shapes).expect("the module is inspected");
    assert_eq!((in_files(&shapes), view.kind()), ("{shapes}".to_owned(), "module"));
    let expected = [
        "file: shapes.ash",
        "require: ashly/bits as b ->1",
        "export: area",
        "area: function #[function area] ->3",
        "side: constant 2 ->4",
    ];
    assert_eq!(in_files(&rendered(&view, 0, view.line_count()).join("\n")), expected.join("\n"));
    let bits = opened(&mut interpreter, &view, 1);
    assert_eq!(rendered(&bits, 0, 1), ["file: none, it is builtin"]);
    let and = rendered(&bits, 0, bits.line_count()).into_iter().find(|line| line.starts_with("and: "));
    assert_eq!(and.as_deref(), Some("and: function #[function and] ->23"));
    let failed = interpreter.inspect_module("pkg/nowhere").err().map(|error| (error.kind(), error.message()));
    assert_eq!(failed, Some((ErrorKind::Module, "not loaded: pkg/nowhere".to_owned())));
}

#[test]
fn a_function_shows_its_name_place_parameters_and_the_variables_it_closes_over() {
    let mut interpreter = packages();
    let text = "(fn spin (n)\n  (let ((k (list n)))\n    (fn (x :by 1) (list x k n))))\n(export spin)";
    module(&mut interpreter, "spin", text).expect("the module loads");
    let spin = interpreter.module_of("src/tests/files/spin.ash");
    let closure = interpreter.call(Some(&spin), "spin", &[HostValue::from(5)]).expect("the closure is made");
    let view = interpreter.inspect(&closure).expect("the closure is inspected");
    assert_eq!((in_files(&closure.to_string()), view.kind()), ("#[function in spin:spin]".to_owned(), ":fn"));
    let expected = "name: fn in spin\nplace: spin.ash:3:5 @spin.ash:3:5\nparameters: (x :by 1)\nk: (5) ->3\nn: 5 ->4";
    assert_eq!(in_files(&rendered(&view, 0, view.line_count()).join("\n")), expected);
    let global = interpreter.load_at(&spin, 9, 1, "#'spin").expect("the function is given");
    let global = interpreter.inspect(&global).expect("the function is inspected");
    assert_eq!(
        in_files(&rendered(&global, 0, 3).join("\n")),
        "name: spin\nplace: spin.ash:1:1 @spin.ash:1:1\nparameters: (n)"
    );
    assert_eq!(rendered(&viewed(&mut interpreter, "#'map"), 1, 1), ["place: ashly:311:1"]);
}

#[test]
fn a_function_with_methods_lists_them_and_one_in_rust_or_emptied_says_so() {
    let mut interpreter = interpreter();
    interpreter.load("(method size ([s :string]) 1)\n(method size ([n :int]) 2)").expect("the methods load");
    let expected =
        "#[function size] :fn\nname: size\nmethod: (size [s :string]) at 1:1\nmethod: (size [n :int]) at 2:1";
    assert_eq!(whole(&viewed(&mut interpreter, "#'size")), expected);
    assert_eq!(rendered(&viewed(&mut interpreter, "#'first"), 0, 2), ["name: first", "code: written in Rust"]);
    let held = interpreter.load("(fn gone () 1) #'gone").expect("the function is made");
    interpreter.load("(macro gone () 1)").expect("the macro replaces it");
    let emptied = interpreter.inspect(&held).expect("the function is inspected");
    assert_eq!(rendered(&emptied, 1, 1), ["code: none, a macro's definition emptied it"]);
}

#[test]
fn a_stream_shows_what_it_reads_from_without_advancing() {
    let mut interpreter = interpreter();
    let stream = interpreter.load("(let ((s (stream '(1 2 3)))) (next s) s)").expect("the stream is made");
    assert_eq!(rendered(&interpreter.inspect(&stream).expect("inspected"), 0, 1), ["items left: (2 3) ->0"]);
    let next = interpreter.call(None, "next", std::slice::from_ref(&stream)).expect("the stream gives");
    assert_eq!(next.to_string(), "2");
    let view = viewed(&mut interpreter, "(let ((s (stream \"héllo\"))) (next s) (next s) s)");
    assert_eq!(rendered(&view, 0, 2), ["series: \"héllo\" ->0", "next position: 2"]);
    assert_eq!(rendered(&viewed(&mut interpreter, "(let ((s (stream 5))) (next s) s)"), 0, 2), ["next: 1", "last: 4"]);
    let view = viewed(&mut interpreter, "(fn area (x) x) (stream #'area)");
    assert_eq!(rendered(&view, 0, 1), ["calls: #[function area] ->0"]);
    let view = viewed(&mut interpreter, "(let ((k 3)) (stream (fn (x) k)))");
    assert_eq!(rendered(&view, 0, 4), ["name: fn", "place: 1:22", "parameters: (x)", "k: 3 ->3"]);
}

#[test]
fn a_value_of_another_interpreter_is_refused() {
    let held = interpreter().load("(list 'a)").expect("the list is made");
    let refused = interpreter().inspect(&held).err().map(|error| error.message());
    assert_eq!(refused.as_deref(), Some("made by another interpreter: (user:a)"));
    let shared = interpreter().inspect(&HostValue::from(3)).expect("a number belongs to none");
    assert_eq!(shared.title(), "3");
}
