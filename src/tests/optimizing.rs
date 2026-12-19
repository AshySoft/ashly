use std::cell::{Cell, RefCell};
use std::iter;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use super::{interpreter, shown};
use crate::analyzer::{Analyzer, Callee, Kind, Node, Target, Template};
use crate::error::{ANONYMOUS, COMPILER, Position, home};
use crate::hash::HashMap;
use crate::layout::Counted;
use crate::made;
use crate::modules::{self, BUILTIN_MODULES, CORE, TLS, core_text};
use crate::printer::Viewing;
use crate::reader::Reader;
use crate::stickers::{Found, Sticking, shared};
use crate::value::Value;
use crate::{Interpreter, Restart};

const NO_PARAMETERS: &str = "#[parameters :required () :rest false :keys ()]";
const SHARED: &str = "(let ((x 1))
  (flet ((f (y) (block b (if y (return b x) x))))
    (list (f x) (fn f))))";

pub(super) fn analyzed(interpreter: &mut Interpreter, text: &str, sticker: Option<usize>) -> Box<Node> {
    stuck(interpreter, text, sticker.map(|sticker| (sticker, 0)))
}

fn stuck(interpreter: &mut Interpreter, text: &str, sticker: Option<(usize, usize)>) -> Box<Node> {
    interpreter.begin();
    let (at, form) = {
        let _viewing = Viewing::new(Some(interpreter.view(ANONYMOUS)));
        Reader::new(text, ANONYMOUS).form(&mut interpreter.symbols, &interpreter.modules).unwrap().unwrap()
    };
    if let Some((sticker, depth)) = sticker {
        let marked = (0..depth).fold(&form, |outer, _| last_of(outer));
        let mut sticking = Box::<Sticking>::default();
        sticking.find(iter::once(Found::Shared(shared(marked).unwrap(), sticker)), &form);
        interpreter.sticking = Some(sticking);
    }
    Analyzer::new(interpreter, ANONYMOUS, 0).analysis(&form, at).unwrap()
}

fn last_of(list: &Value) -> &Value {
    match list {
        Value::Cons(cell) if matches!(cell.rest, Value::Cons(_)) => last_of(&cell.rest),
        Value::Cons(cell) => &cell.first,
        _ => panic!("{list} is a list"),
    }
}

fn shown_in_compiler(interpreter: &Interpreter, read: Result<Value, crate::Error>) -> String {
    let _viewing = Viewing::new(Some(interpreter.view(COMPILER)));
    read.map_or_else(|error| error.to_string(), |value| value.to_string())
}

pub(super) fn read_in(interpreter: &mut Interpreter, text: &str) -> String {
    let node = analyzed(interpreter, text, None);
    let read = interpreter.read_analysis(&node);
    shown_in_compiler(interpreter, read)
}

fn read(text: &str) -> String {
    read_in(&mut interpreter(), text)
}

fn local(number: usize, name: &str, owner: usize) -> String {
    format!("#[local :number {number} :name user:{name} :owner {owner} :captured false :type false :typing false]")
}

fn constant(at: &str, value: &str) -> String {
    format!("#[constant-node :at (0 1 {at}) :value {value}]")
}

fn walk(value: &Value, found: &mut HashMap<(String, i64), *const ()>) {
    match value {
        Value::Record(record) => {
            let kind = record.made_as.name.name();
            if let ("local" | "named-block" | "group", Value::Integer(number)) = (kind, &record.values()[0]) {
                let held = found.entry((kind.to_owned(), *number)).or_insert(Counted::as_ptr(record).cast());
                assert_eq!(*held, Counted::as_ptr(record).cast(), "{kind} {number} is one record");
            }
            for field in record.values() {
                walk(field, found);
            }
        }
        Value::Cons(cell) => {
            walk(&cell.first, found);
            walk(&cell.rest, found);
        }
        _ => {}
    }
}

#[test]
fn a_constant_and_a_let_with_its_local_read_into_records() {
    assert_eq!(read("1"), constant("1", "1"));
    let x = local(0, "x", 0);
    assert_eq!(
        read("(let ((x 1)) x)"),
        format!(
            "#[let-node :at (0 1 1) :bindings (#[binding :at (0 1 7) :target {x} :value {}]) \
             :body (#[local-node :at (0 1 1) :local {x}])]",
            constant("7", "1")
        )
    );
}

#[test]
fn a_lambda_reads_its_typed_required_rest_and_keyword_parameters() {
    let a = "#[local :number 0 :name user:a :owner 1 :captured false :type :int :typing :parameter]";
    let r = local(1, "r", 1);
    assert_eq!(
        read("(fn ((a : :int) r...) r)"),
        format!(
            "#[lambda-node :at (0 1 1) :lambda #[lambda :at (0 1 1) :name false :id 1 :group false :maker false \
             :written ((user:a : :int) user:r...) :parameters #[parameters :required ({a}) :rest {r} :keys ()] \
             :block false :body (#[local-node :at (0 1 1) :local {r}]) :result false]]"
        )
    );
    let k = local(0, "k", 1);
    assert_eq!(
        read("(fn (:k 1) k)"),
        format!(
            "#[lambda-node :at (0 1 1) :lambda #[lambda :at (0 1 1) :name false :id 1 :group false :maker false \
             :written (:k 1) :parameters #[parameters :required () :rest false \
             :keys (#[key :keyword :k :local {k} :default {} :parts false])] \
             :block false :body (#[local-node :at (0 1 1) :local {k}]) :result false]]",
            constant("5", "1")
        )
    );
}

