use super::optimizing::{analyzed, called, checking, each_form_of, every_module, read_in, text_of};
use super::shown;
use crate::analyzer::Node;
use crate::builtins::{CORE, INNER, STANDARD};
use crate::embedding::HostValue;
use crate::error::{ANONYMOUS, COMPILER, Position, home};
use crate::formats::FORMATS;
use crate::layout::Counted;
use crate::modules::{self, core_text};
use crate::optimizing::OPERATIONS;
use crate::printer::Viewing;
use crate::stepping;
use crate::value::{Function, Inside, Value};
use crate::{Error, Interpreter};

const CHECKER: &str = include_str!("files/machine.ash");

fn compiler_called(interpreter: &mut Interpreter, name: &str, arguments: &[&Value]) -> Result<Value, Error> {
    let name = interpreter.symbols.intern(home(COMPILER), name);
    let function = interpreter.function(&name).unwrap();
    interpreter.expand_with(&function, arguments, Position::start(ANONYMOUS))
}

fn x86_64(interpreter: &Interpreter) -> Value {
    let name = interpreter.symbols.find(home(COMPILER), "x86-64").expect("the compiler names its register file");
    interpreter.constant(name).expect("the compiler defines its register file")
}

fn machine_checking() -> Interpreter {
    let mut interpreter = checking();
    assert_eq!(shown(interpreter.load(CHECKER)), "calls-reached");
    assert_eq!(shown(interpreter.load("(fn g (values...) values)")), "g");
    read_in(&mut interpreter, "1");
    interpreter
}

fn first_nested(made: &Value) -> (Value, Value) {
    let Value::Record(record) = made else { panic!("{made} is a code object") };
    let nested = stepping::items(&record.values()[2]).owned().unwrap();
    let Some(Value::Record(first)) = nested.first() else { panic!("{made} holds a nested code object") };
    let [code, constants, _] = first.values() else {
        panic!("a code object holds its code, constants and nested code")
    };
    (code.clone(), constants.clone())
}

fn shown_value(interpreter: &Interpreter, value: &Value) -> String {
    let _viewing = Viewing::new(Some(interpreter.view(COMPILER)));
    value.to_string()
}

fn function_of(interpreter: &mut Interpreter, node: &Node) -> Value {
    let ssa = interpreter.ssa_form(node).unwrap();
    called(interpreter, "nested", &[&ssa, &Value::Integer(0)]).unwrap()
}

fn defined_function(interpreter: &mut Interpreter, text: &str) -> (Box<Node>, Value) {
    let node = analyzed(interpreter, text, None);
    let function = function_of(interpreter, &node);
    (node, function)
}

fn counted_text(text: &str) -> String {
    let mut interpreter = machine_checking();
    let (_, function) = defined_function(&mut interpreter, text);
    let counted = compiler_called(&mut interpreter, "counted-form", &[&function]).unwrap();
    called(&mut interpreter, "check-counts", &[&counted]).unwrap();
    text_of(&mut interpreter, &counted)
}

#[test]
fn a_value_used_twice_is_retained_once_and_one_never_used_is_released_where_it_is_made() {
    assert_eq!(
        counted_text("(fn f (x y) (g x x))"),
        "b0: v0 = argument 0; v1 = argument 1; release v1; retain v0; v2 = call v0 v0 g tail; return v2"
    );
}

#[test]
fn a_value_a_branch_tests_is_released_where_each_path_that_leaves_it_starts() {
    assert_eq!(
        counted_text("(fn f (x y) (if x (g y) (h x)))"),
        "b0: v0 = argument 0; v1 = argument 1; branch v0 b1 b2
b1 (b0): release v0; v2 = call v1 g tail; return v2
b2 (b0): release v1; v3 = call v0 h tail; return v3"
    );
}

#[test]
fn a_value_the_landing_of_a_try_reads_is_held_until_the_last_call_that_may_fail_into_it() {
    assert_eq!(
        counted_text("(fn f (x) (try (g (h x)) (fn (e k) e)))"),
        "b0: v0 = argument 0; v1 = closure; try v1 b1 b2
b1 (b0): v2 = call v0 h; v3 = call v2 g; release v1; v4 = uncatch; return v3
b2 (b0): v5 = caught; v6 = caught; v7 = call v1 v5 v6 call tail; return v7"
    );
}

#[test]
fn the_counts_checker_fails_when_a_count_breaks_its_rules() {
    let mut interpreter = machine_checking();
    let (_, function) = defined_function(&mut interpreter, "(fn f (x y) (g x x))");
    let counted = compiler_called(&mut interpreter, "counted-form", &[&function]).unwrap();
    for (breaking, rule) in [
        (
            "(remove (fn (i) (= (get i :op) :retain)) (instructions-of f 0))",
            "freed: v0 is used at b0 :call with no count held",
        ),
        ("(remove (fn (i) (= (get i :op) :release)) (instructions-of f 0))", "balance: after b0 :argument holds"),
        ("(append (instructions-of f 0) (first (instructions-of f 0)))", "balance"),
    ] {
        shown(interpreter.load(&format!("(fn breaking (f) (instructions-put f 0 {breaking}))")));
        let broken = called(&mut interpreter, "breaking", &[&counted]).unwrap();
        let error = called(&mut interpreter, "check-counts", &[&broken]).unwrap_err();
        assert!(error.message().starts_with(rule), "{breaking}: {}", error.message());
    }
}

fn machine_checked(interpreter: &mut Interpreter, function: &Value, machine: &Value) -> Result<(), Error> {
    let counted = compiler_called(interpreter, "counted-form", &[function])?;
    called(interpreter, "check-counts", &[&counted])?;
    let lowered = compiler_called(interpreter, "lowered-form", &[&counted, machine])?;
    let file = x86_64(interpreter);
    let allocated = compiler_called(interpreter, "allocated-form", &[&lowered, &file])?;
    called(interpreter, "check-allocation", &[&allocated])?;
    compiler_called(interpreter, "encoded-form", &[&allocated, machine])?;
    let inner = called(interpreter, "inner-functions", &[function])?;
    stepping::items(&inner).owned().unwrap().iter().try_for_each(|nested| machine_checked(interpreter, nested, machine))
}

fn machine_checked_module(module: &str, part: usize, parts: usize) {
    let mut interpreter = machine_checking();
    every_module(&mut interpreter);
    let (mut failed, mut index) = (Vec::new(), 0);
    each_form_of(&mut interpreter, module, |interpreter, at, node| {
        if index % parts == part {
            let machine = interpreter.machine_described(node);
            let checked = interpreter.ssa_form(node).and_then(|ssa| machine_checked(interpreter, &ssa, &machine));
            if let Err(error) = checked {
                failed.push(format!("{module} at {at}: {error}"));
            }
        }
        index += 1;
    });
    assert!(index >= parts, "{module}");
    assert!(failed.is_empty(), "{}", failed[..failed.len().min(8)].join("\n"));
}

mod every_function_passes_the_code_generators_checks_in {
    use super::machine_checked_module;
    use crate::modules;

    macro_rules! checked {
        ($($test:ident: $module:ident $part:literal of $parts:literal,)*) => {
            $(#[test]
            fn $test() {
                machine_checked_module(modules::$module, $part, $parts);
            })*
        };
    }

    checked! {
        core_first_half: CORE 0 of 2,
        core_second_half: CORE 1 of 2,
        os: OS 0 of 1,
        random: RANDOM 0 of 1,
        file: FILE 0 of 1,
        regex: REGEX 0 of 1,
        net: NET 0 of 1,
        http: HTTP 0 of 1,
        websocket: WEBSOCKET 0 of 1,
        process: PROCESS 0 of 1,
        property: PROPERTY 0 of 1,
        json: JSON 0 of 1,
        csv: CSV 0 of 1,
        time_first_half: TIME 0 of 2,
        time_second_half: TIME 1 of 2,
        toml: TOML 0 of 1,
        yaml: YAML 0 of 1,
        base64: BASE64 0 of 1,
        hex: HEX 0 of 1,
        bytes: BYTES 0 of 1,
        hash: HASH 0 of 1,
        gzip: GZIP 0 of 1,
        zlib: ZLIB 0 of 1,
        deflate: DEFLATE 0 of 1,
        zstd: ZSTD 0 of 1,
        decimal: DECIMAL 0 of 1,
        stats: STATS 0 of 1,
        tls_first_half: TLS 0 of 2,
        tls_second_half: TLS 1 of 2,
        compiler_first_quarter: COMPILER 0 of 4,
        compiler_second_quarter: COMPILER 1 of 4,
        compiler_third_quarter: COMPILER 2 of 4,
        compiler_fourth_quarter: COMPILER 3 of 4,
    }
}

