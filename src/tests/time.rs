use std::time::{SystemTime, UNIX_EPOCH};

use super::load;

fn time(text: &str) -> String {
    load(&format!("(require (ashly time))\n{text}"))
}

fn kind(call: &str) -> String {
    time(&format!("(try {call} (fn (e kind) kind))"))
}

fn text(value: &str) -> String {
    time(&format!("(time:string {value} :zone \"UTC\")"))
}

fn at(text: &str, zone: &str) -> String {
    time(&format!("(time:string (time:parse {text:?}) :zone {zone:?})"))
}

#[test]
fn time_is_loaded_by_a_file_that_asks_for_it() {
    assert_eq!(load("(time:now)"), "1:2: no module time: time:now");
    assert_eq!(time("(type (time:now))"), "time:instant");
    assert_eq!(time("(time:instant 5)"), "#[time:instant :ns 5]");
    assert_eq!(time("(time:instant 1.5)"), "2:1: not of type :int: 1.5, in field :ns");
}

#[test]
fn now_is_the_wall_clock_in_nanoseconds() {
    let micros = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_micros();
    let before = micros() * 1_000;
    let given: u128 = time("(get (time:now) :ns)").replace('_', "").parse().unwrap();
    let after = micros() * 1_000;
    assert!((before..=after).contains(&given), "{before} {given} {after}");
}

#[test]
fn civil_holds_a_date_a_time_of_day_or_both() {
    assert_eq!(
        time("(time:civil :year 2026 :month 12 :day 7)"),
        "#[time:civil :year 2_026 :month 12 :day 7 :hour () :minute () :second () :ns ()]"
    );
    assert_eq!(
        time("(time:civil :hour 7 :minute 32)"),
        "#[time:civil :year () :month () :day () :hour 7 :minute 32 :second 0 :ns 0]"
    );
    assert_eq!(
        text("(time:civil :year 2024 :month 2 :day 29 :hour 23 :minute 59 :second 59 :ns 999_999_999)"),
        "\"2024-02-29T23:59:59.999999999\""
    );
    assert_eq!(text("(time:civil :year 2000 :month 2 :day 29)"), "\"2000-02-29\"");
    assert_eq!(text("(time:civil :year -1 :month 3 :day 1)"), "\"-000001-03-01\"");
}

#[test]
fn civil_refuses_what_no_calendar_holds() {
    for (call, wanted, wanted_kind) in [
        ("(time:civil)", "a civil reading needs a date, a time of day or both", ":value"),
        ("(time:civil :year 2026 :month 12)", "a date needs :year, :month and :day", ":value"),
        ("(time:civil :hour 7)", "a time of day needs :hour and :minute", ":value"),
        ("(time:civil :minute 7 :second 3)", "a time of day needs :hour and :minute", ":value"),
        ("(time:civil :year 2026 :month 2 :day 29)", "no such date: 2026-02-29", ":value"),
        ("(time:civil :year 2100 :month 2 :day 29)", "no such date: 2100-02-29", ":value"),
        ("(time:civil :year 2026 :month 13 :day 1)", "no such date: 2026-13-01", ":value"),
        ("(time:civil :year 2026 :month 4 :day 31)", "no such date: 2026-04-31", ":value"),
        ("(time:civil :year 2026 :month 1 :day 0)", "no such date: 2026-01-00", ":value"),
        ("(time:civil :hour 24 :minute 0)", "no such time of day: 24:00:00", ":value"),
        ("(time:civil :hour 23 :minute 59 :second 60)", "no such time of day: 23:59:60", ":value"),
        ("(time:civil :hour 0 :minute 0 :ns 1_000_000_000)", "no such time of day: 00:00:00.1", ":value"),
        ("(time:civil :year 2026 :month \"1\" :day 1)", "not of type :int: \"1\"", ":type"),
        ("(time:civil :hour 1.5 :minute 0)", "not of type :int: 1.5", ":type"),
    ] {
        assert_eq!(time(call), format!("2:1: {wanted}"), "{call}");
        assert_eq!(kind(call), wanted_kind, "{call}");
    }
}

