use super::{DEPTH_LIMIT, interpreter};
use crate::{ErrorKind, Interpreter, Value};

#[test]
fn values_made_from_rusts_own_types_are_the_languages() {
    let made = [Value::from(true), Value::from(-7), Value::from("hi"), Value::from(String::from("yo"))];
    assert_eq!(Value::list(&made).to_string(), r#"(true -7 "hi" "yo")"#);
    assert_eq!(format!("{:?}", Value::list(&made)), r#"(true -7 "hi" "yo")"#);
    assert_eq!(made.into_iter().rev().collect::<Value>().to_string(), r#"("yo" "hi" -7 true)"#);
    assert_eq!(Value::try_from(0.5).map(|float| float.to_string()).ok().as_deref(), Some("0.5"));
}

#[test]
fn a_float_that_is_not_finite_is_refused() {
    for float in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let error = Value::try_from(float).unwrap_err();
        assert_eq!((error.kind(), error.message()), (ErrorKind::Arithmetic, format!("float out of range: {float}")));
    }
}

#[test]
fn symbols_and_keywords_are_made_as_symbol_and_keyword_make_them() {
    let mut interpreter = interpreter();
    let role = interpreter.keyword("Role").expect("the keyword is made");
    assert_eq!(role.to_string(), ":role");
    let name = interpreter.symbol("#chat/role?").expect("the symbol is made");
    assert_eq!(name.to_string(), "#chat/role?");
    let unreadable = interpreter.symbol("a b").unwrap_err();
    assert_eq!((unreadable.kind(), unreadable.message()), (ErrorKind::Value, r#"not a name: "a b""#.to_owned()));
    assert!(interpreter.keyword(":role").is_err());
}

#[test]
fn a_table_is_made_from_pairs_as_table_takes_its_arguments() {
    let mut interpreter = interpreter();
    let (role, text) = (interpreter.keyword("role").unwrap(), interpreter.keyword("text").unwrap());
    let pairs = [(role.clone(), Value::from("user")), (text, Value::from("hi")), (role, Value::from("system"))];
    assert_eq!(
        Value::table(pairs).map(|table| table.to_string()).ok().as_deref(),
        Some(r#"{:role "system" :text "hi"}"#)
    );
    let error = Value::table([(Value::list(&[Value::from(1)]), Value::from(2))]).unwrap_err();
    assert_eq!((error.kind(), error.message()), (ErrorKind::Value, "not a key: (1)".to_owned()));
}

#[test]
fn a_host_reads_a_values_string_integer_or_float() {
    let mut interpreter = interpreter();
    let values = interpreter.load(r#"(list "elf" 42 (expt 2 64) 1.5)"#).unwrap().elements().unwrap();
    let read: Vec<_> = values.iter().map(|value| (value.as_str(), value.as_integer(), value.as_float())).collect();
    assert_eq!(read, [(Some("elf"), None, None), (None, Some(42), None), (None, None, None), (None, None, Some(1.5))]);
}

#[test]
fn a_host_reads_a_lists_or_vectors_elements() {
    let mut interpreter = interpreter();
    let elements = |value: Value| value.elements().map(|elements| Value::list(&elements).to_string());
    assert_eq!(elements(interpreter.load("'(1 (2) :x)").unwrap()).as_deref(), Some("(1 (2) :x)"));
    assert_eq!(elements(interpreter.load("()").unwrap()).as_deref(), Some("()"));
    assert_eq!(elements(interpreter.load("[1.0 2.5]").unwrap()).as_deref(), Some("(1.0 2.5)"));
    assert_eq!(elements(interpreter.load(r#""ab""#).unwrap()), None);
}

#[test]
fn a_host_reads_a_tables_value_at_a_key_and_its_pairs() {
    let mut interpreter = interpreter();
    let Value::Table(table) = interpreter.load(r#"{:role "user" 1 2}"#).unwrap() else { panic!("a table") };
    let role = interpreter.keyword("role").unwrap();
    assert_eq!(table.lookup(&role).map(ToString::to_string).as_deref(), Some(r#""user""#));
    assert_eq!(table.lookup(&Value::try_from(1.0).unwrap()).map(ToString::to_string).as_deref(), Some("2"));
    assert!(table.lookup(&Value::from(3)).is_none());
    assert!(table.lookup(&Value::list(&[Value::from(1)])).is_none());
    let pairs: Vec<String> = table.pairs().map(|(key, value)| format!("{key} {value}")).collect();
    assert_eq!(pairs, [r#":role "user""#, "1 2"]);
}

#[test]
fn a_host_reads_a_records_fields() {
    let mut interpreter = interpreter();
    let made = interpreter.load("(record dwarf (name :string) (hp :uint8)) (dwarf :name \"Gimli\" :hp 90)").unwrap();
    let Value::Record(record) = made else { panic!("a record") };
    let fields: Vec<String> = record.fields().map(|(name, value)| format!("{name} {value}")).collect();
    assert_eq!(fields, [r#"name "Gimli""#, "hp 90"]);
}

#[test]
fn public_types_print_for_debugging_as_the_printer_writes_them() {
    let mut interpreter = Interpreter::new("src/tests/files", DEPTH_LIMIT);
    let values = interpreter.load("(load late) (load /math) (list 'x 1.5 ''(a b) (fn () 1) (generator '(1)))").unwrap();
    let elements = values.elements().unwrap();
    let [
        Value::Symbol(symbol),
        Value::Float(float),
        Value::Cons(cell),
        Value::Function(function),
        Value::Function(made),
    ] = elements.as_slice()
    else {
        panic!("a symbol, a float, a list and two functions")
    };
    assert_eq!(
        format!("{symbol:?} {float:?} {cell:?} {function:?} {made:?}"),
        "x 1.5 '(a b) #[function] #[generator in #/generator]"
    );
    let modules = r#"modules: ["user", "/", "/math", "late"]"#;
    assert_eq!(format!("{interpreter:?}"), format!(r#"Interpreter {{ root: "src/tests/files", {modules}, .. }}"#));
}