#[test]
fn a_patterns_targets_read_as_list_vector_and_table_patterns() {
    let [a, b, c] = [(0, "a"), (1, "b"), (2, "c")].map(|(number, name)| local(number, name, 0));
    assert_eq!(
        read("(let (((a [b] {:c c}) '(1 [2] {:c 3}))) a)"),
        format!(
            "#[let-node :at (0 1 1) :bindings (#[binding :at (0 1 7) :target #[list-pattern :parameters \
             #[parameters :required ({a} #[vector-pattern :parameters #[parameters :required ({b}) :rest false :keys ()]] \
             #[table-pattern :keys (:c) :targets ({c})]) :rest false :keys ()]] :value {}]) \
             :body (#[local-node :at (0 1 1) :local {a}])]",
            constant("23", "(1 [2] {:c 3})")
        )
    );
}

#[test]
fn if_begin_while_and_case_read_with_their_forms_and_clauses() {
    assert_eq!(
        read("(if true (begin 1 2) (while false 3))"),
        format!(
            "#[if-node :at (0 1 1) :forms ({} #[begin-node :at (0 1 10) :body ({} {})] \
             #[while-node :at (0 1 22) :test {} :body ({})])]",
            constant("1", "true"),
            constant("10", "1"),
            constant("10", "2"),
            constant("22", "false"),
            constant("22", "3")
        )
    );
    assert_eq!(
        read("(case 1 (1 'a) ((2 3) 'b))"),
        format!(
            "#[case-node :at (0 1 1) :key {} :clauses (#[clause :values (1) :body ({})] \
             #[clause :values (2 3) :body ({})])]",
            constant("1", "1"),
            constant("12", "user:a"),
            constant("23", "user:b")
        )
    );
}

#[test]
fn set_reads_its_assignments_a_captured_local_says_so_and_for_reads_its_binding() {
    let x = "#[local :number 0 :name user:x :owner 0 :captured true :type false :typing false]";
    assert_eq!(
        read("(let ((x 1)) (fn () (set x 2)))"),
        format!(
            "#[let-node :at (0 1 1) :bindings (#[binding :at (0 1 7) :target {x} :value {}]) \
             :body (#[lambda-node :at (0 1 14) :lambda #[lambda :at (0 1 14) :name false :id 1 :group false \
             :maker false :written () :parameters {} :block false \
             :body (#[set-node :at (0 1 21) :assignments (#[assignment :local {x} :value {}])]) :result false]])]",
            constant("7", "1"),
            NO_PARAMETERS,
            constant("21", "2")
        )
    );
    let x = local(0, "x", 0);
    assert_eq!(
        read("(for (x '(1)) x)"),
        format!(
            "#[for-node :at (0 1 1) :binding #[binding :at (0 1 6) :target {x} :value {}] \
             :body (#[local-node :at (0 1 1) :local {x}])]",
            constant("9", "(1)")
        )
    );
}

#[test]
fn a_block_and_its_return_share_one_block_marked_nonlocal_once_a_function_crosses_it() {
    let b = "#[named-block :number 0 :name user:b :owner 0 :nonlocal true]";
    assert_eq!(
        read("(block b (fn () (return b 1)))"),
        format!(
            "#[block-node :at (0 1 1) :block {b} :body (#[lambda-node :at (0 1 10) :lambda #[lambda :at (0 1 10) \
             :name false :id 1 :group false :maker false :written () :parameters {} :block false \
             :body (#[return-node :at (0 1 17) :block {b} :value {}]) :result false]])]",
            NO_PARAMETERS,
            constant("17", "1")
        )
    );
}

#[test]
fn try_reads_its_form_and_handler_and_a_deferring_body_reads_as_a_region() {
    let [e, k] = [(0, "e"), (1, "k")].map(|(number, name)| local(number, name, 1));
    assert_eq!(
        read("(try 1 (fn (e k) 2))"),
        format!(
            "#[try-node :at (0 1 1) :form {} :handler #[lambda-node :at (0 1 8) :lambda #[lambda :at (0 1 8) \
             :name false :id 1 :group false :maker false :written (user:e user:k) \
             :parameters #[parameters :required ({e} {k}) :rest false :keys ()] :block false :body ({}) \
             :result false]]]",
            constant("1", "1"),
            constant("8", "2")
        )
    );
    assert_eq!(
        read("(fn () (defer 1) 2)"),
        format!(
            "#[lambda-node :at (0 1 1) :lambda #[lambda :at (0 1 1) :name false :id 1 :group false :maker false \
             :written () :parameters {0} :block false :body (#[region-node :at (0 1 1) :body (#[defer-node \
             :at (0 1 8) :lambda #[lambda :at (0 1 8) :name false :id 2 :group false :maker false :written () \
             :parameters {0} :block false :body ({1}) :result false]] {2})]) :result false]]",
            NO_PARAMETERS,
            constant("8", "1"),
            constant("1", "2")
        )
    );
}