#[test]
fn days_in_month_and_weekday_follow_the_gregorian_calendar() {
    assert_eq!(
        time("(map (fn (m) (time:days-in-month 2024 m)) (range 1 12))"),
        "(31 29 31 30 31 30 31 31 30 31 30 31)"
    );
    assert_eq!(
        time("(list (time:days-in-month 1900 2) (time:days-in-month 2000 2) (time:days-in-month -4 2))"),
        "(28 29 29)"
    );
    assert_eq!(time("(time:days-in-month 2024 13)"), "2:1: no such month: 13");
    for (date, wanted) in [("2026 12 7", 1), ("1970 1 1", 4), ("2000 1 1", 6), ("1 1 1", 1), ("-1 12 31", 5)] {
        let parts: Vec<&str> = date.split(' ').collect();
        let call = format!("(time:weekday (time:civil :year {} :month {} :day {}))", parts[0], parts[1], parts[2]);
        assert_eq!(time(&call), wanted.to_string(), "{date}");
    }
    assert_eq!(time("(time:weekday (time:civil :hour 1 :minute 0))"), "2:1: a time of day has no weekday");
}

#[test]
fn an_instant_reads_in_a_zone_as_its_offset_has_it_then() {
    for (seconds, zone, wanted) in [
        ("0", "UTC", "1970-01-01T00:00:00"),
        ("-1", "UTC", "1969-12-31T23:59:59"),
        ("1_781_000_000", "America/New_York", "2026-06-09T06:13:20"),
        ("1_765_000_000", "America/New_York", "2025-12-06T00:46:40"),
        ("-4_000_000_000", "Europe/Paris", "1843-03-31T17:02:41"),
        ("4_118_000_000", "Europe/Paris", "2100-06-30T02:53:20"),
        ("4_133_000_000", "Australia/Sydney", "2100-12-21T02:33:20"),
        ("0", "+05:30", "1970-01-01T05:30:00"),
        ("0", "-00:30", "1969-12-31T23:30:00"),
        ("4_118_000_000", "CET-1CEST,M3.5.0,M10.5.0/3", "2100-06-30T02:53:20"),
    ] {
        let call = format!("(time:string (time:civil-of (time:instant (* {seconds} 1_000_000_000)) :zone {zone:?}))");
        assert_eq!(time(&call), format!("\"{wanted}\""), "{seconds} {zone}");
    }
    assert_eq!(time("(time:civil-of (time:now) :zone \"Nowhere/Land\")"), "2:1: no such zone: \"Nowhere/Land\"");
    assert_eq!(kind("(time:civil-of (time:now) :zone \"Nowhere/Land\")"), ":missing");
    assert_eq!(time("(time:civil-of (time:now) :zone 5)"), "2:1: not of type :string: 5");
    assert_eq!(time("(time:civil-of 5 :zone \"UTC\")"), "2:1: not of type instant: 5");
}

#[test]
fn a_skipped_time_moves_forward_and_a_repeated_one_takes_its_first_instant() {
    let instant = |reading: &str, zone: &str| {
        time(&format!("(time:string (time:instant-of (time:civil {reading}) :zone {zone:?}) :zone {zone:?})"))
    };
    assert_eq!(
        instant(":year 2026 :month 3 :day 8 :hour 2 :minute 30", "America/New_York"),
        "\"2026-03-08T03:30:00-04:00\""
    );
    assert_eq!(
        instant(":year 2026 :month 11 :day 1 :hour 1 :minute 30", "America/New_York"),
        "\"2026-11-01T01:30:00-04:00\""
    );
    assert_eq!(
        instant(":year 2026 :month 3 :day 29 :hour 2 :minute 0", "Europe/Paris"),
        "\"2026-03-29T03:00:00+02:00\""
    );
    assert_eq!(instant(":year 2026 :month 7 :day 1", "Europe/Paris"), "\"2026-07-01T00:00:00+02:00\"");
    assert_eq!(
        time("(time:instant-of (time:civil :hour 1 :minute 0) :zone \"UTC\")"),
        "2:1: a time of day without a date names no instant"
    );
    let round = "(let ((i (time:instant 1_781_000_000_123_456_789))) (= i (time:instant-of (time:civil-of i :zone \"Asia/Tokyo\") :zone \"Asia/Tokyo\")))";
    assert_eq!(time(round), "true");
}

