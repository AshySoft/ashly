use std::time::Duration;

use ashly::ProfileReport;

const TIMES: [&str; 6] = ["own ms", "own %", "total ms", "total %", "function", "place"];
const COUNTS: [&str; 4] = ["count", "kind", "function", "place"];

pub(crate) fn report(report: &ProfileReport) -> String {
    let time = report.time;
    let stopped = if report.stopped { " before sampling stopped" } else { "" };
    let mut text = format!("{} ms profiled{stopped}\n", grouped(milliseconds(time)));
    let timed = report.functions.iter().filter(|function| !function.total.is_zero());
    let rows: Vec<Vec<String>> = timed
        .map(|function| {
            vec![
                grouped(milliseconds(function.own)),
                percent(function.own, time),
                grouped(milliseconds(function.total)),
                percent(function.total, time),
                function.name.clone(),
                function.placed.clone(),
            ]
        })
        .collect();
    if !rows.is_empty() {
        text.push_str(&table(&TIMES, &rows, 4));
    }
    let mut made: Vec<(u64, &str, &str, &str)> = report
        .functions
        .iter()
        .flat_map(|function| {
            function.made.iter().map(|&(kind, count)| (count, function.name.as_str(), kind, function.placed.as_str()))
        })
        .collect();
    made.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(right.1)).then(left.2.cmp(right.2)));
    let rows: Vec<Vec<String>> = made
        .into_iter()
        .map(|(count, name, kind, place)| vec![grouped(count), kind.to_owned(), name.to_owned(), place.to_owned()])
        .collect();
    if !rows.is_empty() {
        text.push('\n');
        text.push_str(&table(&COUNTS, &rows, 1));
    }
    text
}

fn table(headers: &[&str], rows: &[Vec<String>], numbers: usize) -> String {
    let mut widths: Vec<usize> = headers.iter().map(|header| header.chars().count()).collect();
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let line = |cells: &mut dyn Iterator<Item = &str>| {
        let mut line = String::new();
        let last = widths.len() - 1;
        for (column, cell) in cells.enumerate() {
            let pad = " ".repeat(widths[column] - cell.chars().count());
            match column {
                _ if column < numbers => line.extend([pad.as_str(), cell]),
                _ if column == last => line.push_str(cell),
                _ => line.extend([cell, pad.as_str()]),
            }
            if column < last {
                line.push_str("  ");
            }
        }
        line.push('\n');
        line
    };
    let mut text = line(&mut headers.iter().copied());
    for row in rows {
        text.push_str(&line(&mut row.iter().map(String::as_str)));
    }
    text
}

fn milliseconds(time: Duration) -> u64 {
    u64::try_from((time.as_nanos() + 500_000) / 1_000_000).unwrap_or(u64::MAX)
}

fn percent(part: Duration, whole: Duration) -> String {
    if whole.is_zero() {
        return "0.0%".to_owned();
    }
    let tenths = (part.as_nanos() * 1_000 + whole.as_nanos() / 2) / whole.as_nanos();
    format!("{}.{}%", tenths / 10, tenths % 10)
}

fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ashly::{Origin, ProfileReport, ProfiledFunction};

    use super::{grouped, percent, report};

    fn function(name: &str, placed: &str, own: u64, total: u64, made: Vec<(&'static str, u64)>) -> ProfiledFunction {
        ProfiledFunction {
            name: name.to_owned(),
            place: Origin::Rust,
            placed: placed.to_owned(),
            own: Duration::from_millis(own),
            total: Duration::from_millis(total),
            made,
        }
    }

    #[test]
    fn a_report_lines_up_each_functions_times_and_then_what_each_made() {
        let functions = vec![
            function("sort", "ashly:576:1", 1_210, 1_210, vec![("vector", 1)]),
            function("count-words", "words.ash:3:1", 812, 2_301, vec![("list", 400_000), ("string", 3)]),
            function("fast", "words.ash:9:1", 0, 0, vec![("list", 3)]),
        ];
        let shown = report(&ProfileReport { time: Duration::from_millis(2_431), stopped: false, functions });
        assert_eq!(
            shown,
            "2,431 ms profiled
own ms  own %  total ms  total %  function     place
 1,210  49.8%     1,210    49.8%  sort         ashly:576:1
   812  33.4%     2,301    94.7%  count-words  words.ash:3:1

  count  kind    function     place
400,000  list    count-words  words.ash:3:1
      3  string  count-words  words.ash:3:1
      3  list    fast         words.ash:9:1
      1  vector  sort         ashly:576:1
"
        );
    }

    #[test]
    fn a_report_of_nothing_gives_its_first_line_alone_and_says_when_sampling_stopped() {
        let shown = report(&ProfileReport { time: Duration::ZERO, stopped: true, functions: Vec::new() });
        assert_eq!(shown, "0 ms profiled before sampling stopped\n");
    }

    #[test]
    fn numbers_group_thousands_and_percents_keep_one_decimal() {
        assert_eq!([grouped(0), grouped(999), grouped(1_000), grouped(1_234_567)], ["0", "999", "1,000", "1,234,567"]);
        let percents = [(1, 3), (2, 3), (0, 1), (5, 5)]
            .map(|(part, whole)| percent(Duration::from_millis(part), Duration::from_millis(whole)));
        assert_eq!(percents, ["33.3%", "66.7%", "0.0%", "100.0%"]);
    }
}
