use std::cell::{Cell, RefCell};
use std::iter;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use super::{interpreter, shown};
use crate::analyzer::{Analyzer, Callee, Kind, Node, Target, Template};
use crate::error::{ANONYMOUS, COMPILER, home};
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

fn analyzed(interpreter: &mut Interpreter, text: &str, sticker: Option<usize>) -> Box<Node> {
    interpreter.begin();
    let (at, form) = {
        let _viewing = Viewing::new(Some(interpreter.view(ANONYMOUS)));
        Reader::new(text, ANONYMOUS).form(&mut interpreter.symbols, &interpreter.modules).unwrap().unwrap()
    };
    if let Some(sticker) = sticker {
        let mut sticking = Box::<Sticking>::default();
        sticking.find(iter::once(Found::Shared(shared(&form).unwrap(), sticker)), &form);
        interpreter.sticking = Some(sticking);
    }
    Analyzer::new(interpreter, ANONYMOUS, 0).analysis(&form, at).unwrap()
}

fn shown_in_compiler(interpreter: &Interpreter, read: Result<Value, crate::Error>) -> String {
    let _viewing = Viewing::new(Some(interpreter.view(COMPILER)));
    read.map_or_else(|error| error.to_string(), |value| value.to_string())
}

fn read_in(interpreter: &mut Interpreter, text: &str) -> String {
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
fn the_compiler_reads_every_function_of_core_and_the_standard_modules() {
    let mut interpreter = interpreter();
    let standard: Vec<&str> = BUILTIN_MODULES.into_iter().filter(|module| core_text(module).is_some()).collect();
    let required: Vec<String> =
        standard.iter().map(|module| format!("(require ({}))", module.replace('/', " "))).collect();
    shown(interpreter.load(&required.concat()));
    read_in(&mut interpreter, "1");
    interpreter.ready_all();
    for module in [CORE].into_iter().chain(standard).chain([TLS, modules::COMPILER]) {
        let source =
            u32::try_from(interpreter.modules.iter().position(|known| *known.name == *module).unwrap()).unwrap();
        let mut reader = Reader::new(core_text(module).unwrap(), source);
        let mut read = 0;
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
            let node = Analyzer::new(&mut interpreter, source, 0).analysis(&form, at).unwrap();
            if let Err(error) = interpreter.read_analysis(&node) {
                panic!("{module} at {at}: {error}");
            }
            read += 1;
        }
        assert!(read > 0, "{module}");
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
fn the_compilers_run_reads_the_deepest_analysis_whatever_the_hosts_depth_limit() {
    let deep = "(list ".repeat(1_000) + "1" + &")".repeat(1_000);
    let read = read(&deep);
    assert_eq!(read.matches("#[call-node").count(), 1_000, "{}", &read[..read.len().min(200)]);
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