#[test]
fn the_local_zone_is_what_civil_of_reads_in_by_default() {
    assert_eq!(time("(string? (time:local-zone))"), "true");
    assert_eq!(time("(let ((i (time:now))) (= (time:civil-of i) (time:civil-of i :zone (time:local-zone))))"), "true");
}

#[test]
fn add_moves_a_reading_by_calendar_amounts() {
    for (reading, amounts, wanted) in [
        ("2026 1 31", ":months 1", "2026-02-28"),
        ("2024 1 31", ":months 1", "2024-02-29"),
        ("2024 2 29", ":years 1", "2025-02-28"),
        ("2026 3 31", ":months -1", "2026-02-28"),
        ("2026 12 7", ":weeks 2 :days -1", "2026-12-20"),
        ("2026 12 31", ":days 1", "2027-01-01"),
        ("2026 1 1", ":months 23", "2027-12-01"),
        ("1 1 1", ":days -1", "0000-12-31"),
    ] {
        let parts: Vec<&str> = reading.split(' ').collect();
        let call =
            format!("(time:add (time:civil :year {} :month {} :day {}) {amounts})", parts[0], parts[1], parts[2]);
        assert_eq!(text(&call), format!("\"{wanted}\""), "{reading} {amounts}");
    }
    assert_eq!(
        text("(time:add (time:civil :year 2026 :month 12 :day 31 :hour 23 :minute 30) :minutes 45)"),
        "\"2027-01-01T00:15:00\""
    );
    assert_eq!(
        text("(time:add (time:civil :year 2026 :month 1 :day 1 :hour 0 :minute 0) :ns -1)"),
        "\"2025-12-31T23:59:59.999999999\""
    );
    assert_eq!(text("(time:add (time:civil :hour 23 :minute 0) :hours 2)"), "\"01:00:00\"");
    assert_eq!(
        time("(time:add (time:civil :hour 1 :minute 0) :days 1)"),
        "2:1: a time of day has no date to add years, months, weeks or days to"
    );
    assert_eq!(
        time("(time:add (time:civil :year 2026 :month 1 :day 1) :hours 1)"),
        "2:1: a date has no time of day to add hours, minutes, seconds or nanoseconds to"
    );
    assert_eq!(time("(time:add (time:now) :days 1.5)"), "2:1: not of type :int: 1.5");
}

#[test]
fn add_moves_an_instant_by_days_in_its_zone_and_by_hours_exactly() {
    let moved = |amounts: &str| {
        time(&format!(
            "(time:string (time:add (time:parse \"2026-03-07T12:00:00-05:00\") {amounts} :zone \"America/New_York\") :zone \"America/New_York\")"
        ))
    };
    assert_eq!(moved(":days 1"), "\"2026-03-08T12:00:00-04:00\"");
    assert_eq!(moved(":hours 24"), "\"2026-03-08T13:00:00-04:00\"");
    assert_eq!(moved(":months 1 :seconds 1"), "\"2026-04-07T12:00:01-04:00\"");
}

#[test]
fn between_counts_whole_units_from_one_reading_to_another() {
    let between = |from: &str, to: &str, unit: &str| {
        time(&format!("(time:between (time:parse {from:?}) (time:parse {to:?}) :unit {unit})"))
    };
    assert_eq!(between("2000-01-31", "2026-12-07", ":years"), "26");
    assert_eq!(between("2026-01-31", "2026-02-28", ":months"), "1");
    assert_eq!(between("2026-01-31", "2026-02-27", ":months"), "0");
    assert_eq!(between("2026-01-28", "2026-02-28", ":months"), "1");
    assert_eq!(between("2026-02-28", "2026-01-31", ":months"), "0");
    assert_eq!(between("2026-02-28", "2026-01-28", ":months"), "-1");
    assert_eq!(between("2026-12-08T09:59", "2026-12-07T10:00", ":days"), "0");
    assert_eq!(between("2026-12-07", "2026-01-01", ":days"), "-340");
    assert_eq!(between("2026-12-01", "2026-12-15", ":weeks"), "2");
    assert_eq!(between("2026-12-07T10:00", "2026-12-08T09:59", ":days"), "0");
    assert_eq!(between("2026-12-07T10:00", "2026-12-08T09:59", ":hours"), "23");
    assert_eq!(between("23:00", "01:00", ":hours"), "-22");
    assert_eq!(between("2026-12-07T10:00:00Z", "2026-12-07T10:00:01.5Z", ":ns"), "1_500_000_000");
    assert_eq!(between("2026-03-07T12:00:00-05:00", "2026-03-08T12:00:00-04:00", ":hours"), "23");
    assert_eq!(
        time(
            "(time:between (time:parse \"2026-03-07T12:00:00-05:00\") (time:parse \"2026-03-08T12:00:00-04:00\") :unit :days :zone \"America/New_York\")"
        ),
        "1"
    );
    assert_eq!(
        between("2026-12-07", "10:00", ":ns"),
        "2:1: civil readings of different shapes have no time between them"
    );
    assert_eq!(
        between("2026-12-07", "2026-12-08", ":hours"),
        "2:1: a date holds no hours, minutes, seconds or nanoseconds"
    );
    assert_eq!(between("10:00", "11:00", ":days"), "2:1: a time of day holds no years, months, weeks or days");
    assert_eq!(between("10:00", "11:00", ":fortnights"), "2:1: not a unit of time: :fortnights");
}