#[test]
fn definitions_read_with_their_names_declared_types_and_a_methods_signature() {
    let x = local(0, "x", 1);
    let y = "#[local :number 1 :name user:y :owner 1 :captured false :type :int :typing :variable]";
    assert_eq!(
        read("(fn f (x) (declare (y :int) :result :int) (let ((y x)) y))"),
        format!(
            "#[fn-node :at (0 1 1) :name user:f :lambda #[lambda :at (0 1 1) :name user:f :id 1 :group false \
             :maker false :written (user:x) :parameters #[parameters :required ({x}) :rest false :keys ()] \
             :block #[named-block :number 0 :name user:f :owner 1 :nonlocal false] \
             :body (#[let-node :at (0 1 43) :bindings (#[binding :at (0 1 49) :target {y} \
             :value #[local-node :at (0 1 49) :local {x}]]) :body (#[local-node :at (0 1 43) :local {y}])]) \
             :result :int]]"
        )
    );
    assert_eq!(
        read("(macro m (x) x)"),
        format!(
            "#[macro-node :at (0 1 1) :name user:m :lambda #[lambda :at (0 1 1) :name user:m :id 1 :group false \
             :maker false :written (user:x) :parameters #[parameters :required ({x}) :rest false :keys ()] \
             :block #[named-block :number 0 :name user:m :owner 1 :nonlocal false] \
             :body (#[local-node :at (0 1 1) :local {x}]) :result false]]"
        )
    );
    assert_eq!(read("(const k 1)"), format!("#[const-node :at (0 1 1) :name user:k :value {}]", constant("1", "1")));
    let [a, b, c] = [(0, "a"), (1, "b"), (2, "c")].map(|(number, name)| local(number, name, 1));
    assert_eq!(
        read("(method area ([a :int] [b (is :c)] c) 1)"),
        format!(
            "#[method-node :at (0 1 1) :name user:area :signature ((:named :int) (:equal :c) (:any)) \
             :lambda #[lambda :at (0 1 1) :name user:area :id 1 :group false :maker false \
             :written (user:a user:b user:c) :parameters #[parameters :required ({a} {b} {c}) :rest false :keys ()] \
             :block #[named-block :number 0 :name user:area :owner 1 :nonlocal false] :body ({}) :result false] \
             :source 0]",
            constant("1", "1")
        )
    );
}

#[test]
fn calls_read_their_global_builtin_and_local_callees_and_which_arguments_spread() {
    let group = "#[group :number 0 :owner 0]";
    assert_eq!(
        read("(flet ((f () 1)) (list (fn f) (f)))"),
        format!(
            "#[flet-node :at (0 1 1) :group {group} :functions (#[lambda :at (0 1 8) :name user:f :id 1 \
             :group {group} :maker false :written () :parameters {} \
             :block #[named-block :number 0 :name user:f :owner 1 :nonlocal false] :body ({}) :result false]) \
             :body (#[call-node :at (0 1 18) :callee #[builtin-callee :name list :spreads false] \
             :arguments (#[member-node :at (0 1 24) :group {group} :member 0] #[call-node :at (0 1 31) \
             :callee #[local-callee :group {group} :member 0] :arguments ()])])]",
            NO_PARAMETERS,
            constant("8", "1")
        )
    );
    let x = format!("#[local-node :at (0 1 {{}}) :local {}]", local(0, "x", 0));
    assert_eq!(
        read("(let ((x '(1))) (list (g x...) (append x x...)))"),
        format!(
            "#[let-node :at (0 1 1) :bindings (#[binding :at (0 1 7) :target {} :value {}]) \
             :body (#[call-node :at (0 1 17) :callee #[builtin-callee :name list :spreads false] \
             :arguments (#[spread-node :at (0 1 23) :callee #[global-callee :name user:g] :arguments ({}) \
             :spreads (true)] #[call-node :at (0 1 32) :callee #[builtin-callee :name append :spreads 1] \
             :arguments ({} {})])])]",
            local(0, "x", 0),
            constant("10", "(1)"),
            x.replace("{}", "23"),
            x.replace("{}", "32"),
            x.replace("{}", "32")
        )
    );
}

#[test]
fn a_template_reads_each_kind_of_its_parts() {
    let [x, y] = [(0, "x"), (1, "y")].map(|(number, name)| local(number, name, 0));
    let read_x = |at: &str| format!("#[local-node :at (0 1 {at}) :local {x}]");
    assert_eq!(
        read("(let ((x 1) (y ())) `(a ,x ,@y [,x] #{,x} {:k ,x} `(b ,,x)))"),
        format!(
            "#[let-node :at (0 1 1) :bindings (#[binding :at (0 1 7) :target {x} :value {}] \
             #[binding :at (0 1 13) :target {y} :value {}]) :body (#[template-node :at (0 1 21) \
             :template #[list-template :parts (#[constant-template :value user:a] #[unquote-template :form {}] \
             #[splice-template :form #[local-node :at (0 1 22) :local {y}]] \
             #[vector-template :parts (#[unquote-template :form {}])] #[set-template :parts (#[unquote-template \
             :form {}])] #[table-template :keys (:k) :values (#[unquote-template :form {}])] #[list-template \
             :parts (#[constant-template :value backquote] #[list-template :parts (#[constant-template :value user:b] \
             #[marker-template :template #[unquote-template :form {}] :splice false]) :shorthand false]) \
             :shorthand true]) :shorthand false]])]",
            constant("7", "1"),
            constant("13", "()"),
            read_x("22"),
            read_x("32"),
            read_x("37"),
            read_x("43"),
            read_x("52")
        )
    );
}