fn hex(interpreter: &Interpreter, bytes: &Value) -> String {
    let shown = shown_value(interpreter, bytes);
    let bytes = shown[1..shown.len() - 1].split(' ').map(|byte| format!("{:02X}", byte.parse::<u8>().unwrap()));
    bytes.collect::<Vec<_>>().join(" ")
}

fn encoding(interpreter: &mut Interpreter, name: &str, arguments: &str) -> String {
    let arguments = interpreter.load(&format!("'{arguments}")).unwrap().into_value();
    let arguments = stepping::items(&arguments).owned().unwrap();
    let arguments: Vec<&Value> = arguments.iter().collect();
    let encoded = compiler_called(interpreter, name, &arguments).unwrap();
    if let Value::Vector(..) = encoded {
        return hex(interpreter, &encoded);
    }
    units_shown(interpreter, &encoded)
}

fn units_shown(interpreter: &Interpreter, units: &Value) -> String {
    let parts = stepping::items(units).owned().unwrap();
    let shown = parts.iter().map(|part| match part {
        Value::Integer(byte) => format!("{byte:02X}"),
        Value::Cons(cell) if matches!(cell.first, Value::Integer(_) | Value::Cons(_)) => units_shown(interpreter, part),
        Value::Cons(_) => shown_value(interpreter, part),
        _ => panic!("{part} is a byte, a unit or a place"),
    });
    shown.collect::<Vec<_>>().join(" ")
}