#[test]
fn string_writes_iso_8601() {
    assert_eq!(text("(time:civil :hour 7 :minute 32 :ns 500_000_000)"), "\"07:32:00.5\"");
    assert_eq!(text("(time:civil :year 12_345 :month 1 :day 1)"), "\"+012345-01-01\"");
    assert_eq!(text("(time:instant 1_500)"), "\"1970-01-01T00:00:00.0000015Z\"");
    assert_eq!(time("(time:string (time:instant 0) :zone \"Asia/Kolkata\")"), "\"1970-01-01T05:30:00+05:30\"");
    assert_eq!(
        time("(time:string (time:instant (* -4_000_000_000 1_000_000_000)) :zone \"Europe/Paris\")"),
        "\"1843-03-31T17:02:41+00:09:21\""
    );
    assert_eq!(time("(time:string 5)"), "2:1: not of type civil: 5");
}

#[test]
fn parse_reads_what_string_writes_and_rfc_3339() {
    assert_eq!(at("1979-05-27T07:32:00Z", "UTC"), "\"1979-05-27T07:32:00Z\"");
    assert_eq!(at("1979-05-27 00:32:00.999999-07:00", "UTC"), "\"1979-05-27T07:32:00.999999Z\"");
    assert_eq!(at("1979-05-27t07:32:00z", "UTC"), "\"1979-05-27T07:32:00Z\"");
    assert_eq!(at("2016-12-31T23:59:60Z", "UTC"), "\"2016-12-31T23:59:59Z\"");
    assert_eq!(at("1979-05-27T07:32Z", "UTC"), "\"1979-05-27T07:32:00Z\"");
    assert_eq!(at("1979-05-27T07:32:00.123456789+00:00", "UTC"), "\"1979-05-27T07:32:00.123456789Z\"");
    assert_eq!(text("(time:parse \"1979-05-27T07:32:00\")"), "\"1979-05-27T07:32:00\"");
    assert_eq!(text("(time:parse \"1979-05-27\")"), "\"1979-05-27\"");
    assert_eq!(text("(time:parse \"07:32:00.5\")"), "\"07:32:00.5\"");
    assert_eq!(text("(time:parse \"-000001-03-01\")"), "\"-000001-03-01\"");
    for bad in [
        "",
        "1979-5-27",
        "1979-05-27T",
        "1979-05-27T07",
        "07:32:00.",
        "1979-05-27T07:32:00+24:00",
        "1979-05-27X07:32",
        "12345-01-01",
        "07:32:00Z",
    ] {
        assert_eq!(time(&format!("(time:parse {bad:?})")), format!("2:1: not a date or time: {bad:?}"), "{bad}");
    }
    assert_eq!(time("(time:parse \"2026-02-30\")"), "2:1: no such date: 2026-02-30");
    assert_eq!(time("(time:parse \"10:20:61\")"), "2:1: no such time of day: 10:20:61");
    assert_eq!(kind("(time:parse \"x\")"), ":value");
    assert_eq!(time("(time:parse 5)"), "2:1: not of type :string: 5");
}
