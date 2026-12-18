#![expect(clippy::disallowed_methods, reason = "tests read values outside a run")]

use super::{interpreter, load, shown};
use crate::append::append;
use crate::layout::Counted;
use crate::mappings::{lookup, put_key};
use crate::sets::drop_members;
use crate::table::Table;
use crate::value::{Float, Value};
use crate::vector::{Element, Item, Vector, element_at, put_element};
use crate::walk::slice;
use crate::{HostValue, Interpreter};

const STEPS: usize = 6000;
const MOST_HELD: usize = 24;

struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % below as u64) as usize
    }
}

fn integer(at: usize) -> Value {
    Value::Integer(i64::try_from(at).unwrap())
}

fn number(value: &Value) -> i64 {
    if let Value::Integer(integer) = value { *integer } else { panic!("an integer") }
}

fn read_all(value: &Value) -> Vec<i64> {
    value.as_vector().unwrap().values().map(|value| number(&value)).collect()
}

fn follow_vector(item: &Item, seed: u64) {
    let mut random = Random(seed);
    let first = Value::vector(Vector::of(item, &(0..20).map(integer).collect::<Vec<_>>()).unwrap());
    let mut held: Vec<(Value, Vec<i64>)> = vec![(first, (0..20).collect())];
    for step in 0..STEPS {
        let at = random.next(held.len());
        match random.next(10) {
            0 if held.len() < MOST_HELD => {
                let copy = held[at].clone();
                held.push(copy);
            }
            1 if held.len() > 1 => drop(held.swap_remove(at)),
            2..=4 => {
                let (value, model) = &mut held[at];
                let place = random.next(model.len());
                put_element_of(value, place, step);
                model[place] = i64::try_from(step).unwrap();
            }
            5 => {
                let (value, model) = &mut held[at];
                append(value, &[integer(step)], 0).unwrap();
                model.push(i64::try_from(step).unwrap());
            }
            6 | 7 => {
                let (value, model) = &held[at];
                let place = random.next(model.len() + 3);
                let Value::Vector(stamp, vector) = value else { panic!("a vector") };
                let read = element_at(*stamp, vector, &integer(place)).ok().map(|value| number(&value));
                assert_eq!(read, model.get(place).copied(), "step {step}");
            }
            _ => {
                let (value, model) = &held[at];
                assert_eq!(&read_all(value), model, "step {step}");
            }
        }
    }
    for (value, model) in &held {
        assert_eq!(&read_all(value), model);
    }
}

fn put_element_of(value: &mut Value, place: usize, step: usize) {
    let Value::Vector(stamp, vector) = value else { panic!("a vector") };
    put_element(stamp, vector, &integer(place), &integer(step)).unwrap();
}

#[test]
fn versions_of_a_vector_of_any_values_each_read_as_they_were_made_however_they_are_shared() {
    for seed in 1..=4 {
        follow_vector(&Item::Any, seed);
    }
}

#[test]
fn versions_of_a_vector_of_numbers_each_read_as_they_were_made_however_they_are_shared() {
    for seed in 1..=4 {
        follow_vector(&Item::Number(Element::Int64), seed);
    }
}

fn table_entries(value: &Value) -> Vec<(i64, i64)> {
    let table = value.as_table().unwrap();
    let pair = |(key, value): (&Value, &Value)| match (key, value) {
        (&Value::Integer(key), &Value::Integer(value)) => (key, value),
        _ => panic!("integers"),
    };
    table.entries().map(pair).collect()
}

#[test]
fn versions_of_a_table_each_read_as_they_were_made_however_they_are_shared() {
    for seed in 1..=4 {
        let mut random = Random(seed);
        let mut held: Vec<(Value, Vec<(i64, i64)>)> = vec![(Value::table(Table::default()), Vec::new())];
        for step in 0..STEPS {
            let at = random.next(held.len());
            let key = i64::try_from(random.next(40)).unwrap();
            match random.next(10) {
                0 if held.len() < MOST_HELD => {
                    let copy = held[at].clone();
                    held.push(copy);
                }
                1 if held.len() > 1 => drop(held.swap_remove(at)),
                2..=5 => {
                    let (value, model) = &mut held[at];
                    let Value::Table(stamp, table) = value else { panic!("a table") };
                    let put = i64::try_from(step).unwrap();
                    put_key(stamp, table, &Value::Integer(key), &Value::Integer(put)).unwrap();
                    match model.iter_mut().find(|(held, _)| *held == key) {
                        Some(entry) => entry.1 = put,
                        None => model.push((key, put)),
                    }
                }
                6 | 7 => {
                    let (value, model) = &held[at];
                    let read = lookup(value, &Value::Integer(key)).unwrap().map(|value| number(&value));
                    let wanted = model.iter().find(|(held, _)| *held == key).map(|&(_, value)| value);
                    assert_eq!(read, wanted, "step {step}");
                }
                _ => {
                    let (value, model) = &held[at];
                    assert_eq!(&table_entries(value), model, "step {step}");
                }
            }
        }
    }
}