#[test]
fn each_encoding_the_generator_can_choose_is_the_one_intels_manual_gives() {
    let mut interpreter = machine_checking();
    for (name, arguments, bytes) in [
        ("mov-encoded", "(:rax :rcx)", "48 89 C8"),
        ("mov-encoded", "(:r8 :rdi)", "49 89 F8"),
        ("mov-encoded", "(:rdi :r15)", "4C 89 FF"),
        ("mov-encoded", "(:r13 :r12)", "4D 89 E5"),
        ("mov-encoded", "(:rsp :rbp)", "48 89 EC"),
        ("mov-encoded", "(:rbp :rsp)", "48 89 E5"),
        ("mov-encoded", "(:rax :rax)", ""),
        ("mov-encoded", "(:rcx (:imm 17))", "B9 11 00 00 00"),
        ("mov-encoded", "(:r10 (:imm 0))", "41 BA 00 00 00 00"),
        ("mov-encoded", "(:r11 (:imm 4128640))", "41 BB 80 FF 3E 00"),
        ("mov-encoded", "(:rax (:imm -1))", "48 C7 C0 FF FF FF FF"),
        ("mov-encoded", "(:r9 (:imm -1))", "49 C7 C1 FF FF FF FF"),
        ("mov-encoded", "(:rax (:imm 4294967296))", "48 B8 00 00 00 00 01 00 00 00"),
        ("mov-encoded", "(:r9 (:imm 4294967296))", "49 B9 00 00 00 00 01 00 00 00"),
        ("mov-encoded", "(:rax (:mem :rax 0))", "48 8B 00"),
        ("mov-encoded", "(:rax (:mem :r8 0))", "49 8B 00"),
        ("mov-encoded", "(:rax (:mem :rcx 8))", "48 8B 41 08"),
        ("mov-encoded", "(:rax (:mem :r15 8))", "49 8B 47 08"),
        ("mov-encoded", "(:rcx (:mem :rax 200))", "48 8B 88 C8 00 00 00"),
        ("mov-encoded", "(:rax (:mem :r15 448))", "49 8B 87 C0 01 00 00"),
        ("mov-encoded", "(:rax (:mem :rsp 0))", "48 8B 04 24"),
        ("mov-encoded", "(:rax (:mem :rsp 8))", "48 8B 44 24 08"),
        ("mov-encoded", "(:rax (:mem :rsp 200))", "48 8B 84 24 C8 00 00 00"),
        ("mov-encoded", "(:rax (:mem :r12 0))", "49 8B 04 24"),
        ("mov-encoded", "(:rax (:mem :r12 8))", "49 8B 44 24 08"),
        ("mov-encoded", "(:rax (:mem :r12 200))", "49 8B 84 24 C8 00 00 00"),
        ("mov-encoded", "(:rbp (:mem :rbp 0))", "48 8B 6D 00"),
        ("mov-encoded", "(:rax (:mem :rbp -16))", "48 8B 45 F0"),
        ("mov-encoded", "(:rax (:mem :rbp -200))", "48 8B 85 38 FF FF FF"),
        ("mov-encoded", "(:rax (:mem :r13 0))", "49 8B 45 00"),
        ("mov-encoded", "(:rax (:mem :r13 8))", "49 8B 45 08"),
        ("mov-encoded", "(:rax (:mem :r13 200))", "49 8B 85 C8 00 00 00"),
        ("mov-encoded", "(:r13 (:mem :r13 0))", "4D 8B 6D 00"),
        ("mov-encoded", "(:r11 (:mem :rbp 8))", "4C 8B 5D 08"),
        ("mov-encoded", "(:r13 (:mem :rsp 0))", "4C 8B 2C 24"),
        ("mov-encoded", "(:r13 (:mem :rsp 8))", "4C 8B 6C 24 08"),
        ("mov-encoded", "(:r8 (:mem :rbp -200))", "4C 8B 85 38 FF FF FF"),
        ("mov-encoded", "(:r12 (:mem :rax 8))", "4C 8B 60 08"),
        ("mov-encoded", "(:r12 (:mem :r12 8))", "4D 8B 64 24 08"),
        ("mov-encoded", "(:rax (:constant 0 8))", "48 8B 05 (:rel (:constant 0 8))"),
        ("mov-encoded", "(:r13 (:constant 0 0))", "4C 8B 2D (:rel (:constant 0 0))"),
        ("mov-encoded", "((:mem :rsp 0) :rax)", "48 89 04 24"),
        ("mov-encoded", "((:mem :rsp 0) :r10)", "4C 89 14 24"),
        ("mov-encoded", "((:mem :rsp 8) :rax)", "48 89 44 24 08"),
        ("mov-encoded", "((:mem :rsp 8) :r13)", "4C 89 6C 24 08"),
        ("mov-encoded", "((:mem :rsp 200) :rcx)", "48 89 8C 24 C8 00 00 00"),
        ("mov-encoded", "((:mem :rsp 200) :r8)", "4C 89 84 24 C8 00 00 00"),
        ("mov-encoded", "((:mem :r12 -16) :r13)", "4D 89 6C 24 F0"),
        ("mov-encoded", "((:mem :r12 -200) :r13)", "4D 89 AC 24 38 FF FF FF"),
        ("mov-encoded", "((:mem :rbp -16) :rax)", "48 89 45 F0"),
        ("mov-encoded", "((:mem :rbp -16) :r9)", "4C 89 4D F0"),
        ("mov-encoded", "((:mem :rbp -200) :rax)", "48 89 85 38 FF FF FF"),
        ("mov-encoded", "((:mem :rbp -200) :r9)", "4C 89 8D 38 FF FF FF"),
        ("mov-encoded", "((:mem :r15 8) :rcx)", "49 89 4F 08"),
        ("mov-encoded", "((:mem :r15 448) :rcx)", "49 89 8F C0 01 00 00"),
        ("mov-encoded", "((:mem :rsp 0) (:imm 0))", "48 C7 04 24 00 00 00 00"),
        ("mov-encoded", "((:mem :rsp 8) (:imm 2))", "48 C7 44 24 08 02 00 00 00"),
        ("mov-encoded", "((:mem :rsp 200) (:imm 0))", "48 C7 84 24 C8 00 00 00 00 00 00 00"),
        ("mov-encoded", "((:mem :rbp -24) (:imm 4))", "48 C7 45 E8 04 00 00 00"),
        ("mov-encoded", "((:mem :rbp -200) (:imm 4))", "48 C7 85 38 FF FF FF 04 00 00 00"),
        ("encoded", "(1 (141) :r9 (:mem :rsp 16) ())", "4C 8D 4C 24 10"),
        ("encoded", "(1 (141) :r9 (:mem :rbp 16) ())", "4C 8D 4D 10"),
        ("encoded", "(1 (141) :r8 (:mem :rbp -16) ())", "4C 8D 45 F0"),
        ("encoded", "(1 (141) :rax (:mem :rbp -64) ())", "48 8D 45 C0"),
        ("encoded", "(1 (141) :r8 (:mem :rbp -200) ())", "4C 8D 85 38 FF FF FF"),
        ("encoded", "(1 (141) :rax (:mem :rbp -200) ())", "48 8D 85 38 FF FF FF"),
        ("encoded", "(1 (141) :rsp (:mem :rsi -8) ())", "48 8D 66 F8"),
        ("encoded", "(1 (141) :rsi (:mem :rbp 8 :rcx 1) ())", "48 8D 74 0D 08"),
        ("encoded", "(1 (141) :r12 (:mem :rbp 16 :r13 1) ())", "4E 8D 64 2D 10"),
        ("encoded", "(1 (141) :rsp (:mem :r12 -24) ())", "49 8D 64 24 E8"),
        ("encoded", "(1 (141) :rsp (:mem :r12 -200) ())", "49 8D A4 24 38 FF FF FF"),
        ("encoded", "(1 (141) :rax (:label 3) ())", "48 8D 05 (:rel \"b3\")"),
        ("encoded", "(1 (141) :r8 (:label 3) ())", "4C 8D 05 (:rel \"b3\")"),
        ("arithmetic-encoded", "(5 :rsp 16 1)", "48 83 EC 10"),
        ("arithmetic-encoded", "(5 :rsp 1024 1)", "48 81 EC 00 04 00 00"),
        ("arithmetic-encoded", "(0 :rsp 16 1)", "48 83 C4 10"),
        ("arithmetic-encoded", "(0 :rsp 1024 1)", "48 81 C4 00 04 00 00"),
        ("arithmetic-encoded", "(5 :rax 18 1)", "48 83 E8 12"),
        ("arithmetic-encoded", "(5 :rax 200 1)", "48 81 E8 C8 00 00 00"),
        ("arithmetic-encoded", "(5 :r12 2 1)", "49 83 EC 02"),
        ("arithmetic-encoded", "(5 :r12 200 1)", "49 81 EC C8 00 00 00"),
        ("compare-encoded", "(:rax (:imm 0))", "48 83 F8 00"),
        ("compare-encoded", "(:r13 (:imm 0))", "49 83 FD 00"),
        ("compare-encoded", "(:r10 (:imm 2))", "49 83 FA 02"),
        ("compare-encoded", "(:rcx (:imm 300))", "48 81 F9 2C 01 00 00"),
        ("compare-encoded", "(:r10 (:imm 300))", "49 81 FA 2C 01 00 00"),
        ("compare-encoded", "(:rcx :rsi)", "48 39 F1"),
        ("compare-encoded", "(:rax :r8)", "4C 39 C0"),
        ("compare-encoded", "(:r8 :rax)", "49 39 C0"),
        ("compare-encoded", "(:r13 :r12)", "4D 39 E5"),
        ("compare-encoded", "(:rax (:mem :rbp -16))", "48 3B 45 F0"),
        ("compare-encoded", "(:rax (:mem :rbp -200))", "48 3B 85 38 FF FF FF"),
        ("moved-if", "(:l :rcx :rsi)", "48 0F 4C CE"),
        ("moved-if", "(:l :rax :r8)", "49 0F 4C C0"),
        ("moved-if", "(:l :r8 :rax)", "4C 0F 4C C0"),
        ("moved-if", "(:l :r13 :r12)", "4D 0F 4C EC"),
        ("encoded", "(0 (128) 7 :rcx (2))", "80 F9 02"),
        ("encoded", "(0 (128) 7 :rdi (2) :force true)", "40 80 FF 02"),
        ("encoded", "(0 (128) 7 :r9 (2))", "41 80 F9 02"),
        ("encoded", "(1 (15 163) :rcx :r11 ())", "49 0F A3 CB"),
        ("encoded", "(1 (15 163) :r8 :r11 ())", "4D 0F A3 C3"),
        ("encoded", "(1 (193) 5 :r11 (32))", "49 C1 EB 20"),
        ("encoded", "(1 (193) 4 :rcx (4))", "48 C1 E1 04"),
        ("encoded", "(1 (193) 4 :r13 (4))", "49 C1 E5 04"),
        ("encoded", "(0 (59) :r11 (:mem :rdx 16) ())", "44 3B 5A 10"),
        ("encoded", "(0 (59) :r11 (:mem :r8 16) ())", "45 3B 58 10"),
        ("encoded", "(0 (59) :r11 (:mem :r12 16) ())", "45 3B 5C 24 10"),
        ("encoded", "(0 (59) :r11 (:mem :r13 16) ())", "45 3B 5D 10"),
        ("encoded", "(0 (139) :r11 (:mem :rax 4) ())", "44 8B 58 04"),
        ("encoded", "(0 (139) :r11 (:mem :r8 4) ())", "45 8B 58 04"),
        ("encoded", "(0 (139) :r11 (:mem :r12 4) ())", "45 8B 5C 24 04"),
        ("encoded", "(0 (139) :r11 (:mem :r13 4) ())", "45 8B 5D 04"),
        ("encoded", "(0 (131) 7 :r11 (1))", "41 83 FB 01"),
        ("encoded", "(0 (131) 7 :r11 (255))", "41 83 FB FF"),
        ("encoded", "(0 (131) 0 (:mem :rax 4) (1))", "83 40 04 01"),
        ("encoded", "(0 (131) 0 (:mem :r8 4) (1))", "41 83 40 04 01"),
        ("encoded", "(0 (131) 0 (:mem :r12 4) (1))", "41 83 44 24 04 01"),
        ("encoded", "(0 (131) 0 (:mem :r13 4) (1))", "41 83 45 04 01"),
        ("encoded", "(0 (131) 3 (:mem :rax 4) (0))", "83 58 04 00"),
        ("encoded", "(0 (131) 3 (:mem :r8 4) (0))", "41 83 58 04 00"),
        ("encoded", "(0 (131) 3 (:mem :r12 4) (0))", "41 83 5C 24 04 00"),
        ("encoded", "(0 (131) 3 (:mem :r13 4) (0))", "41 83 5D 04 00"),
        ("encoded", "(0 (255) 1 (:mem :rax 4) ())", "FF 48 04"),
        ("encoded", "(0 (255) 1 (:mem :r8 4) ())", "41 FF 48 04"),
        ("encoded", "(0 (255) 1 (:mem :r12 4) ())", "41 FF 4C 24 04"),
        ("encoded", "(0 (255) 1 (:mem :r13 4) ())", "41 FF 4D 04"),
        ("rust-call", "(2)", "41 FF 57 10"),
        ("rust-call", "(0)", "41 FF 17"),
        ("rust-call", "(55)", "41 FF 97 B8 01 00 00"),
        ("entry-reached", "({:offsets {:entry 96}} 2)", "FF 50 60"),
        ("entry-reached", "({:offsets {:entry 200}} 2)", "FF 90 C8 00 00 00"),
        ("entry-reached", "({:offsets {:entry 96}} 4)", "FF 60 60"),
        ("entry-reached", "({:offsets {:entry 200}} 4)", "FF A0 C8 00 00 00"),
        ("pushed", "(:rbp)", "55"),
        ("pushed", "(:r9)", "41 51"),
        ("popped", "(:rbp)", "5D"),
        ("popped", "(:r11)", "41 5B"),
        ("jumped-to", "(\"a\")", "E9 (:rel \"a\")"),
        ("branched-to", "(:e \"a\")", "0F 84 (:rel \"a\")"),
        ("branched-to", "(:ne \"a\")", "0F 85 (:rel \"a\")"),
        ("branched-to", "(:ae \"a\")", "0F 83 (:rel \"a\")"),
        ("branched-to", "(:l \"a\")", "0F 8C (:rel \"a\")"),
        ("returned-items", "({:shape {:required 1 :more false}})", "48 89 EC 5D C3"),
        ("returned-items", "({:shape {:required 5 :more false}})", "48 89 EC 5D C2 20 00"),
        ("exit-items", "((:trap) {} {} false)", "0F 0B"),
    ] {
        assert_eq!(encoding(&mut interpreter, name, arguments), bytes, "{name} {arguments}");
    }
}