#[test]
fn a_table_and_a_path_read_with_their_keys_and_places() {
    let x = local(0, "x", 0);
    assert_eq!(
        read("(let ((x 1)) {:a x})"),
        format!(
            "#[let-node :at (0 1 1) :bindings (#[binding :at (0 1 7) :target {x} :value {}]) \
             :body (#[table-node :at (0 1 14) :keys (:a) :values (#[local-node :at (0 1 14) :local {x}])])]",
            constant("7", "1")
        )
    );
    let t = local(0, "t", 0);
    assert_eq!(
        read("(let ((t {})) (get t 'a 'b))"),
        format!(
            "#[let-node :at (0 1 1) :bindings (#[binding :at (0 1 7) :target {t} :value {}]) \
             :body (#[path-node :at (0 1 15) :base #[local-node :at (0 1 15) :local {t}] :key {} \
             :place (0 1 15) :rest ((user:b (0 1 15)))])]",
            constant("10", "{}"),
            constant("22", "user:a")
        )
    );
}

#[test]
fn a_record_reads_as_its_maker_with_its_fields_parts_and_missing_values_and_a_known_call_of_it_as_a_make() {
    let [rgb, r, g, n, m] = [(0, "rgb"), (1, "r"), (2, "g"), (3, "n"), (4, "m")].map(|(at, name)| local(at, name, 1));
    let nth = |index: &str| {
        format!(
            "#[call-node :at (0 1 15) :callee #[builtin-callee :name nth :spreads false] \
             :arguments (#[local-node :at (0 1 15) :local {rgb}] {})]",
            constant("15", index)
        )
    };
    let read_of = |local: &str| format!("#[local-node :at (0 1 1) :local {local}]");
    assert_eq!(
        read("(record color (rgb (vector :uint8 r g)) (n :default 1) m)"),
        format!(
            "#[fn-node :at (0 1 1) :name user:color :lambda #[lambda :at (0 1 1) :name user:color :id 1 \
             :group false :maker true :written (:rgb user:rgb :n 1 :m user:m) :parameters #[parameters \
             :required () :rest false :keys (#[key :keyword :rgb :local {rgb} :default {} :parts #[parts \
             :item :uint8 :names (r g) :defaulted true :assignments (#[assignment :local {r} :value {}] \
             #[assignment :local {g} :value {}])]] #[key :keyword :n :local {n} :default {} :parts false] \
             #[key :keyword :m :local {m} :default #[missing-node :at (0 1 1) :keyword :m] :parts false])] \
             :block false :body (#[record-node :at (0 1 1) :type user:color :fields ({} {} {})]) :result false]]",
            constant("20", "[0 0]"),
            nth("0"),
            nth("1"),
            constant("41", "1"),
            read_of(&rgb),
            read_of(&n),
            read_of(&m)
        )
    );
    let mut interpreter = interpreter();
    shown(interpreter.load("(record point x y)"));
    assert_eq!(
        read_in(&mut interpreter, "(point :x 1 :y 2)"),
        format!(
            "#[make-node :at (0 1 1) :name user:point :keywords (:x :y) :values ({} {})]",
            constant("1", "1"),
            constant("1", "2")
        )
    );
}

#[test]
fn a_sticker_reads_around_the_form_it_marks() {
    let mut interpreter = interpreter();
    let node = analyzed(&mut interpreter, "(list 1)", Some(7));
    let read = interpreter.read_analysis(&node);
    assert_eq!(
        shown_in_compiler(&interpreter, read),
        format!(
            "#[sticker-node :at (0 1 1) :sticker 7 :form #[call-node :at (0 1 1) \
             :callee #[builtin-callee :name list :spreads false] :arguments ({})]]",
            constant("1", "1")
        )
    );
}

#[test]
fn the_compiler_reads_every_kind_of_node_pattern_callee_and_template_the_analyzer_hands_over() {
    let mut interpreter = interpreter();
    read_in(&mut interpreter, "1");
    let handed = [Kind::TAGS, Target::TAGS, Callee::TAGS, Template::TAGS];
    for (readers, handed) in
        ["node-readers", "target-readers", "callee-readers", "template-readers"].into_iter().zip(handed)
    {
        let named = interpreter.symbols.intern(home(COMPILER), readers);
        let pairs = interpreter.given(interpreter.constant(&named).unwrap()).pairs().unwrap();
        let mut read: Vec<String> = pairs.iter().map(|(kind, _)| kind.as_keyword().unwrap().to_owned()).collect();
        read.sort_unstable();
        let mut handed = handed.to_vec();
        handed.sort_unstable();
        assert_eq!(read, handed, "{readers}");
    }
}

#[test]
fn each_local_block_and_group_is_one_numbered_record_every_use_of_it_shares() {
    let mut interpreter = interpreter();
    let node = analyzed(&mut interpreter, SHARED, None);
    let mut found = HashMap::default();
    walk(&interpreter.read_analysis(&node).unwrap(), &mut found);
    let mut numbered: Vec<(String, i64)> = found.into_keys().collect();
    numbered.sort();
    let numbered: Vec<(&str, i64)> = numbered.iter().map(|(kind, number)| (kind.as_str(), *number)).collect();
    assert_eq!(numbered, [("group", 0), ("local", 0), ("local", 1), ("named-block", 0), ("named-block", 1)]);
}