#[test]
fn versions_of_a_set_each_read_as_they_were_made_however_they_are_shared() {
    for seed in 1..=4 {
        let mut random = Random(seed);
        let mut held: Vec<(Value, Vec<i64>)> = vec![(Value::set(Table::default()), Vec::new())];
        for step in 0..STEPS {
            let at = random.next(held.len());
            let member = i64::try_from(random.next(30)).unwrap();
            match random.next(10) {
                0 if held.len() < MOST_HELD => {
                    let copy = held[at].clone();
                    held.push(copy);
                }
                1 if held.len() > 1 => drop(held.swap_remove(at)),
                2..=4 => {
                    let (value, model) = &mut held[at];
                    append(value, &[Value::Integer(member)], 0).unwrap();
                    if !model.contains(&member) {
                        model.push(member);
                    }
                }
                5..=7 => {
                    let (value, model) = &mut held[at];
                    let Value::Set(stamp, set) = value else { panic!("a set") };
                    let given = if step % 2 == 0 {
                        Value::Integer(member)
                    } else {
                        Value::Float(Float::new(f64::from(i32::try_from(member).unwrap())))
                    };
                    drop_members(stamp, set, &[given]).unwrap();
                    model.retain(|&held| held != member);
                }
                _ => {
                    let (value, model) = &held[at];
                    let members: Vec<i64> = value.as_set().unwrap().keys().map(number).collect();
                    assert_eq!(&members, model, "step {step}");
                }
            }
        }
    }
}

fn read_by_position(value: &Value, model: &str, random: &mut Random, step: usize) {
    let Value::String(stamp, text) = value else { panic!("a string") };
    let starts: Vec<usize> = model.char_indices().map(|(at, _)| at).chain([model.len()]).collect();
    let place = random.next(starts.len() + 3);
    let places = text.places(*stamp);
    assert_eq!(places.count(), starts.len() - 1, "step {step}");
    assert_eq!(places.start(place), starts.get(place).copied(), "step {step}");
    drop(places);
    let (from, to) = (place.min(starts.len() - 1), (place + random.next(70)).min(starts.len() - 1));
    let sliced = slice(value, place, place + to - from).unwrap();
    assert_eq!(&*sliced.as_text().unwrap(), &model[starts[from]..starts[to]], "step {step}");
}

#[test]
fn versions_of_a_string_each_read_as_they_were_made_however_they_are_shared() {
    const PIECES: [&str; 4] = ["ab", "é", "日本", "x"];
    for seed in 1..=4 {
        let mut random = Random(seed);
        let mut held: Vec<(Value, String)> = vec![(Value::string("start"), "start".to_owned())];
        for step in 0..STEPS {
            let at = random.next(held.len());
            match random.next(10) {
                0 if held.len() < MOST_HELD => {
                    let copy = held[at].clone();
                    held.push(copy);
                }
                1 if held.len() > 1 => drop(held.swap_remove(at)),
                2..=4 => {
                    let (value, model) = &mut held[at];
                    let added = match random.next(3) {
                        0 => step.to_string(),
                        _ => PIECES[random.next(PIECES.len())].repeat(random.next(40)),
                    };
                    append(value, &[Value::string(added.as_str())], 0).unwrap();
                    model.push_str(&added);
                }
                5..=7 => {
                    let (value, model) = &held[at];
                    read_by_position(value, model, &mut random, step);
                }
                _ => {
                    let (value, model) = &held[at];
                    assert_eq!(&*value.as_text().unwrap(), model, "step {step}");
                }
            }
        }
    }
}

fn address(value: Result<HostValue, crate::Error>) -> usize {
    match value.map(HostValue::into_value) {
        Ok(Value::Vector(_, vector)) => Counted::as_ptr(&vector).addr(),
        Ok(Value::Table(_, table) | Value::Set(_, table)) => Counted::as_ptr(&table).addr(),
        Ok(Value::String(_, text)) => Counted::as_ptr(&text).addr(),
        _ => panic!("a vector, table, set or string"),
    }
}

fn held_and_changed(interpreter: &mut Interpreter, value: &str, change: &str) -> (usize, usize) {
    let held = address(interpreter.load(&format!("(const held {value}) held")));
    (held, address(interpreter.load(&format!("(let ((v held)) {change})"))))
}

#[test]
fn a_change_of_one_element_key_or_end_of_a_value_something_else_holds_is_made_in_place() {
    for (value, change) in [
        ("(collect 3000 :as [])", "(put v 7 'x)"),
        ("(collect 3000 :as (vector :int32))", "(put v 7 9)"),
        ("(collect 30 :as [])", "(append v 1 2 3)"),
        ("{:a 1}", "(put v :b 2)"),
        ("#{1 2}", "(append v 3)"),
        ("\"some text\"", "(append v \" and more\")"),
    ] {
        let mut interpreter = interpreter();
        let (held, changed) = held_and_changed(&mut interpreter, value, change);
        assert_eq!(held, changed, "{change}");
    }
}