#[test]
fn an_encoding_refuses_a_value_too_wide_for_the_field_it_narrows_it_to_so_the_compilers_run_fails() {
    let mut interpreter = machine_checking();
    let past = "2147483648";
    for (name, arguments, refusal) in [
        ("mov-encoded", format!("((:mem :rsp 0) (:imm {past}))"), format!("{past} does not fit in 32 signed bits")),
        (
            "mov-encoded",
            "((:mem :rsp 0) (:imm -2147483649))".to_owned(),
            "-2147483649 does not fit in 32 signed bits".to_owned(),
        ),
        ("compare-encoded", format!("(:rcx (:imm {past}))"), format!("{past} does not fit in 32 signed bits")),
        ("arithmetic-encoded", format!("(5 :rax {past} 1)"), format!("{past} does not fit in 32 signed bits")),
        ("arithmetic-encoded", format!("(0 :rsp {past} 1)"), format!("{past} does not fit in 32 signed bits")),
        ("mov-encoded", format!("(:rax (:mem :rbp {past}))"), format!("{past} does not fit in 32 signed bits")),
        (
            "encoded",
            "(1 (141) :rax (:mem :rsp -2147483649) ())".to_owned(),
            "-2147483649 does not fit in 32 signed bits".to_owned(),
        ),
        (
            "mov-encoded",
            "(:rax (:imm 9223372036854775808))".to_owned(),
            "9223372036854775808 does not fit in 64 signed bits".to_owned(),
        ),
        (
            "exit-items",
            "((:branch :rcx 1 2) {} {:kinds {:false 256}} false)".to_owned(),
            "256 does not fit in 8 unsigned bits".to_owned(),
        ),
        (
            "machine-bytes",
            "(((72 139 5 (:rel (:constant 134217728 0)))))".to_owned(),
            "2147483657 does not fit in 32 signed bits".to_owned(),
        ),
    ] {
        let parsed = interpreter.load(&format!("'{arguments}")).unwrap().into_value();
        let parsed = stepping::items(&parsed).owned().unwrap();
        let parsed: Vec<&Value> = parsed.iter().collect();
        let error = compiler_called(&mut interpreter, name, &parsed).unwrap_err();
        assert_eq!(error.message(), refusal, "{name} {arguments}");
    }
}

#[test]
fn a_function_whose_return_cannot_pop_its_values_in_16_bits_fails_the_compilers_run() {
    let mut interpreter = machine_checking();
    let parameters: Vec<String> = (0..4100).map(|index| format!("a{index}")).collect();
    let node = analyzed(&mut interpreter, &format!("(fn f ({}) a0)", parameters.join(" ")), None);
    let error = interpreter.machine_code(&node).unwrap_err();
    assert_eq!(error.message(), "65552 does not fit in 16 unsigned bits");
}

#[test]
fn a_jump_reaches_its_label_and_a_read_relative_to_the_code_its_constant_in_the_table_after_the_code() {
    let mut interpreter = machine_checking();
    let items = "((:define \"a\") (233 (:rel \"a\")) (15 132 (:rel \"b\")) (:define \"b\") \
                 (72 139 5 (:rel (:constant 0 8))) (72 141 5 (:rel \"a\")))";
    let bytes = encoding(&mut interpreter, "machine-bytes", &format!("({items})"));
    assert_eq!(bytes, "E9 FB FF FF FF 0F 84 00 00 00 00 48 8B 05 16 00 00 00 48 8D 05 E7 FF FF FF");
}

fn stages(interpreter: &mut Interpreter, text: &str) -> [Value; 4] {
    let node = analyzed(interpreter, text, None);
    stages_of(interpreter, &node)
}

fn stages_of(interpreter: &mut Interpreter, node: &Node) -> [Value; 4] {
    let function = function_of(interpreter, node);
    let machine = interpreter.machine_described(node);
    let counted = compiler_called(interpreter, "counted-form", &[&function]).unwrap();
    let lowered = compiler_called(interpreter, "lowered-form", &[&counted, &machine]).unwrap();
    let file = x86_64(interpreter);
    let allocated = compiler_called(interpreter, "allocated-form", &[&lowered, &file]).unwrap();
    [counted, lowered, allocated, machine]
}

fn lowered_text(text: &str) -> String {
    let mut interpreter = machine_checking();
    let [_, lowered, _, machine] = stages(&mut interpreter, text);
    called(&mut interpreter, "machine-text", &[&lowered, &machine]).unwrap().as_text().unwrap().to_owned()
}

fn allocated_text(text: &str) -> String {
    let mut interpreter = machine_checking();
    let [_, _, allocated, machine] = stages(&mut interpreter, text);
    called(&mut interpreter, "check-allocation", &[&allocated]).unwrap();
    let shown =
        called(&mut interpreter, "machine-text", &[&allocated, &machine]).unwrap().as_text().unwrap().to_owned();
    let assignment = called(&mut interpreter, "assignment-of", &[&allocated]).unwrap();
    format!("{shown}\n{}", shown_value(&interpreter, &assignment))
}

#[test]
fn a_call_into_rust_passes_its_first_two_values_in_registers_and_the_rest_on_the_stack() {
    assert_eq!(
        lowered_text("(fn f (v x) (put-nth v 0 x))"),
        "b0: (:enter) (:mov 8 (:imm 17)) (:mov 9 :rax) (:release 8 9) (:mov 0 :rdi) (:mov 1 :rsi) (:mov 2 \
         :rdx) (:mov 3 :rcx) (:mov 4 (:imm 4)) (:mov 5 (:imm 0)) (:stack -16) (:mov (:mem :rsp 0) 2) (:mov \
         (:mem :rsp 8) 3) (:mov :rsi 0) (:mov :rdx 1) (:mov :rcx 4) (:mov :r8 5) (:mov :rdi :r15) (:call-rust \
         put-nth (:rdi :rsi :rdx :rcx :r8)) (:stack 16) (:mov 6 :rax) (:mov 7 :rdx) (:mov :rax 6) (:mov :rdx \
         7) (:return)"
    );
}

#[test]
fn a_rust_function_taking_any_count_takes_the_rests_address_and_count_after_its_first_two() {
    assert_eq!(
        lowered_text("(fn f (x y z) (list x y z))"),
        "b0: (:enter) (:mov 8 (:imm 17)) (:mov 9 :rax) (:release 8 9) (:mov 0 :rdi) (:mov 1 :rsi) (:mov 2 \
         :rdx) (:mov 3 :rcx) (:mov 4 :r8) (:mov 5 :r9) (:stack -32) (:mov (:mem :rsp 0) (:imm 1)) (:mov (:mem \
         :rsp 16) 4) (:mov (:mem :rsp 24) 5) (:mov :rsi 0) (:mov :rdx 1) (:mov :rcx 2) (:mov :r8 3) (:lea :r9 \
         (:mem :rsp 16)) (:mov :rdi :r15) (:call-rust list (:rdi :rsi :rdx :rcx :r8 :r9)) (:stack 32) (:mov 6 \
         :rax) (:mov 7 :rdx) (:mov :rax 6) (:mov :rdx 7) (:return)"
    );
}

#[test]
fn a_compiled_call_passes_the_function_the_count_and_the_first_three_values_in_registers() {
    assert_eq!(
        lowered_text("(fn f (a b c d) (list (g a b c d)))"),
        "b0: (:enter) (:mov 12 (:imm 17)) (:mov 13 :rax) (:release 12 13) (:mov 0 :rdi) (:mov 1 :rsi) (:mov 2 \
         :rdx) (:mov 3 :rcx) (:mov 4 :r8) (:mov 5 :r9) (:mov 6 (:mem :rbp 16)) (:mov 7 (:mem :rbp 24)) (:mov \
         14 (:constant 0 0)) (:mov 15 (:constant 0 8)) (:retain 14 15) (:stack -16) (:mov (:mem :rsp 0) 6) \
         (:mov (:mem :rsp 8) 7) (:mov :rdi 0) (:mov :rsi 1) (:mov :rdx 2) (:mov :rcx 3) (:mov :r8 4) (:mov \
         :r9 5) (:mov :rax 15) (:mov :r10 (:imm 4)) (:call-ashly (:rax :r10 :rdi :rsi :rdx :rcx :r8 :r9)) \
         (:mov 8 :rax) (:mov 9 :rdx) (:stack -16) (:mov (:mem :rsp 0) (:imm 0)) (:mov :rsi 8) (:mov :rdx 9) \
         (:mov :rcx (:imm 1)) (:mov :r8 (:imm 0)) (:lea :r9 (:mem :rsp 16)) (:mov :rdi :r15) (:call-rust list \
         (:rdi :rsi :rdx :rcx :r8 :r9)) (:stack 16) (:mov 10 :rax) (:mov 11 :rdx) (:mov :rax 10) (:mov :rdx \
         11) (:return)"
    );
}