#[test]
fn no_script_requires_or_enters_the_compiler_and_its_functions_are_read_at_their_first_use() {
    let mut interpreter = interpreter();
    let held =
        |interpreter: &Interpreter| interpreter.unread.keys().filter(|name| name.module() == modules::COMPILER).count();
    assert_eq!(held(&interpreter), 0);
    assert_eq!(shown(interpreter.load("(require (ashly compiler))")), "1:1: no module ashly/compiler");
    read_in(&mut interpreter, "1");
    let functions = core_text(modules::COMPILER).unwrap().lines().filter(|line| line.starts_with("(fn ")).count();
    assert!((1..functions).contains(&held(&interpreter)), "{} of {functions}", held(&interpreter));
    assert_eq!(shown(interpreter.load("(require (ashly compiler))")), "1:1: no module ashly/compiler");
    let entered = interpreter.switch_module(modules::COMPILER).unwrap_err();
    assert_eq!(entered.message(), "reserved name: ashly/compiler");
    let named = interpreter.symbol(Some(modules::COMPILER), "read-analysis").unwrap_err();
    assert_eq!(named.message(), "not loaded: ashly/compiler");
}

#[test]
fn the_compilers_run_lists_profiles_and_counts_nothing_of_its_own() {
    let mut interpreter = interpreter();
    let listed = Rc::new(RefCell::new(String::new()));
    let into = Rc::clone(&listed);
    interpreter.disassemble(move |listing| into.borrow_mut().push_str(listing));
    let node = analyzed(&mut interpreter, SHARED, None);
    interpreter.set_profiling(true);
    let counts = made::counts();
    interpreter.read_analysis(&node).unwrap();
    assert_eq!(made::counts(), counts);
    interpreter.set_profiling(false);
    assert!(interpreter.profile_report().functions.is_empty());
    assert!(listed.borrow().is_empty(), "{}", listed.borrow());
}

#[test]
fn a_stop_ends_the_compilers_run_where_its_form_stands_and_opens_no_debugger() {
    let mut interpreter = interpreter();
    let opened = Rc::new(Cell::new(false));
    let debugged = Rc::clone(&opened);
    interpreter.debug(move |_, _| {
        debugged.set(true);
        Restart::Abort
    });
    let node = analyzed(&mut interpreter, "\n  (list (list 1))", None);
    interpreter.stop_flag().store(true, Ordering::Relaxed);
    let read = interpreter.read_analysis(&node);
    assert_eq!(shown_in_compiler(&interpreter, read), "2:3: stopped");
    assert!(!opened.get());
    assert_eq!(shown(interpreter.load("(list 2)")), "(2)");
}

const CHECKER: &str = include_str!("files/ssa.ash");
const LOOP: &str = "(let ((y 0) (z 1)) (while (< y 10) (set y (+ y 1))) (if (= y 3) (g (fn () z)) y))";
const BREAKING: &str = "(fn instruction-put (ssa block index key value)
  (let ((instructions (get ssa :blocks block :instructions)))
    (put ssa :blocks block :instructions (put-nth instructions index (put (nth instructions index) key value)))))";

pub(super) fn checking() -> Interpreter {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load(CHECKER)), "nested");
    interpreter
}

pub(super) fn called(interpreter: &mut Interpreter, name: &str, arguments: &[&Value]) -> Result<Value, crate::Error> {
    let name = interpreter.symbols.intern(home(ANONYMOUS), name);
    let function = interpreter.function(&name).unwrap();
    interpreter.expand_with(&function, arguments, Position::start(ANONYMOUS))
}

fn checked(interpreter: &mut Interpreter, node: &Node) -> Value {
    let ssa = interpreter.ssa_form(node).unwrap();
    if let Err(error) = called(interpreter, "check-ssa", &[&ssa]) {
        panic!("{error}\n{}", text_of(interpreter, &ssa));
    }
    ssa
}

pub(super) fn text_of(interpreter: &mut Interpreter, function: &Value) -> String {
    called(interpreter, "ssa-text", &[function]).unwrap().as_text().unwrap().to_owned()
}

fn ssa(text: &str, path: &[i64]) -> String {
    let mut interpreter = checking();
    let node = analyzed(&mut interpreter, text, None);
    let mut function = checked(&mut interpreter, &node);
    for &index in path {
        function = called(&mut interpreter, "nested", &[&function, &Value::Integer(index)]).unwrap();
    }
    text_of(&mut interpreter, &function)
}

#[test]
fn a_variable_set_on_one_path_meets_in_a_phi_where_the_paths_join_and_one_left_alone_in_none() {
    assert_eq!(
        ssa("(fn f (x y) (if x (set y 1) ()) (list x y))", &[0]),
        "b0: v0 = argument 0; v1 = argument 1; branch v0 b2 b3
b1 (b2 b3): v5 = phi v2 v1; v6 = call v0 v5 list; return v6
b2 (b0): v2 = constant 1; jump b1
b3 (b0): v3 = constant (); jump b1"
    );
}

#[test]
fn a_variable_a_loop_changes_meets_in_a_phi_at_its_head_and_one_it_reads_in_none() {
    assert_eq!(
        ssa("(fn f (n) (let ((i 0)) (while (< i n) (set i (+ i 1))) i))", &[0]),
        "b0: v0 = argument 0; v1 = constant 0; jump b1
b1 (b0 b2): v2 = phi v1 v6; v4 = call v2 v0 <; branch v4 b2 b3
b2 (b1): v5 = constant 1; v6 = call v2 v5 +; jump b1
b3 (b1): return v2"
    );
}

