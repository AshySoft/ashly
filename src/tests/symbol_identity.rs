use super::{interpreter, shown};
use crate::{HostValue, Interpreter};

const A: &str = r#"
(export x x-symbol tag late tagged plus key echo same? same-pair? pair quoted m outer defm table-of lookup x? map?)
(const x 1)
(const tagged 'k)
(fn x-symbol () 'x)
(fn tag () 'k)
(fn late () 'z)
(fn plus () '+)
(fn key () :k)
(fn echo (value) value)
(fn same? (value) (= value 'k))
(fn same-pair? (one other) (= one other))
(fn pair () (list 'k (symbol "k")))
(fn quoted () (let ((s 'k)) `(k ,s ,@(list 'k) (k ,'k))))
(macro m (form) `(list 'k ',form))
(macro inner (form) `(list 'k ',form))
(macro outer (form) `(inner ,form))
(macro defm (name) `(macro ,name (y) `(list 'k ',y)))
(fn table-of (key) (table 'k 1 key 2))
(fn lookup (holder) (list (if (has-key? holder 'k) (get holder 'k) ()) (has-key? holder 'k)))
(fn x? (value) (= value 'x))
(fn map? (value) (= value 'map))
"#;

const B: &str = "(export tag early) (fn tag () 'k) (fn early () 'a)";

const SHADOWS: &str =
    "(shadow (length) :as base) (export length self) (fn length (x) (base:length x)) (fn self () 'length)";

const A_MODULE: Option<&str> = Some("pkg/a");

fn modules() -> Interpreter {
    let mut interpreter = interpreter();
    for (path, text) in [("a", A), ("b", B), ("s", SHADOWS)] {
        interpreter.register(path, text).expect("the module is registered");
    }
    interpreter
}

fn run(text: &str) -> String {
    shown(modules().load(&format!("(require (pkg a)) (require (pkg b)) (require (pkg s)) {text}")))
}

fn host() -> Interpreter {
    let mut interpreter = modules();
    interpreter.load("(require (pkg a)) (fn user-same? (value) (= value 'k))").expect("the user's text loads");
    interpreter
}

fn called(interpreter: &mut Interpreter, module: Option<&str>, name: &str, arguments: &[HostValue]) -> String {
    shown(interpreter.call(module, name, arguments))
}

#[test]
fn a_symbol_read_in_its_module_is_the_one_written_in_full_elsewhere() {
    assert_eq!(run("(list (= (a:x-symbol) 'a:x) (= 'a:x 'a:x) (= (a:x-symbol) 'x))"), "(true true false)");
}

#[test]
fn a_module_named_twice_reaches_the_same_symbols_by_either_name() {
    let text = "(require (pkg a)) (require (pkg a) :as aa) (list (= 'a:x 'aa:x) (= (aa:tag) (a:tag)))";
    assert_eq!(shown(modules().load(text)), "(true true)");
}

#[test]
fn one_name_read_in_two_modules_is_two_symbols() {
    assert_eq!(
        run("(list (= (a:tag) (a:tag)) (= (a:tag) (b:tag)) (= (a:tag) 'k) (= (b:tag) 'k) (= a:tagged (a:tag)))"),
        "(true false false false true)"
    );
}

#[test]
fn a_name_core_exports_is_one_symbol_in_every_module() {
    assert_eq!(run("(list (= (a:plus) '+) (= (a:plus) (symbol \"+\")) (a:map? 'map))"), "(true true true)");
}

#[test]
fn a_keyword_is_one_symbol_in_every_module() {
    assert_eq!(run("(list (= (a:key) :k) (= (a:echo :k) :k) (= (a:key) (a:tag)))"), "(true true false)");
}

#[test]
fn a_gensym_is_equal_only_to_itself_wherever_it_goes() {
    let text = "(let ((g (gensym)) (h (gensym))) (list (= g g) (= g h) (= (a:echo g) g) (a:same-pair? g g) (= (first (list g)) g)))";
    assert_eq!(run(text), "(true false true true true)");
}

#[test]
fn symbol_reads_a_name_in_the_module_its_call_is_compiled_in() {
    let text = r#"(let ((p (a:pair)))
                    (list (= (first p) (nth p 1)) (= (first p) (a:tag)) (= (symbol "k") 'k) (= (symbol "k") (a:tag))
                          (= (symbol (a:tag)) 'k) (= (symbol (a:tag)) (a:tag)) (= (symbol "map") 'map)))"#;
    assert_eq!(run(text), "(true true true false true false true)");
}

#[test]
fn quoting_backquoting_and_splicing_keep_a_symbol_whole() {
    assert_eq!(
        run("(let ((q (a:quoted))) (list (length (flatten q)) (every? (fn (s) (= s (a:tag))) (flatten q))))"),
        "(5 true)"
    );
    assert_eq!(run("(let ((s 'k)) (every? (fn (each) (= each 'k)) (flatten `(k ,s ,@(list s) (k ,'k)))))"), "true");
}

#[test]
fn a_macro_passes_on_its_own_symbols_and_the_callers_alike() {
    let text = "(let ((r (a:m k))) (list (= (first r) (a:tag)) (= (nth r 1) 'k) (= (first r) (nth r 1))))";
    assert_eq!(run(text), "(true true false)");
}

#[test]
fn a_macro_expanding_to_a_private_macro_of_its_module_passes_symbols_on() {
    assert_eq!(run("(let ((r (a:outer k))) (list (= (first r) (a:tag)) (= (nth r 1) 'k)))"), "(true true)");
}

#[test]
fn a_macro_a_macro_defines_keeps_the_symbols_its_template_was_read_with() {
    let text = "(a:defm mine) (let ((r (mine k))) (list (= (first r) (a:tag)) (= (nth r 1) 'k)))";
    assert_eq!(run(text), "(true true)");
}

#[test]
fn expand_and_expand_all_give_the_very_symbols_of_the_expansion() {
    let checks = "(list (= (first e) 'list) (= (nth (nth e 1) 1) (a:tag)) (= (nth (nth e 2) 1) 'k) (= (first (nth e 1)) 'quote))";
    assert_eq!(run(&format!("(let ((e (expand '(a:m k)))) {checks})")), "(true true true true)");
    assert_eq!(run(&format!("(let ((e (expand-all '(a:outer k)))) {checks})")), "(true true true true)");
}

#[test]
fn a_symbol_kept_in_a_record_closure_stream_or_constant_comes_back_whole() {
    let text = "(record holder value)
                (list (= (get (holder :value (a:tag)) :value) (a:tag))
                      (= (call (let ((s (a:tag))) (fn () s))) (a:tag))
                      (every? (fn (s) (= s (a:tag))) (collect (take (repeat (a:tag)) 3)))
                      (= a:tagged (a:tag)))";
    assert_eq!(run(text), "(true true true true)");
}

#[test]
fn symbols_of_one_name_from_two_modules_are_two_table_keys() {
    let text = "(let ((t (table (a:tag) 1 (b:tag) 2 'k 3)))
                  (list (length (keys t)) (get t (a:tag)) (get t (b:tag)) (get t 'k)
                        (has? (keys t) (a:tag)) (length (distinct (keys t)))))";
    assert_eq!(run(text), "(3 1 2 3 true 3)");
}

#[test]
fn a_table_keyed_by_symbols_finds_each_key_by_its_own_symbol_alone() {
    assert_eq!(
        run("(let ((t (table (a:tag) 1))) (list (has-key? t (a:tag)) (has-key? t 'k) (has-key? t (b:tag))))"),
        "(true false false)"
    );
    assert_eq!(run("(let ((t (a:table-of 'k))) (list (get t (a:tag)) (get t 'k) (a:lookup t)))"), "(1 2 (1 true))");
    assert_eq!(run("(a:lookup (table 'k 5))"), "(() false)");
}

#[test]
fn putting_merging_and_reading_back_a_tables_keys_keeps_each_symbol() {
    let text = "(let ((t (with (put (table (a:tag) 1) (b:tag) 2) (table 'k 3))))
                  (list (get t (a:tag)) (get t (b:tag)) (get t 'k)
                        (every? (fn (p) (= (get t (first p)) (nth p 1))) (pairs t))
                        (every? (fn (key) (has-key? t key)) (keys t))))";
    assert_eq!(run(text), "(1 2 3 true true)");
}

#[test]
fn symbols_sort_by_name_with_modules_breaking_ties_and_keep_their_identity() {
    let text = "(let ((s (sort (list 'k (b:tag) (a:tag))))) (list (= (first s) (a:tag)) (= (nth s 1) (b:tag)) (= (nth s 2) 'k)))";
    assert_eq!(run(text), "(true true true)");
    let text = "(let ((s (sort (list (a:late) (b:early))))) (list (= (first s) (b:early)) (= (nth s 1) (a:late))))";
    assert_eq!(run(text), "(true true)");
    let text =
        "(let ((g (gensym :prefix 'k))) (list (= (first (sort (list 'k1 g))) g) (= (first (sort (list 'b g))) 'b)))";
    assert_eq!(run(text), "(true true)");
}

#[test]
fn a_symbol_passed_through_functions_comes_back_whole() {
    let text = "(let ((xs (list (a:tag) (b:tag))))
                  (list (every? (fn (p) (= (first p) (nth p 1))) (zip xs (map 'identity xs)))
                        (= (first (filter (fn (s) (= s (b:tag))) xs)) (b:tag))
                        (= (reduce (fn (kept s) s) xs ()) (b:tag))
                        (= (call 'identity (a:tag)) (a:tag))
                        (= (a:echo (a:tag)) (a:tag))
                        (= (first (list xs...)) (a:tag))))";
    assert_eq!(run(text), "(true true true true true true)");
}

#[test]
fn case_chooses_by_a_symbols_identity_not_its_name() {
    let text = "(fn which (s) (case s (k 'mine) (+ 'core))) (list (which 'k) (which (a:plus)))";
    assert_eq!(run(text), "(mine core)");
    assert!(run("(fn which (s) (case s (k 'mine))) (which (a:tag))").ends_with("no case for: a:k"));
}

#[test]
fn a_shadowed_name_is_the_modules_own_symbol_and_core_s_stays_apart() {
    assert_eq!(run("(list (= (s:self) 'length) (= (s:self) 's:length) (s:length (list 1 2)))"), "(false true 2)");
}

#[test]
fn a_symbol_the_host_holds_is_the_same_symbol_when_it_comes_back() {
    let mut interpreter = host();
    let mine = interpreter.call(A_MODULE, "tag", &[]).unwrap();
    assert_eq!(called(&mut interpreter, A_MODULE, "same?", std::slice::from_ref(&mine)), "true");
    assert_eq!(called(&mut interpreter, None, "user-same?", &[mine]), "false");
    let users = interpreter.load("'k").unwrap();
    assert_eq!(called(&mut interpreter, None, "user-same?", std::slice::from_ref(&users)), "true");
    assert_eq!(called(&mut interpreter, A_MODULE, "same?", &[users]), "false");
}

#[test]
fn a_gensym_or_keyword_the_host_holds_comes_back_as_itself() {
    let mut interpreter = host();
    let fresh = interpreter.load("(gensym)").unwrap();
    let other = interpreter.load("(gensym)").unwrap();
    let echoed = interpreter.call(A_MODULE, "echo", std::slice::from_ref(&fresh)).unwrap();
    assert_eq!(called(&mut interpreter, A_MODULE, "same-pair?", &[fresh.clone(), echoed]), "true");
    assert_eq!(called(&mut interpreter, A_MODULE, "same-pair?", &[fresh, other]), "false");
    let made = interpreter.keyword("k").unwrap();
    let written = interpreter.call(A_MODULE, "key", &[]).unwrap();
    assert_eq!(called(&mut interpreter, A_MODULE, "same-pair?", &[made, written]), "true");
}

#[test]
fn a_symbol_inside_a_list_or_table_the_host_holds_comes_back_whole() {
    let mut interpreter = host();
    let mine = interpreter.call(A_MODULE, "tag", &[]).unwrap();
    let users = interpreter.load("'k").unwrap();
    let listed = HostValue::list([mine.clone(), users.clone()]).unwrap();
    let first = listed.elements().unwrap().remove(0);
    assert_eq!(called(&mut interpreter, A_MODULE, "same?", &[first]), "true");
    let table = HostValue::table([(mine.clone(), HostValue::from(1)), (users.clone(), HostValue::from(2))]).unwrap();
    assert_eq!(called(&mut interpreter, A_MODULE, "lookup", std::slice::from_ref(&table)), "(1 true)");
    assert_eq!(table.lookup(&mine).unwrap().and_then(|value| value.as_integer()), Some(1));
    assert_eq!(table.lookup(&users).unwrap().and_then(|value| value.as_integer()), Some(2));
    let made = interpreter.call(A_MODULE, "table-of", std::slice::from_ref(&users)).unwrap();
    assert_eq!(made.lookup(&mine).unwrap().and_then(|value| value.as_integer()), Some(1));
    assert_eq!(made.lookup(&users).unwrap().and_then(|value| value.as_integer()), Some(2));
    let keys: Vec<HostValue> = made.pairs().unwrap().into_iter().map(|(key, _)| key).collect();
    let found = keys
        .iter()
        .map(|key| called(&mut interpreter, A_MODULE, "same?", std::slice::from_ref(key)))
        .collect::<Vec<_>>();
    assert_eq!(found, ["true", "false"]);
}

#[test]
fn a_symbol_the_host_makes_by_name_is_the_one_the_reader_gives() {
    let mut interpreter = host();
    let exported = interpreter.symbol(A_MODULE, "x").unwrap();
    assert_eq!(called(&mut interpreter, A_MODULE, "x?", &[exported]), "true");
    assert!(interpreter.symbol(A_MODULE, "k").is_err());
    let users = interpreter.symbol(None, "k").unwrap();
    assert_eq!(called(&mut interpreter, None, "user-same?", std::slice::from_ref(&users)), "true");
    assert_eq!(called(&mut interpreter, A_MODULE, "same?", &[users]), "false");
    let core = interpreter.symbol(None, "map").unwrap();
    assert_eq!(called(&mut interpreter, A_MODULE, "map?", &[core]), "true");
}