#[test]
fn a_tail_call_hands_its_values_on_as_a_call_does_and_jumps_from_its_own_frame() {
    assert_eq!(
        lowered_text("(fn f (a b c d) (g a b c d))"),
        "b0: (:enter) (:mov 10 (:imm 17)) (:mov 11 :rax) (:release 10 11) (:mov 0 :rdi) (:mov 1 :rsi) (:mov 2 \
         :rdx) (:mov 3 :rcx) (:mov 4 :r8) (:mov 5 :r9) (:mov 6 (:mem :rbp 16)) (:mov 7 (:mem :rbp 24)) (:mov \
         12 (:constant 0 0)) (:mov 13 (:constant 0 8)) (:retain 12 13) (:stack -16) (:mov (:mem :rsp 0) 6) \
         (:mov (:mem :rsp 8) 7) (:mov :rdi 0) (:mov :rsi 1) (:mov :rdx 2) (:mov :rcx 3) (:mov :r8 4) (:mov \
         :r9 5) (:mov :rax 13) (:mov :r10 (:imm 4)) (:tail (:rax :r10 :rdi :rsi :rdx :rcx :r8 :r9) 1)"
    );
}

#[test]
fn a_value_live_across_a_call_is_kept_in_a_frame_slot_and_read_back_after_it() {
    assert_eq!(
        allocated_text("(fn f (x) (g) x)"),
        "b0: (:enter) (:mov 4 (:imm 17)) (:mov 5 :rax) (:release 4 5) (:mov 8 :rdi) (:mov (:mem :rbp -16) 8) \
         (:mov 9 :rsi) (:mov (:mem :rbp -8) 9) (:mov 6 (:constant 0 0)) (:mov 7 (:constant 0 8)) (:retain 6 \
         7) (:mov :rax 7) (:mov :r10 (:imm 0)) (:call-ashly (:rax :r10)) (:mov 2 :rax) (:mov 3 :rdx) \
         (:release 2 3) (:mov 10 (:mem :rbp -16)) (:mov :rax 10) (:mov 11 (:mem :rbp -8)) (:mov :rdx 11) \
         (:return)
(16 {2 :rax 3 :rdx 4 :rcx 5 :rax 6 :rax 7 :rcx 8 :rdi 9 :rsi 10 :rax 11 :rdx} {8 0 9 1 10 0 11 1})"
    );
}

#[test]
fn a_block_a_closure_returns_from_pushes_its_record_inline_on_the_chain_and_lands_at_its_end() {
    assert_eq!(
        lowered_text("(fn f (x) (block b (map (fn (y) (return b y)) x)))"),
        "b0: (:enter) (:mov 14 (:imm 17)) (:mov 15 :rax) (:release 14 15) (:mov 0 :rdi) (:mov 1 :rsi) (:mov \
         16 (:constant 0 0)) (:mov 17 (:constant 0 8)) (:retain 16 17) (:mov :rsi 16) (:mov :rdx 17) (:mov \
         :rdi :r15) (:call-rust :tag (:rdi :rsi :rdx)) (:mov 2 :rax) (:mov 3 :rdx) (:retain 2 3) (:mov 18 \
         :chain) (:lea 19 (:label 2)) (:mov (:mem :rbp -64) 18) (:mov (:mem :rbp -56) (:imm 1)) (:mov (:mem \
         :rbp -48) :rbp) (:mov (:mem :rbp -40) :rsp) (:mov (:mem :rbp -32) 19) (:mov (:mem :rbp -24) 2) (:mov \
         (:mem :rbp -16) 3) (:lea 20 (:mem :rbp -64)) (:mov :chain 20) (:protect 1 2)
b1: (:mov 21 (:constant 1 0)) (:mov 22 (:constant 1 8)) (:retain 21 22) (:stack -16) (:mov (:mem \
         :rsp 0) (:imm 0)) (:mov :rsi 21) (:mov :rdx 22) (:mov :rcx 2) (:mov :r8 3) (:lea :r9 (:mem :rsp 16)) \
         (:mov :rdi :r15) (:call-rust :closure (:rdi :rsi :rdx :rcx :r8 :r9)) (:stack 16) (:mov 4 :rax) (:mov \
         5 :rdx) (:mov 23 (:constant 2 0)) (:mov 24 (:constant 2 8)) (:retain 23 24) (:mov :rdi 4) (:mov :rsi \
         5) (:mov :rdx 0) (:mov :rcx 1) (:mov :rax 24) (:mov :r10 (:imm 2)) (:call-ashly (:rax :r10 :rdi :rsi \
         :rdx :rcx)) (:mov 6 :rax) (:mov 7 :rdx) (:jump 3)
b2: (:landing) (:mov 10 :rax) (:mov 11 :rdx) (:mov 25 10) (:mov 26 11) (:mov 12 25) (:mov 13 26) \
         (:jump 4)
b3: (:mov 27 :chain) (:mov 28 (:mem 27 0)) (:mov :chain 28) (:mov 29 (:mem 27 40)) (:mov 30 (:mem 27 \
         48)) (:release 29 30) (:mov 31 6) (:mov 32 7) (:mov 12 31) (:mov 13 32) (:jump 4)
b4: (:mov :rax 12) (:mov :rdx 13) (:return)"
    );
}

#[test]
fn a_defer_pushes_its_record_below_the_frame_and_leaving_its_region_runs_it() {
    assert_eq!(
        lowered_text("(fn f () (defer (g)) 1)"),
        "b0: (:enter) (:mov 10 (:imm 17)) (:mov 11 :rax) (:release 10 11) (:mov 12 :chain) (:mov (:mem :rbp \
         -16) 12) (:mov (:mem :rbp -8) :rsp) (:mov 13 (:constant 0 0)) (:mov 14 (:constant 0 8)) (:retain 13 \
         14) (:stack -16) (:mov (:mem :rsp 0) (:imm 0)) (:mov :rsi 13) (:mov :rdx 14) (:mov :rcx (:imm 1)) \
         (:mov :r8 (:imm 0)) (:lea :r9 (:mem :rsp 16)) (:mov :rdi :r15) (:call-rust :closure (:rdi :rsi :rdx \
         :rcx :r8 :r9)) (:stack 16) (:mov 2 :rax) (:mov 3 :rdx) (:stack -64) (:mov 15 :chain) (:mov (:mem \
         :rsp 0) 15) (:mov (:mem :rsp 8) (:imm 2)) (:mov (:mem :rsp 16) :rbp) (:mov (:mem :rsp 24) :rsp) \
         (:mov (:mem :rsp 32) (:imm 0)) (:mov (:mem :rsp 40) 2) (:mov (:mem :rsp 48) 3) (:mov :chain :rsp) \
         (:mov 6 (:imm 4)) (:mov 7 (:imm 1)) (:leave-region -16) (:mov :rax 6) (:mov :rdx 7) (:return)"
    );
}

#[test]
fn a_function_handing_back_its_argument_compiles_to_these_bytes_beside_no_constants() {
    let mut interpreter = machine_checking();
    let node = analyzed(&mut interpreter, "(fn f (x) x)", None);
    let made = interpreter.machine_code(&node).unwrap();
    let (code, _) = first_nested(&made);
    assert_eq!(
        hex(&interpreter, &code),
        "49 83 FA 01 0F 85 3F 00 00 00 55 48 89 E5 B9 11 00 00 00 41 BB 80 FF 3E \
         00 49 0F A3 CB 0F 83 1B 00 00 00 44 8B 58 04 41 83 FB 01 0F 84 4D 00 00 \
         00 41 83 FB FF 0F 84 03 00 00 00 FF 48 04 48 89 F8 48 89 F2 48 89 EC 5D \
         C3 41 5B 41 51 41 50 51 52 56 57 41 53 55 48 89 E5 48 83 EC 10 4C 89 14 \
         24 4C 8D 4D 10 BE 11 00 00 00 48 89 C2 B9 04 00 00 00 4D 89 D0 4C 89 FF \
         41 FF 57 10 0F 0B 50 51 52 56 57 41 50 41 51 41 52 48 8B 74 24 30 48 8B \
         54 24 38 4C 89 FF 41 FF 57 08 41 5A 41 59 41 58 5F 5E 5A 59 58 E9 94 FF \
         FF FF"
    );
}