#[test]
fn a_local_set_inside_a_try_and_read_after_it_stays_in_a_frame_slot() {
    assert_eq!(
        ssa("(fn f (x) (let ((n 0)) (try (begin (set n 1) (g x)) (fn (e k) 2)) n))", &[0]),
        "b0: v0 = argument 0; v1 = constant 0; v2 = set-slot v1 n; v3 = closure; try v3 b1 b2
b1 (b0): v4 = constant 1; v5 = set-slot v4 n; v6 = call v0 g; v7 = uncatch; jump b3
b2 (b0): v8 = caught; v9 = caught; v10 = call v3 v8 v9 call; jump b3
b3 (b1 b2): v11 = get-slot n; return v11"
    );
    assert_eq!(
        ssa("(fn f (x) (let ((n 0)) (try (begin (set n 1) (g x)) (fn (e k) 2)) x))", &[0]),
        "b0: v0 = argument 0; v1 = constant 0; v2 = closure; try v2 b1 b2
b1 (b0): v3 = constant 1; v4 = call v0 g; v5 = uncatch; jump b3
b2 (b0): v6 = caught; v7 = caught; v8 = call v2 v6 v7 call; jump b3
b3 (b1 b2): return v0"
    );
    assert_eq!(
        ssa("(fn f (x) (let ((n 0)) (while x (try (begin (g n) (set n 1)) (fn (e k) 2))) x))", &[0]),
        "b0: v0 = argument 0; v1 = constant 0; v2 = set-slot v1 n; jump b1
b1 (b0 b6): branch v0 b2 b3
b2 (b1): v4 = closure; try v4 b4 b5
b3 (b1): return v0
b4 (b2): v5 = get-slot n; v6 = call v5 g; v7 = constant 1; v8 = set-slot v7 n; v9 = uncatch; jump b6
b5 (b2): v10 = caught; v11 = caught; v12 = call v4 v10 v11 call; jump b6
b6 (b4 b5): jump b1"
    );
    assert_eq!(
        ssa("(fn f (x) (while x (let ((n 0)) (try (begin (g n) (set n 1)) (fn (e k) 2)))) x)", &[0]),
        "b0: v0 = argument 0; jump b1
b1 (b0 b6): branch v0 b2 b3
b2 (b1): v2 = constant 0; v3 = closure; try v3 b4 b5
b3 (b1): return v0
b4 (b2): v4 = call v2 g; v5 = constant 1; v6 = uncatch; jump b6
b5 (b2): v7 = caught; v8 = caught; v9 = call v3 v7 v8 call; jump b6
b6 (b4 b5): jump b1"
    );
}

#[test]
fn a_local_set_inside_a_block_a_closure_returns_from_and_read_after_it_stays_in_a_frame_slot() {
    let text = "(fn f (x) (let ((n 0)) (block b (set n 1) (map (fn (y) (return b y)) x)) n))";
    assert_eq!(
        ssa(text, &[0]),
        "b0: v0 = argument 0; v1 = constant 0; v2 = set-slot v1 n; v3 = tag; catch v3 b1 b2
b1 (b0): v4 = constant 1; v5 = set-slot v4 n; v6 = closure v3; v7 = call v6 v0 map; jump b3
b2 (b0): v9 = thrown; jump b4
b3 (b1): v8 = uncatch; jump b4
b4 (b3 b2): v10 = get-slot n; return v10"
    );
    assert_eq!(ssa(text, &[0, 0]), "b0: v0 = argument 0; v1 = captured 0; throw v1 v0");
}

#[test]
fn a_return_leaving_a_deferring_body_throws_to_its_block() {
    assert_eq!(
        ssa("(fn f (x) (block b (defer (print 1)) (return b x)) 2)", &[0]),
        "b0: v0 = argument 0; v1 = tag; catch v1 b1 b2
b1 (b0): v2 = enter-region; v3 = closure; v4 = defer v3; throw v1 v0
b2 (b0): v5 = thrown; jump b3
b3 (b2): v6 = constant 2; return v6"
    );
}

#[test]
fn a_captured_local_lives_in_a_cell_its_group_is_handed_and_a_member_reaches_its_own_group() {
    let text = "(fn f (x) (let ((y 1)) (flet ((g (z) (+ y (h z))) (h (w) (g w))) (set y 2) (g x))))";
    assert_eq!(
        ssa(text, &[0]),
        "b0: v0 = argument 0; v1 = constant 1; v2 = make-cell v1; v3 = group v2; v4 = constant 2; \
         v5 = set-cell v2 v4; v6 = call v3 v0 local tail; return v6"
    );
    assert_eq!(
        ssa(text, &[0, 0]),
        "b0: v0 = argument 0; v1 = captured 0; v2 = get-cell v1; v3 = own-group; v4 = call v3 v0 local; \
         v5 = call v2 v4 +; return v5"
    );
    assert_eq!(ssa(text, &[0, 1]), "b0: v0 = argument 0; v1 = own-group; v2 = call v1 v0 local tail; return v2");
}