#[test]
fn a_string_a_host_reads_is_lent_while_read_so_appending_to_it_meanwhile_copies_it() {
    let mut interpreter = interpreter();
    let held = interpreter.load("(const held \"some text\") held").unwrap();
    let Value::String(_, string) = held.value() else { panic!("a string") };
    let at = Counted::as_ptr(string).addr();
    let read = held.as_str().unwrap();
    let append = "(let ((v held)) (append v \" and more\"))";
    assert_ne!(address(interpreter.load(append)), at);
    assert_eq!(&*read, "some text");
    drop(read);
    assert_eq!(address(interpreter.load(append)), at, "a string read no longer is changed in place");
}

#[test]
fn a_change_of_many_elements_or_keys_of_a_value_something_else_holds_copies_it() {
    for (value, change) in [
        ("{:a 1}", "(with v {:b 2 :c 3})"),
        ("#{1 2}", "(union v #{3 4})"),
        ("(collect 30 :as (vector :int8))", "(put v 2 (vector :int8 1 2 3))"),
    ] {
        let mut interpreter = interpreter();
        let (held, changed) = held_and_changed(&mut interpreter, value, change);
        assert_ne!(held, changed, "{change}");
    }
}

#[test]
fn an_older_version_reads_as_it_was_after_its_value_is_changed_in_place() {
    let read = |change: &str, reads: &str| {
        load(&format!("(let ((old {change}) (new (let ((v old)) (put v 1 'b)))) (list {reads}))"))
    };
    assert_eq!(
        read("[:a :b :c]", "old new (get old 1) (nth old 1) (length old) (= old [:a :b :c])"),
        "([:a :b :c] [:a b :c] :b :b 3 true)"
    );
    assert_eq!(
        load("(let ((old [1 2]) (new (append old 3 4))) (list (length old) (has-key? old 2) (collect old) new))"),
        "(2 false (1 2) [1 2 3 4])"
    );
    assert_eq!(
        load("(let ((old {:a 1}) (new (put old :b 2))) (list old (get old :a) (has-key? old :b) new))"),
        "({:a 1} 1 false {:a 1 :b 2})"
    );
    assert_eq!(
        load("(let ((old \"ab\") (new (append old \"cd\"))) (list old (length old) (nth old 1) new))"),
        "(\"ab\" 2 \"b\" \"abcd\")"
    );
}

#[test]
fn an_older_version_of_a_set_keeps_the_member_it_held_when_an_equal_one_is_taken_out() {
    assert_eq!(load("(let ((s #{1 2})) (list (without s 1.0) s))"), "(#{2} #{1 2})");
    assert_eq!(load("(let ((t {1 :a})) (list (put t 1.0 :b) t))"), "({1 :b} {1 :a})");
}

#[test]
fn an_older_version_of_a_set_keeps_its_order_when_a_newer_one_grows_past_sixteen_members() {
    let older = |dropped| {
        load(&format!(
            "(let ((old (collect (range 0 15) :as #{{}})) (fewer (without old {dropped})) (more (append fewer 100)))
               (append more 101)
               (collect old))"
        ))
    };
    for dropped in 0..16 {
        assert_eq!(older(dropped), "(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15)", "{dropped}");
    }
}

#[test]
fn a_change_through_an_older_version_copies_that_version_and_leaves_the_newest_alone() {
    assert_eq!(
        load("(let ((old [:a :b :c]) (new (put old 0 'n)) (other (put old 2 'o))) (list old new other))"),
        "([:a :b :c] [n :b :c] [:a :b o])"
    );
    assert_eq!(
        load("(let ((old {:a 1}) (new (put old :a 2)) (other (put old :b 3))) (list old new other))"),
        "({:a 1} {:a 2} {:a 1 :b 3})"
    );
}

#[test]
fn a_value_put_into_itself_holds_the_version_it_had_and_is_freed_with_its_cycle() {
    assert_eq!(load("(let ((v [:a :b])) (list (put v 0 v)))"), "([[:a :b] :b])");
    let mut interpreter = interpreter();
    let Ok(Value::Function(held)) = interpreter.load("(const held (fn () 1)) held").map(HostValue::into_value) else {
        panic!("a function")
    };
    interpreter.load("(let ((v [:a :b])) (let ((w v)) (put v 0 (list v held))) 1)").unwrap();
    interpreter.load("(let ((t {:a 1})) (let ((u t)) (put t :self (list t held))) 1)").unwrap();
    assert_eq!(Counted::count(&held), 2);
}

#[test]
fn undo_records_stop_at_what_one_copy_costs_and_the_next_shared_change_copies() {
    let mut interpreter = interpreter();
    let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let bindings: Vec<String> =
        names.iter().zip(&names[1..]).map(|(before, name)| format!("({name} (put {before} :{name} 1))")).collect();
    let made = format!("(const versions (let ((a {{:a 1}}) {}) (list {})))", bindings.join(" "), names.join(" "));
    interpreter.load(&made).unwrap();
    let addresses: Vec<usize> =
        (0..names.len()).map(|at| address(interpreter.load(&format!("(nth versions {at})")))).collect();
    assert!(addresses[..7].iter().all(|&held| held == addresses[0]));
    assert_ne!(addresses[7], addresses[0]);
    assert_eq!(shown(interpreter.load("(map #'length versions)")), "(1 2 3 4 5 6 7 8)");
}