#[test]
fn the_allocation_checker_fails_when_two_live_values_share_a_register() {
    let mut interpreter = machine_checking();
    let [_, _, allocated, _] = stages(&mut interpreter, "(fn f (x y) (g x x))");
    shown(interpreter.load("(fn breaking (f) (put f :assignment 2 (get f :assignment 0)))"));
    let broken = called(&mut interpreter, "breaking", &[&allocated]).unwrap();
    let error = called(&mut interpreter, "check-allocation", &[&broken]).unwrap_err();
    assert!(error.message().starts_with("placed: 0 is read from"), "{}", error.message());
}

#[test]
fn a_call_to_a_defined_function_holds_its_object_in_the_table_and_a_redefinition_fills_that_object_anew() {
    let mut interpreter = machine_checking();
    let node = analyzed(&mut interpreter, "(fn f (x) (g x))", None);
    let made = interpreter.machine_code(&node).unwrap();
    let (_, constants) = first_nested(&made);
    assert_eq!(shown_value(&interpreter, &constants), "((:global user:g))");
    let g = interpreter.symbols.intern(home(ANONYMOUS), "g");
    let code = |function: &Counted<Function>| match &*function.global().inside.borrow() {
        Inside::Code(code, _) => Counted::as_ptr(code),
        _ => panic!("g holds code"),
    };
    let before = interpreter.function(&g).unwrap();
    let first = code(&before);
    assert_eq!(shown(interpreter.load("(fn g (x) (list x))")), "g");
    let after = interpreter.function(&g).unwrap();
    assert!(Counted::ptr_eq(&before, &after));
    assert_ne!(code(&after), first);
}

#[test]
fn a_call_to_a_name_with_no_function_yet_reads_its_binding_before_taking_its_values_until_the_name_is_defined() {
    let text = "(fn f (x) (later x x))";
    assert_eq!(
        allocated_text(text),
        "b0: (:enter) (:mov 4 (:imm 17)) (:mov 5 :rax) (:release 4 5) (:mov 8 :rdi) (:mov (:mem :rbp -16) 8) \
         (:mov 9 :rsi) (:mov (:mem :rbp -8) 9) (:binding 0) (:mov 7 :rax) (:mov 6 (:imm 17)) (:retain 6 7) (:mov 10 \
         (:mem :rbp -16)) (:mov 11 (:mem :rbp -8)) (:retain 10 11) (:mov 12 (:mem :rbp -16)) (:mov :rdi 12) (:mov \
         13 (:mem :rbp -8)) (:mov :rsi 13) (:mov 14 (:mem :rbp -16)) (:mov :rdx 14) (:mov 15 (:mem :rbp -8)) (:mov \
         :rcx 15) (:mov :rax 7) (:mov :r10 (:imm 2)) (:tail (:rax :r10 :rdi :rsi :rdx :rcx) 0)
(16 {4 :rcx 5 :rax 6 :rax 7 :rbx 8 :rdi 9 :rsi 10 :rax 11 :rcx 12 :rdi 13 :rsi 14 :rdx 15 :rcx} {8 0 9 1 10 0 11 1 12 \
         0 13 1 14 0 15 1})"
    );
    assert_eq!(
        lowered_text("(let ((x 1)) (fn (y) (later x y)))"),
        "b0: (:enter) (:mov (:mem :rbp -16) (:imm 17)) (:mov (:mem :rbp -8) :rax) (:mov 0 :rdi) (:mov 1 :rsi) (:mov 8 \
         (:mem :rbp -16)) (:mov 9 (:mem :rbp -8)) (:retain 8 9) (:mov :rsi 8) (:mov :rdx 9) (:mov :rcx (:imm 4)) (:mov \
         :r8 (:imm 0)) (:mov :rdi :r15) (:call-rust :captured (:rdi :rsi :rdx :rcx :r8)) (:mov 2 :rax) (:mov 3 :rdx) \
         (:mov :rsi 2) (:mov :rdx 3) (:mov :rdi :r15) (:call-rust :get-cell (:rdi :rsi :rdx)) (:mov 4 :rax) (:mov 5 \
         :rdx) (:binding 0) (:mov 11 :rax) (:mov 10 (:imm 17)) (:retain 10 11) (:mov 12 (:mem :rbp -16)) (:mov 13 \
         (:mem :rbp -8)) (:release 12 13) (:mov :rdi 4) (:mov :rsi 5) (:mov :rdx 0) (:mov :rcx 1) (:mov :rax 11) (:mov \
         :r10 (:imm 2)) (:tail (:rax :r10 :rdi :rsi :rdx :rcx) 0)"
    );
    let mut interpreter = machine_checking();
    let node = analyzed(&mut interpreter, text, None);
    let machine = interpreter.machine_described(&node);
    let ssa = interpreter.ssa_form(&node).unwrap();
    machine_checked(&mut interpreter, &ssa, &machine).unwrap();
    let made_before = |interpreter: &mut Interpreter| {
        let node = analyzed(interpreter, text, None);
        let (_, constants) = first_nested(&interpreter.machine_code(&node).unwrap());
        shown_value(interpreter, &constants)
    };
    assert_eq!(made_before(&mut interpreter), "((:binding user:later))");
    assert_eq!(shown(interpreter.load("(fn later (x y) x)")), "later");
    assert_eq!(made_before(&mut interpreter), "((:global user:later))");
}

#[test]
fn an_empty_binding_raises_the_undefined_call_error_and_is_read_again_once_resumed() {
    let mut interpreter = machine_checking();
    let machine = "{:kinds {:integer 4} :functions {:undefined-call (24 1)}}";
    assert_eq!(
        encoding(&mut interpreter, "bound-items", &format!("({machine} 0 (0 3))")),
        "(:define \"m0.3.0\") 48 8B 05 (:rel (:constant 0 0)) 48 8B 00 48 83 F8 00 0F 84 (:rel \"m0.3.1\") \
         (:define \"m0.3.1\") BE 04 00 00 00 48 8B 15 (:rel (:constant 0 8)) 4C 89 FF 41 FF 97 C0 00 00 00 E9 (:rel \
         \"m0.3.0\")"
    );
}

#[test]
fn a_dynamic_call_resolves_its_callee_before_taking_its_values_so_each_live_value_holds_one_count_in_its_slots() {
    assert_eq!(
        allocated_text("(fn f (h x) (call h x x))"),
        "b0: (:enter) (:mov 6 (:imm 17)) (:mov 7 :rax) (:release 6 7) (:mov 10 :rdi) (:mov (:mem :rbp -24) 10) \
         (:mov 11 :rsi) (:mov (:mem :rbp -32) 11) (:mov 12 :rdx) (:mov (:mem :rbp -16) 12) (:mov 13 :rcx) (:mov \
         (:mem :rbp -8) 13) (:mov 14 (:mem :rbp -24)) (:mov 15 (:mem :rbp -32)) (:retain 14 15) (:mov 16 (:mem :rbp \
         -24)) (:mov :rsi 16) (:mov 17 (:mem :rbp -32)) (:mov :rdx 17) (:mov :rdi :r15) (:call-rust :callable (:rdi \
         :rsi :rdx)) (:mov 8 :rax) (:mov 9 :rdx) (:mov 18 (:mem :rbp -16)) (:mov 19 (:mem :rbp -8)) (:retain 18 19) \
         (:mov 20 (:mem :rbp -24)) (:mov 21 (:mem :rbp -32)) (:release 20 21) (:mov 22 (:mem :rbp -16)) (:mov :rdi \
         22) (:mov 23 (:mem :rbp -8)) (:mov :rsi 23) (:mov 24 (:mem :rbp -16)) (:mov :rdx 24) (:mov 25 (:mem :rbp \
         -8)) (:mov :rcx 25) (:mov :rax 9) (:mov :r10 (:imm 2)) (:tail (:rax :r10 :rdi :rsi :rdx :rcx) 0)
(32 {6 :rbx 7 :rax 8 :rax 9 :rax 10 :rdi 11 :rsi 12 :rdx 13 :rcx 14 :rax 15 :rcx 16 :rsi 17 :rdx 18 :rcx 19 :rdx 20 \
         :rcx 21 :rdx 22 :rdi 23 :rsi 24 :rdx 25 :rcx} {10 0 11 1 12 2 13 3 14 0 15 1 16 0 17 1 18 2 19 3 20 0 21 1 22 \
         2 23 3 24 2 25 3})"
    );
}