#[test]
fn a_call_in_tail_position_is_a_tail_call_and_every_other_way_out_checks_a_declared_result_once() {
    assert_eq!(
        ssa("(fn f (x) (declare :result :int) (if x (return f 1) (g x)))", &[0]),
        "b0: v0 = argument 0; branch v0 b1 b2
b1 (b0): v1 = constant 1; v2 = check-result v1; return v2
b2 (b0): v3 = call v0 g tail; return v3"
    );
    assert_eq!(
        ssa("(fn f (x) (declare :result :int) (try (return f (g x)) (fn (e k) 2)) 3)", &[0]),
        "b0: v0 = argument 0; v1 = closure; try v1 b1 b2
b1 (b0): v2 = call v0 g; v3 = uncatch; v4 = check-result v2; return v4
b2 (b0): v5 = caught; v6 = caught; v7 = call v1 v5 v6 call; jump b3
b3 (b2): v8 = constant 3; v9 = check-result v8; return v9"
    );
    assert_eq!(
        ssa("(fn f (x) (declare :result :int) (map (fn (y) (return f y)) x) (if x (return f 2) 3))", &[0]),
        "b0: v0 = argument 0; v1 = tag; catch v1 b1 b2
b1 (b0): v2 = closure v1; v3 = call v2 v0 map; branch v0 b6 b7
b2 (b0): v9 = thrown; return v9
b3 (b5): v8 = uncatch; jump b4
b4 (b3): v10 = check-result v7; return v10
b5 (b7): jump b3
b6 (b1): v4 = constant 2; v5 = uncatch; v6 = check-result v4; return v6
b7 (b1): v7 = constant 3; jump b5"
    );
}

#[test]
fn a_sticker_records_the_value_of_its_form_and_is_left_when_a_return_leaves_the_form() {
    let mut interpreter = checking();
    let mut stuck_text = |text: &str| {
        let node = stuck(&mut interpreter, text, Some((7, 1)));
        let ssa = checked(&mut interpreter, &node);
        text_of(&mut interpreter, &ssa)
    };
    assert_eq!(
        stuck_text("(list 1 (list 2))"),
        "b0: v0 = constant 1; v1 = reach; v2 = constant 2; v3 = call v2 list; v4 = stick v3; v5 = call v0 v3 list; \
         return v5"
    );
    assert_eq!(
        stuck_text("(block b (list (return b 1)))"),
        "b0: v0 = reach; v1 = constant 1; v2 = unstick; jump b1
b1 (b0): return v1"
    );
}

#[test]
fn every_kind_of_node_builds_into_ssa_the_checker_passes() {
    let mut interpreter = checking();
    assert_eq!(shown(interpreter.load("(record point x y)")), "point");
    let mut read = String::new();
    for (text, sticker) in [
        (
            "(fn f (x) (let ((y x)) (set y 2) (begin (if y (case y (1 'a) ((2 3) 'b)) (for (z y) z)))) (while x (g)) \
             (flet ((h () 1)) (fn h)) (block b (return b 1)) (try 1 (fn (e k) 2)) (defer 3) \
             (list (g x...) `(a ,x) {:a x} (get x 'a 'b) (fn (w) w) (point :x 1 :y 2)))",
            None,
        ),
        ("(macro m (x) x)", None),
        ("(method m ([a :int] b) a)", None),
        ("(const k 1)", None),
        ("(record color (rgb (vector :uint8 r g)) (n :default 1) m)", None),
        ("(list 1 (list 2))", Some((7, 1))),
    ] {
        let node = stuck(&mut interpreter, text, sticker);
        let analysis = interpreter.read_analysis(&node);
        read.push_str(&shown_in_compiler(&interpreter, analysis));
        checked(&mut interpreter, &node);
    }
    for kind in Kind::TAGS {
        assert!(read.contains(&format!("#[{kind}-node ")), "{kind}");
    }
}

