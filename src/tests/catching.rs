use std::sync::atomic::Ordering;
use std::thread;

use super::{DEPTH_LIMIT, in_files, interpreter, load, module, shown};

const BOTH: &str = "(fn (e k) (list e k))";

#[test]
fn try_gives_the_forms_value_when_it_raises_nothing() {
    assert_eq!(load(&format!("(try (+ 1 2) {BOTH})")), "3");
}

#[test]
fn the_handler_gets_the_error_as_a_table_and_its_kind_and_try_gives_what_it_gives() {
    let frames = |place| format!(r#":frames ({{:function "top level" :place "{place}" :tail-called () :times 1}})"#);
    let caught = format!(r#"({{:kind :type :message "not of type :list: 3" :place "1:6" {}}} :type)"#, frames("1:6"));
    assert_eq!(load(&format!("(try (first 3) {BOTH})")), caught);
    let raised = format!(r#"({{:kind :missing :message "no elf" :place "1:6" {}}} :missing)"#, frames("1:6"));
    assert_eq!(load(&format!("(try (error \"no elf\" :kind :missing) {BOTH})")), raised);
}

#[test]
fn an_error_carries_its_data_to_the_handler_right_after_its_message() {
    let raised = "(try (error \"no room\" :kind :missing :data {:room 'cellar :floor 2}) (fn (e k) e))";
    let frames = r#":frames ({:function "top level" :place "1:6" :tail-called () :times 1})"#;
    let table =
        format!(r#"{{:kind :missing :message "no room" :data {{:room cellar :floor 2}} :place "1:6" {frames}}}"#);
    assert_eq!(load(raised), table);
    assert_eq!(load("(try (error \"x\" :data {:f (fn () 7)}) (fn (e k) (call (get e :data :f))))"), "7");
    assert_eq!(load("(error \"no room\" :data {:room 'cellar})"), "1:1: no room");
}

#[test]
fn an_error_without_data_or_with_empty_data_has_none_in_its_table() {
    for raised in ["(first 3)", "(error \"x\")", "(error \"x\" :data {})", "(error \"x\" :kind :value :data {})"] {
        assert_eq!(load(&format!("(try {raised} (fn (e k) (has-key? e :data)))")), "false", "{raised}");
    }
    assert_eq!(load("(try (first 3) (fn (e k) (has-key? e :data :status)))"), "false");
}

#[test]
fn data_that_is_not_a_table_is_a_type_error_at_the_error_call() {
    assert_eq!(load("(list (error \"x\" :data [1]))"), "1:7: not of type :table: [1]");
    assert_eq!(load("(error \"x\" :data '(:a 1))"), "1:1: not of type :table: (:a 1)");
    assert_eq!(load("(record r a) (error \"x\" :data (r :a 1))"), "1:14: not of type :table: #[r :a 1]");
    assert_eq!(load("(try (error \"x\" :data false) (fn (e k) k))"), ":type");
    assert_eq!(load("(error \"x\" :data {:a 1} :data {:b 2})"), "1:1: given twice: :data");
}

#[test]
fn data_goes_with_its_error_through_deferred_forms_and_a_handler_raising_it_again() {
    let deferred = "(try (begin (defer (+ 1 1)) (error \"x\" :data {:n 1})) (fn (e k) (get e :data)))";
    assert_eq!(load(deferred), "{:n 1}");
    let replaced =
        "(try (begin (defer (error \"y\" :data {:n 2})) (error \"x\" :data {:n 1})) (fn (e k) (get e :data)))";
    assert_eq!(load(replaced), "{:n 2}");
    let again = "(try (try (error \"a\" :data {:n 1}) (fn (e k) (error \"b\" :kind k :data (get e :data))))
                      (fn (e k) (list (get e :message) (get e :data))))";
    assert_eq!(load(again), "(\"b\" {:n 1})");
}

#[test]
fn only_the_data_of_the_latest_error_to_leave_a_run_is_kept() {
    let mut interpreter = interpreter();
    let caught = "(let ((n 0)) (while (< n 100) (try (error \"x\" :data {:n n}) (fn (e k) (inc n)))) n)";
    assert_eq!(shown(interpreter.load(caught)), "100");
    assert_eq!(interpreter.carried.borrow().held.len(), 0);
    let replaced = "(try (begin (defer (error \"y\" :data {:n 2})) (error \"x\" :data {:n 1})) (fn (e k) k))";
    assert_eq!(shown(interpreter.load(replaced)), ":error");
    assert_eq!(interpreter.carried.borrow().held.len(), 0);
    let first = interpreter.load("(error \"x\" :data {:n 1})").unwrap_err();
    assert_eq!(shown(interpreter.load("(+ 1 2)")), "3");
    assert_eq!(interpreter.carried.borrow().held.len(), 1);
    assert!(interpreter.error_value(&first).to_string().contains(":data {:n 1}"));
    drop(interpreter.load("(first 3)").unwrap_err());
    assert_eq!(interpreter.carried.borrow().held.len(), 0);
    assert!(!interpreter.error_value(&first).to_string().contains(":data"));
}

#[test]
fn the_error_table_holds_every_frame_waiting_when_it_was_raised() {
    let text =
        "(fn inner (x) (first x))\n(fn outer (x) (list (inner x)))\n(list (try (outer 3) (fn (e k) (get e :frames))))";
    let frame = |function, place| format!(r#"{{:function "{function}" :place "{place}" :tail-called () :times 1}}"#);
    let frames = [frame("inner", "1:15"), frame("outer", "2:21"), frame("top level", "3:12")].join(" ");
    assert_eq!(load(text), format!("(({frames}))"));
}

#[test]
fn a_frames_last_tail_call_and_count_are_in_its_table() {
    let down = "(fn down (n) (if (= n 0) (first n) (list (down (- n 1)))))";
    let text = format!("{down}\n(fn start () (down 3))\n(get (try (start) (fn (e k) e)) :frames)");
    let frames = [
        r#"{:function "down" :place "1:26" :tail-called () :times 1}"#,
        r#"{:function "down" :place "1:42" :tail-called () :times 2}"#,
        r#"{:function "down" :place "1:42" :tail-called "2:14" :times 1}"#,
        r#"{:function "top level" :place "3:11" :tail-called () :times 1}"#,
    ];
    assert_eq!(load(&text), format!("({})", frames.join(" ")));
}

#[test]
fn the_place_names_the_file_and_stands_at_the_call_into_core() {
    let text = "(fn f (e k) (get e :place))\n(try (map 'first '(1)) 'f)";
    assert_eq!(in_files(&shown(module(&mut interpreter(), "lib/a", text))), "\"lib/a.ash:2:6\"");
}

#[test]
fn the_handler_may_be_a_global_function_named_whose_methods_choose_by_kind() {
    let methods = "(method on-error (e [kind (is :value)]) 'value) (method on-error (e kind) 'other)";
    let tries = "(list (try (partition '(1 2) 0) 'on-error) (try (first 3) 'on-error))";
    assert_eq!(load(&format!("{methods} {tries}")), "(value other)");
    assert_eq!(load("(try (first 3) 'list)"), load("(try (first 3) (fn (e k) (list e k)))"));
}

#[test]
fn the_handler_is_evaluated_before_the_form_runs() {
    let text = "(let ((log ())) (try (set log (cons 'form log)) (begin (set log (cons 'handler log)) 'list)) log)";
    assert_eq!(load(text), "(form handler)");
}

#[test]
fn an_error_evaluating_or_running_the_handler_goes_past_its_own_try() {
    assert_eq!(load("(try 1 (first 3))"), "1:8: not of type :list: 3");
    assert_eq!(load("(try (first 1) (fn (e k) (error \"again\")))"), "1:26: again");
    let nested = "(try (try (first 1) (fn (e k) (error \"again\"))) (fn (e k) (get e :message)))";
    assert_eq!(load(nested), "\"again\"");
}

#[test]
fn the_depth_limit_is_caught_with_the_stack_unwound_back_to_the_try() {
    let deep = "(fn deep () (+ 1 (deep)))";
    assert_eq!(load(&format!("{deep} (list (try (deep) (fn (e k) k)) (try (deep) (fn (e k) k)))")), "(:depth :depth)");
}

#[test]
fn the_form_is_not_in_tail_position_so_a_tail_call_in_it_costs_depth() {
    let down = "(fn down (n) (if (= n 0) 'done (try (down (- n 1)) (fn (e k) k))))";
    assert_eq!(load(&format!("{down} (down {})", DEPTH_LIMIT * 3)), ":depth");
}

#[test]
fn a_stop_is_never_caught() {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let stopped = thread::scope(|scope| {
        scope.spawn(move || flag.store(true, Ordering::Relaxed));
        interpreter.load("(while true (try (first 1) (fn (e k) k)))")
    });
    assert!(shown(stopped).ends_with(": stopped"));
}

#[test]
fn an_error_refused_at_load_is_never_caught() {
    assert_eq!(load(&format!("(try (if 1 2) {BOTH})")), "1:6: malformed if");
}

#[test]
fn a_stream_made_inside_the_form_and_asked_outside_it_is_not_caught() {
    let failing = "(stream (fn (end) (error \"late\")))";
    assert_eq!(load(&format!("(next (try {failing} (fn (e k) k)))")), "1:30: late");
    assert_eq!(load(&format!("(try (next {failing}) (fn (e k) (get e :message)))")), "\"late\"");
}

#[test]
fn a_return_from_the_form_to_a_block_outside_leaves_the_try() {
    assert_eq!(
        load("(fn f () (block b (try (return b 1) (fn (e k) 'caught))) (first 3)) (f)"),
        "1:58: not of type :list: 3"
    );
    let closed = "(fn f () (block b (try (call (fn () (return b 1))) (fn (e k) 'caught))) (first 3)) (f)";
    assert_eq!(load(closed), "1:73: not of type :list: 3");
}

#[test]
fn locals_the_form_would_change_keep_their_values_after_an_error() {
    assert_eq!(load("(let ((xs (list 1 2))) (try (set xs (list xs (first 3))) (fn (e k) 0)) xs)"), "(1 2)");
    assert_eq!(load("(let ((xs (list 1 2))) (length xs) (try (begin (first 3) (set xs 5)) (fn (e k) 0)) xs)"), "(1 2)");
}

#[test]
fn lists_being_built_and_keywords_being_bound_are_left_with_the_form() {
    assert_eq!(load("`(a ,(try `(b ,(first 3)) (fn (e k) k)) c)"), "(a :type c)");
    assert_eq!(load("(fn f (:x (first 3)) x) (list (try (f) (fn (e k) k)) (f :x 1))"), "(:type 1)");
}

#[test]
fn try_takes_a_form_and_a_handler() {
    assert_eq!(load("(try 1)"), "1:1: malformed try");
    assert_eq!(load("(try 1 'list 2)"), "1:1: malformed try");
}

#[test]
fn a_handler_that_cannot_take_two_arguments_is_refused_before_the_form_runs() {
    let refused = [
        ("(fn (e) e)", "#[function]"),
        ("(fn (e k extra) e)", "#[function]"),
        ("(fn (e :x 1) e)", "#[function]"),
        ("(stream (fn (end) end))", "#[stream]"),
        ("'first", "first"),
        ("'expand", "expand"),
        ("'split", "split"),
        ("'error", "error"),
        ("'gensym", "gensym"),
    ];
    for (handler, named) in refused {
        let refusal = format!("1:1: not a function of two arguments: {named}");
        assert_eq!(load(&format!("(try (first 1) {handler})")), refusal, "{handler}");
    }
    assert_eq!(load("(fn h (e) e) (try (first 1) 'h)"), "1:14: not a function of two arguments: h");
    assert_eq!(load("(method m (e) e) (try (first 1) 'm)"), "1:18: not a function of two arguments: m");
    assert_eq!(load("(try (try 1 (fn (e) e)) (fn (e k) k))"), ":value");
}

#[test]
fn a_handler_takes_two_arguments_by_its_rest_parameter_or_a_built_ins_counts() {
    assert_eq!(load("(try (first 1) (fn (e rest...) rest))"), "(:type)");
    assert_eq!(load("(try (first 1) (fn (e k :x 1) k))"), ":type");
    assert_eq!(load("(try (first 1) 'has-key?)"), "false");
}

#[test]
fn a_handler_naming_no_function_is_refused_before_the_form_runs() {
    assert_eq!(load("(try (first 1) 'nope)"), "1:1: undefined function: nope");
    assert_eq!(load("(try (first 1) 3)"), "1:1: not of type :fn, :stream or :symbol: 3");
}