#[test]
fn a_rust_operation_that_may_raise_is_handed_its_values_and_every_other_live_value_holds_one_count_in_its_slots() {
    assert_eq!(
        allocated_text("(fn f (v x) (list (put-nth v 0 x) x))"),
        "b0: (:enter) (:mov 10 (:imm 17)) (:mov 11 :rax) (:release 10 11) (:mov 0 :rdi) (:mov 1 :rsi) (:mov 12 :rdx) \
         (:mov (:mem :rbp -16) 12) (:mov 13 :rcx) (:mov (:mem :rbp -8) 13) (:mov 4 (:imm 4)) (:mov 5 (:imm 0)) (:mov \
         14 (:mem :rbp -16)) (:mov 15 (:mem :rbp -8)) (:retain 14 15) (:stack -16) (:mov 16 (:mem :rbp -16)) (:mov \
         (:mem :rsp 0) 16) (:mov 17 (:mem :rbp -8)) (:mov (:mem :rsp 8) 17) (:mov :rsi 0) (:mov :rdx 1) (:mov :rcx 4) \
         (:mov :r8 5) (:mov :rdi :r15) (:call-rust put-nth (:rdi :rsi :rdx :rcx :r8)) (:stack 16) (:mov 6 :rax) (:mov \
         7 :rdx) (:stack -16) (:mov (:mem :rsp 0) (:imm 0)) (:mov :rsi 6) (:mov :rdx 7) (:mov 18 (:mem :rbp -16)) \
         (:mov :rcx 18) (:mov 19 (:mem :rbp -8)) (:mov :r8 19) (:lea :r9 (:mem :rsp 16)) (:mov :rdi :r15) \
         (:call-rust list (:rdi :rsi :rdx :rcx :r8 :r9)) (:stack 16) (:mov 8 :rax) (:mov 9 :rdx) (:mov :rax 8) (:mov \
         :rdx 9) (:return)
(16 {0 :rdi 1 :rax 4 :rcx 5 :r8 6 :rax 7 :rdx 8 :rax 9 :rdx 10 :rbx 11 :rax 12 :rdx 13 :rcx 14 :rdx 15 :rbx 16 :rdx \
         17 :rdx 18 :rcx 19 :r8} {12 2 13 3 14 2 15 3 16 2 17 3 18 2 19 3})"
    );
}

#[test]
fn a_builtin_called_with_the_wrong_count_hands_its_name_and_every_value_to_the_operation_that_raises() {
    assert_eq!(
        lowered_text("(fn f (x) (first x x))"),
        "b0: (:enter) (:mov 4 (:imm 17)) (:mov 5 :rax) (:release 4 5) (:mov 0 :rdi) (:mov 1 :rsi) (:retain 0 1) (:mov \
         6 (:constant 0 0)) (:mov 7 (:constant 0 8)) (:retain 6 7) (:stack -32) (:mov (:mem :rsp 0) (:imm 1)) (:mov \
         (:mem :rsp 16) 0) (:mov (:mem :rsp 24) 1) (:mov :rsi 6) (:mov :rdx 7) (:mov :rcx 0) (:mov :r8 1) (:lea :r9 \
         (:mem :rsp 16)) (:mov :rdi :r15) (:call-rust :wrong-builtin-count (:rdi :rsi :rdx :rcx :r8 :r9)) (:stack 32) \
         (:mov 2 :rax) (:mov 3 :rdx) (:mov :rax 2) (:mov :rdx 3) (:return)"
    );
}

#[test]
fn a_callee_called_with_the_wrong_count_hands_its_function_and_every_value_to_the_operation_that_raises() {
    let mut interpreter = machine_checking();
    let machine = "{:kinds {:function 17 :integer 4} :functions {:wrong-count (2 false)}}";
    let raised = "4C 89 14 24 4C 8D 4D 10 BE 11 00 00 00 48 89 C2 B9 04 00 00 00 4D 89 D0 4C 89 FF 41 FF 57 10 0F 0B";
    let stacked = "41 5B 41 51 41 50 51 52 56 57 41 53 55 48 89 E5";
    assert_eq!(
        encoding(
            &mut interpreter,
            "entered-items",
            &format!("({{:shape {{:required 2 :more false}} :frame 32}} {machine} (0 0))")
        ),
        format!(
            "49 83 FA 02 0F 85 (:rel \"m0.0.0\") 55 48 89 E5 48 83 EC 20 (:define \"m0.0.0\") {stacked} 48 83 EC 10 \
             {raised}"
        )
    );
    assert_eq!(
        encoding(
            &mut interpreter,
            "entered-items",
            &format!("({{:shape {{:required 1 :more true}} :frame 16}} {machine} (0 0))")
        ),
        format!("{stacked} 48 83 EC 10 49 83 FA 01 0F 8C (:rel \"m0.0.0\") (:define \"m0.0.0\") 48 83 EC 10 {raised}")
    );
}

#[test]
fn a_throw_hands_its_tag_and_value_over_and_finds_the_function_it_runs_in_its_slot() {
    assert_eq!(
        allocated_text("(let ((x 1)) (block b (map (fn (y) (return b y)) x)))"),
        "b0: (:enter) (:mov (:mem :rbp -16) (:imm 17)) (:mov (:mem :rbp -8) :rax) (:mov 8 :rdi) (:mov (:mem :rbp -32) \
         8) (:mov 9 :rsi) (:mov (:mem :rbp -24) 9) (:mov 4 (:mem :rbp -16)) (:mov 5 (:mem :rbp -8)) (:retain 4 5) \
         (:mov :rsi 4) (:mov :rdx 5) (:mov :rcx (:imm 4)) (:mov :r8 (:imm 0)) (:mov :rdi :r15) (:call-rust :captured \
         (:rdi :rsi :rdx :rcx :r8)) (:mov 2 :rax) (:mov 3 :rdx) (:mov :rsi 2) (:mov :rdx 3) (:mov 10 (:mem :rbp -32)) \
         (:mov :rcx 10) (:mov 11 (:mem :rbp -24)) (:mov :r8 11) (:mov :rdi :r15) (:call-rust :throw (:rdi :rsi :rdx \
         :rcx :r8)) (:mov 6 :rax) (:mov 7 :rdx) (:trap)
(32 {2 :rax 3 :rdx 4 :rsi 5 :rdx 6 :rax 7 :rdx 8 :rdi 9 :rsi 10 :rcx 11 :r8} {8 0 9 1 10 0 11 1})"
    );
}

#[test]
fn a_defer_run_as_its_region_is_left_finds_every_live_value_in_its_slots() {
    assert_eq!(
        allocated_text("(fn f (x) (list (let () (defer (g)) 1) x))"),
        "b0: (:enter) (:mov 14 (:imm 17)) (:mov 15 :rax) (:release 14 15) (:mov 20 :rdi) (:mov (:mem :rbp -32) 20) \
         (:mov 21 :rsi) (:mov (:mem :rbp -24) 21) (:mov 16 :chain) (:mov (:mem :rbp -16) 16) (:mov (:mem :rbp -8) \
         :rsp) (:mov 17 (:constant 0 0)) (:mov 18 (:constant 0 8)) (:retain 17 18) (:stack -16) (:mov (:mem :rsp 0) \
         (:imm 0)) (:mov :rsi 17) (:mov :rdx 18) (:mov :rcx (:imm 1)) (:mov :r8 (:imm 0)) (:lea :r9 (:mem :rsp 16)) \
         (:mov :rdi :r15) (:call-rust :closure (:rdi :rsi :rdx :rcx :r8 :r9)) (:stack 16) (:mov 4 :rax) (:mov 5 :rdx) \
         (:stack -64) (:mov 19 :chain) (:mov (:mem :rsp 0) 19) (:mov (:mem :rsp 8) (:imm 2)) (:mov (:mem :rsp 16) \
         :rbp) (:mov (:mem :rsp 24) :rsp) (:mov (:mem :rsp 32) (:imm 0)) (:mov (:mem :rsp 40) 4) (:mov (:mem :rsp 48) \
         5) (:mov :chain :rsp) (:mov 22 (:imm 4)) (:mov (:mem :rbp -48) 22) (:mov 23 (:imm 1)) (:mov (:mem :rbp -40) \
         23) (:leave-region -16) (:stack -16) (:mov (:mem :rsp 0) (:imm 0)) (:mov 24 (:mem :rbp -48)) (:mov :rsi 24) \
         (:mov 25 (:mem :rbp -40)) (:mov :rdx 25) (:mov 26 (:mem :rbp -32)) (:mov :rcx 26) (:mov 27 (:mem :rbp -24)) \
         (:mov :r8 27) (:lea :r9 (:mem :rsp 16)) (:mov :rdi :r15) (:call-rust list (:rdi :rsi :rdx :rcx :r8 :r9)) \
         (:stack 16) (:mov 12 :rax) (:mov 13 :rdx) (:mov :rax 12) (:mov :rdx 13) (:return)
(48 {4 :rax 5 :rdx 12 :rax 13 :rdx 14 :rcx 15 :rax 16 :rax 17 :rsi 18 :rdx 19 :rcx 20 :rdi 21 :rsi 22 :rax 23 :rax 24 \
         :rsi 25 :rdx 26 :rcx 27 :r8} {20 0 21 1 22 8 23 9 24 8 25 9 26 0 27 1})"
    );
}