#[test]
fn the_checker_fails_each_rule_it_checks_when_that_rule_is_broken() {
    let mut interpreter = checking();
    shown(interpreter.load(BREAKING));
    let node = analyzed(&mut interpreter, LOOP, None);
    let ssa = checked(&mut interpreter, &node);
    assert_eq!(
        text_of(&mut interpreter, &ssa),
        "b0: v0 = constant 0; v1 = constant 1; v2 = make-cell v1; jump b1
b1 (b0 b2): v3 = phi v0 v7; v4 = constant 10; v5 = call v3 v4 <; branch v5 b2 b3
b2 (b1): v6 = constant 1; v7 = call v3 v6 +; jump b1
b3 (b1): v8 = constant 3; v9 = call v3 v8 =; branch v9 b4 b5
b4 (b3): v10 = closure v2; v11 = call v10 g tail; return v11
b5 (b3): return v3"
    );
    for (breaking, rule) in [
        ("(put ssa :blocks 3 :number 9)", "edges: block 3 is numbered 9"),
        ("(put ssa :blocks 0 :successors '(7))", "edges: b0 goes to 7"),
        ("(put ssa :blocks 2 :predecessors ())", "edges: b2 lists (), entered from (1)"),
        (
            "(put (put (put ssa :blocks 0 :predecessors '(5)) :blocks 5 :successors '(0)) :blocks 5 :exit :op :jump)",
            "reached: the entry has a predecessor",
        ),
        (
            "(put ssa :blocks (append (get ssa :blocks) (with (get ssa :blocks 5) {:number 6 :predecessors ()})))",
            "reached: b6 is not reached",
        ),
        (
            "(put ssa :blocks 1 :phis (list (put (first (get ssa :blocks 1 :phis)) :op :constant)))",
            "ops: :constant among the phis",
        ),
        ("(instruction-put ssa 0 0 :op :retain)", "ops: :retain is no instruction"),
        ("(instruction-put ssa 0 2 :operands ())", "ops: :make-cell takes 1 operands, given 0"),
        ("(instruction-put ssa 4 0 :operands ())", "ops: :closure takes 1 operands, given 0"),
        (
            "(instruction-put ssa 4 0 :data (instruction-put (get (first (get ssa :blocks 4 :instructions)) :data) 0 0 :data 3))",
            "ops: capture 3 of 1",
        ),
        ("(put ssa :blocks 5 :exit :op :goto)", "ops: :goto ends no block"),
        ("(put ssa :blocks 2 :exit :op :branch)", "ops: :branch in b2 has the wrong operands or successors"),
        ("(instruction-put ssa 0 0 :number false)", "assigned once: false is no value"),
        ("(instruction-put ssa 2 0 :number 0)", "assigned once: v0 is assigned twice"),
        ("(put ssa :blocks 5 :exit :number 99)", "assigned once: an exit assigns a value"),
        (
            "(put ssa :blocks 1 :phis (list (put (first (get ssa :blocks 1 :phis)) :operands '(0))))",
            "phi operands: v3 has 1 operands for 2 predecessors",
        ),
        (
            "(put ssa :blocks 1 :phis (list (put (first (get ssa :blocks 1 :phis)) :operands '(0 3))))",
            "trivial phi: v3 is (0 3)",
        ),
        ("(instruction-put ssa 2 1 :operands '(99 6))", "defined: v99 is used in b2 and assigned nowhere"),
        (
            "(put ssa :blocks 5 :exit :operands '(7))",
            "dominates: v7 is used in b5 where its assignment in b2 does not reach",
        ),
        ("(put ssa :blocks 4 :exit :operands '(3))", "tail call: v11 is no tail call"),
        (
            "(instruction-put ssa 4 0 :data (put (get (first (get ssa :blocks 4 :instructions)) :data) :blocks 0 :exit :operands '(9)))",
            "defined: v9 is used in b0 and assigned nowhere",
        ),
    ] {
        shown(interpreter.load(&format!("(fn breaking (ssa) {breaking})")));
        let broken = called(&mut interpreter, "breaking", &[&ssa]).unwrap();
        let error = called(&mut interpreter, "check-ssa", &[&broken]).unwrap_err();
        assert_eq!(error.message(), rule, "{breaking}");
    }
}

#[test]
fn a_read_reaches_its_definition_across_any_number_of_joins() {
    let mut interpreter = checking();
    let long = format!("(fn f (x y) {}y)", "(if x 1 2) ".repeat(20_000));
    let node = analyzed(&mut interpreter, &long, None);
    let ssa = interpreter.ssa_form(&node).unwrap();
    let function = called(&mut interpreter, "nested", &[&ssa, &Value::Integer(0)]).unwrap();
    let text = text_of(&mut interpreter, &function);
    assert_eq!((text.matches("branch v0").count(), text.matches("phi").count()), (20_000, 0));
    let returns: Vec<&str> = text.lines().filter(|line| line.contains("return")).collect();
    assert!(matches!(returns.as_slice(), [line] if line.ends_with("return v1")), "{returns:?}");
}

#[test]
fn the_compilers_run_builds_the_deepest_analysis_into_ssa() {
    let deep = "(list ".repeat(1_000) + "1" + &")".repeat(1_000);
    assert_eq!(ssa(&deep, &[]).matches(" list").count(), 1_000);
}

pub(super) fn every_module(interpreter: &mut Interpreter) -> Vec<&'static str> {
    let standard: Vec<&str> = BUILTIN_MODULES.into_iter().filter(|module| core_text(module).is_some()).collect();
    let required: Vec<String> =
        standard.iter().map(|module| format!("(require ({}))", module.replace('/', " "))).collect();
    shown(interpreter.load(&required.concat()));
    read_in(interpreter, "1");
    interpreter.ready_all();
    [CORE].into_iter().chain(standard).chain([TLS, modules::COMPILER]).collect()
}

pub(super) fn each_form_of(
    interpreter: &mut Interpreter,
    module: &str,
    mut each: impl FnMut(&mut Interpreter, Position, &Node),
) {
    let source = u32::try_from(interpreter.modules.iter().position(|known| *known.name == *module).unwrap()).unwrap();
    let mut reader = Reader::new(core_text(module).unwrap(), source);
    loop {
        interpreter.begin();
        let Some((at, form)) = ({
            let _viewing = Viewing::new(Some(interpreter.view(source)));
            reader.form(&mut interpreter.symbols, &interpreter.modules).unwrap()
        }) else {
            break;
        };
        if let Value::Cons(cell) = &form
            && let Value::Symbol(head) = &cell.first
            && ["require", "export", "shadow"].contains(&head.name())
        {
            continue;
        }
        let node = Analyzer::new(interpreter, source, 0).analysis(&form, at).unwrap();
        each(interpreter, at, &node);
    }
}

#[test]
fn every_function_of_core_and_the_standard_modules_builds_into_ssa_the_checker_passes() {
    let mut interpreter = checking();
    for module in every_module(&mut interpreter) {
        let mut built = 0;
        each_form_of(&mut interpreter, module, |interpreter, at, node| {
            if let Err(error) = interpreter.ssa_form(node).and_then(|ssa| called(interpreter, "check-ssa", &[&ssa])) {
                panic!("{module} at {at}: {error}");
            }
            built += 1;
        });
        assert!(built > 0, "{module}");
    }
}