fn table_names() -> Vec<String> {
    let operations = OPERATIONS.iter().map(|(name, _)| format!("operation {name}"));
    let core = CORE.iter().map(|(name, _)| format!("core {name}"));
    let standard = STANDARD
        .iter()
        .flat_map(|standard| standard.names.iter().map(move |(name, _)| format!("{} {name}", standard.module)));
    let inner = INNER.iter().map(|(name, _)| format!("inner {name}"));
    let formats = FORMATS.iter().map(|(name, _)| format!("format {name}"));
    operations.chain(core).chain(standard).chain(inner).chain(formats).collect()
}

fn reached_by(interpreter: &mut Interpreter, node: &Node) -> String {
    let [_, lowered, _, _] = stages_of(interpreter, node);
    let found = stepping::items(&called(interpreter, "calls-reached", &[&lowered]).unwrap()).owned().unwrap();
    let names = table_names();
    let integer = |value: &Value| match value {
        Value::Integer(integer) => usize::try_from(*integer).unwrap(),
        _ => panic!("{value} is a place"),
    };
    let calls = stepping::items(&found[0]).owned().unwrap();
    let calls = calls.iter().map(|call| {
        let parts = stepping::items(call).owned().unwrap();
        let Value::Keyword(kind) = &parts[0] else { panic!("{call} names its kind") };
        match kind.name() {
            "rust" if names[integer(&parts[1])] == "operation spread-builtin" => {
                format!(
                    "operation spread-builtin of {}",
                    names[integer(&stepping::items(&parts[2]).owned().unwrap()[1])]
                )
            }
            "rust" => names[integer(&parts[1])].clone(),
            "ashly" => "compiled call".to_owned(),
            "tail" => "compiled tail call".to_owned(),
            "binding" => "binding read".to_owned(),
            other => panic!("{other} is no call"),
        }
    });
    format!("{} | {}", calls.collect::<Vec<_>>().join(", "), shown_value(interpreter, &found[1]))
}

fn reached(text: &str) -> String {
    let mut interpreter = machine_checking();
    interpreter
        .give("host", "twice", .., |arguments| Ok(HostValue::from(i64::try_from(arguments.len()).unwrap())))
        .unwrap();
    shown(interpreter.load("(require (pkg host)) (require (ashly file))"));
    let node = analyzed(&mut interpreter, text, None);
    reached_by(&mut interpreter, &node)
}

fn reached_in_module(module: &str, defined: &str) -> String {
    let mut interpreter = machine_checking();
    every_module(&mut interpreter);
    let line = core_text(module).unwrap().lines().position(|line| line.starts_with(defined)).unwrap() + 1;
    let mut found = None;
    each_form_of(&mut interpreter, module, |interpreter, at, node| {
        if at.line as usize == line {
            found = Some(reached_by(interpreter, node));
        }
    });
    found.unwrap()
}

#[test]
fn every_callee_kind_in_every_call_shape_reaches_its_own_function() {
    for (text, target) in [
        (
            "(fn f (x) (flet ((h (y) y)) (list (h x))))",
            "operation group, operation member, compiled call, core list | ((:codes (0)))",
        ),
        (
            "(fn f (x) (flet ((h (y...) y)) (list (h x...))))",
            "operation group, operation member, operation spread, core list | ((:codes (0)) (:value (true)))",
        ),
        (
            "(fn f (x) (flet ((h (y) y)) (h x)))",
            "operation group, operation member, compiled tail call | ((:codes (0)))",
        ),
        (
            "(fn f (x) (flet ((h (:k 1) k)) (list (h :k x))))",
            "operation group, operation member, compiled call, core list | ((:codes (0)) (:value :k))",
        ),
        ("(fn f (x) (list (g x)))", "compiled call, core list | ((:global user:g))"),
        ("(fn f (x) (list (g x...)))", "operation spread, core list | ((:global user:g) (:value (true)))"),
        ("(fn f (x) (g x))", "compiled tail call | ((:global user:g))"),
        ("(fn f (x) (list (g :k x)))", "compiled call, core list | ((:value :k) (:global user:g))"),
        ("(fn f (x) (list (later x)))", "binding read, compiled call, core list | ((:binding user:later))"),
        (
            "(fn f (x) (list (later x...)))",
            "binding read, operation spread, core list | ((:binding user:later) (:value (true)))",
        ),
        ("(fn f (x) (later x))", "binding read, compiled tail call | ((:binding user:later))"),
        (
            "(fn f (x) (list (later :k x)))",
            "binding read, compiled call, core list | ((:value :k) (:binding user:later))",
        ),
        ("(fn f (x) (list (first x)))", "core first, core list | ()"),
        ("(fn f (x) (list (first x...)))", "operation spread-builtin of core first, core list | ((:value (true)))"),
        ("(fn f (x) (first x))", "core first | ()"),
        ("(fn f (x) (range 0 x :step 2))", "core range | ((:value :step))"),
        ("(fn f (x) (first x x))", "operation wrong-builtin-count | ((:value first))"),
        ("(fn f (x) (list (file:join x \"a\")))", "ashly/file join, core list | ((:value \"a\"))"),
        (
            "(fn f (x) (list (file:join x...)))",
            "operation spread-builtin of ashly/file join, core list | ((:value (true)))",
        ),
        ("(fn f (x) (list (host:twice x)))", "compiled call, core list | ((:global pkg/host:twice))"),
        (
            "(fn f (x) (list (host:twice x...)))",
            "operation spread, core list | ((:global pkg/host:twice) (:value (true)))",
        ),
        ("(fn f (x) (host:twice x))", "compiled tail call | ((:global pkg/host:twice))"),
        ("(fn f (x) (list (host:twice :k x)))", "compiled call, core list | ((:value :k) (:global pkg/host:twice))"),
        ("(fn f (h x) (list (call h x)))", "operation callable, compiled call, core list | ()"),
        (
            "(fn f (h x) (list (call h x...)))",
            "operation spread-builtin of core call, core list | ((:value (false true)))",
        ),
        ("(fn f (h x) (call h x))", "operation callable, compiled tail call | ()"),
        ("(fn f (h x) (list (call h :k x)))", "operation callable, compiled call, core list | ((:value :k))"),
        ("(fn f (x y) (append x y...))", "operation append-all | ()"),
        ("(fn f (x) (expand x))", "core expand | ()"),
    ] {
        assert_eq!(reached(text), target, "{text}");
    }
    assert_eq!(
        reached_in_module(modules::CORE, "(fn zip "),
        "operation rest-arguments, core stream?, operation closure, core fn?, operation spread-builtin of inner zip, \
         compiled call, compiled call, core cons, operation make-cell, operation closure, compiled call, core stream?, \
         operation walk, compiled call, operation next, operation item, compiled tail call | ((:code 0) (:value (false \
         true)) (:value stream?) (:global any?) (:global map) (:code 1) (:global stream) (:global stream) (:global \
         collect))"
    );
    assert_eq!(
        reached_in_module(modules::CORE, "(fn ~= "),
        "operation argument-keywords, operation check-keywords, operation passed?, operation passed, operation passed?, \
         operation passed, inner near | ((:value ((:rel :abs) true)) (:value :rel) (:value :rel) (:value 0.000001) \
         (:value :abs) (:value :abs) (:value 0.000001))"
    );
    assert_eq!(
        reached_in_module(modules::BASE64, "(fn encode "),
        "operation argument-keywords, operation check-keywords, operation passed?, operation passed, format \
         base64-encode | ((:value ((:url) true)) (:value :url) (:value :url))"
    );
}

#[test]
fn a_rust_function_with_no_place_in_the_table_fails_the_compilers_run() {
    let mut interpreter = machine_checking();
    let state = interpreter.load("'({:machine {:functions {}}} first)").unwrap().into_value();
    let state = stepping::items(&state).owned().unwrap();
    let error = compiler_called(&mut interpreter, "rust-function", &[&state[0], &state[1]]).unwrap_err();
    assert_eq!(error.message(), "first has no place in Rust's table");
}
