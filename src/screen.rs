use std::io::{self, Write};

use crossterm::cursor::{MoveToColumn, MoveUp};
use crossterm::style::Print;
use crossterm::terminal::{Clear, ClearType};
use crossterm::{cursor, queue};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::editor::Below;

const LISTED_ROWS: usize = 10;
const GAP: usize = 2;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Laid {
    pub(crate) rows: Vec<String>,
    pub(crate) cursor: (usize, usize),
}

#[derive(Default)]
pub(crate) struct Screen {
    row: usize,
}

pub(crate) fn lay(prompt: &str, text: &str, cursor: usize, below: &Below, width: usize) -> Laid {
    let width = width.max(1);
    let pad = prompt.width();
    let mut rows = Vec::new();
    let mut row = prompt.to_owned();
    let mut column = pad;
    let mut at = None;
    for (index, next) in text.char_indices() {
        if next == '\n' {
            if index == cursor {
                at = Some((rows.len(), column));
            }
            rows.push(std::mem::replace(&mut row, " ".repeat(pad)));
            column = pad;
            continue;
        }
        let (shown, wide) = match next {
            '\t' => (' ', 1),
            _ if next.is_control() => ('?', 1),
            _ => (next, next.width().unwrap_or(0)),
        };
        if column + wide > width {
            rows.push(std::mem::take(&mut row));
            column = 0;
        }
        if index == cursor {
            at = Some((rows.len(), column));
        }
        row.push(shown);
        column += wide;
    }
    let at = at.unwrap_or_else(|| {
        if column >= width {
            rows.push(std::mem::take(&mut row));
            column = 0;
        }
        (rows.len(), column)
    });
    rows.push(row);
    match below {
        Below::Nothing => {}
        Below::Line(line) => rows.push(cut(line, width)),
        Below::List(names) => rows.extend(columns(names, width)),
    }
    Laid { rows, cursor: at }
}

fn cut(line: &str, width: usize) -> String {
    let mut column = 0;
    line.chars()
        .take_while(|next| {
            column += next.width().unwrap_or(0);
            column <= width
        })
        .collect()
}

fn columns(names: &[String], width: usize) -> Vec<String> {
    let widest = names.iter().map(|name| name.width()).max().unwrap_or(0) + GAP;
    let across = (width / widest).max(1);
    let down = names.len().div_ceil(across);
    let shown = down.min(LISTED_ROWS);
    let mut rows: Vec<String> = (0..shown)
        .map(|row| {
            let line: String = (0..across)
                .filter_map(|column| names.get(column * down + row))
                .flat_map(|name| [name.clone(), " ".repeat(widest - name.width())])
                .collect();
            cut(line.trim_end(), width)
        })
        .collect();
    if down > shown {
        let at = (0..shown).flat_map(|row| (0..across).map(move |column| column * down + row));
        let visible = at.filter(|&at| at < names.len()).count();
        rows.push(format!("and {} more", names.len() - visible));
    }
    rows
}

impl Screen {
    pub(crate) fn draw(&mut self, out: &mut impl Write, laid: &Laid) -> io::Result<()> {
        self.top(out)?;
        for (at, row) in laid.rows.iter().enumerate() {
            if at > 0 {
                queue!(out, Print("\r\n"))?;
            }
            queue!(out, Print(row))?;
        }
        let (row, column) = laid.cursor;
        let last = laid.rows.len() - 1;
        if last > row {
            queue!(out, MoveUp(u16::try_from(last - row).unwrap_or(u16::MAX)))?;
        }
        queue!(out, MoveToColumn(u16::try_from(column).unwrap_or(u16::MAX)))?;
        self.row = row;
        out.flush()
    }

    pub(crate) fn leave(&mut self, out: &mut impl Write, laid: &Laid, mark: &str) -> io::Result<()> {
        self.draw(out, laid)?;
        let last = laid.rows.len() - 1;
        if last > self.row {
            queue!(out, cursor::MoveDown(u16::try_from(last - self.row).unwrap_or(u16::MAX)))?;
        }
        let end = laid.rows[last].width();
        queue!(out, MoveToColumn(u16::try_from(end).unwrap_or(u16::MAX)), Print(mark), Print("\r\n"))?;
        self.row = 0;
        out.flush()
    }

    pub(crate) fn above(&mut self, out: &mut impl Write, text: &str) -> io::Result<()> {
        self.top(out)?;
        for line in text.lines() {
            queue!(out, Print(line), Print("\r\n"))?;
        }
        queue!(out, Print("\r\n"))?;
        self.row = 0;
        out.flush()
    }

    pub(crate) fn clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        queue!(out, Clear(ClearType::All), cursor::MoveTo(0, 0))?;
        self.row = 0;
        Ok(())
    }

    fn top(&mut self, out: &mut impl Write) -> io::Result<()> {
        if self.row > 0 {
            queue!(out, MoveUp(u16::try_from(self.row).unwrap_or(u16::MAX)))?;
        }
        queue!(out, MoveToColumn(0), Clear(ClearType::FromCursorDown))?;
        self.row = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Laid, lay};
    use crate::editor::Below;

    fn laid(text: &str, cursor: usize, width: usize) -> Laid {
        lay("user> ", text, cursor, &Below::Nothing, width)
    }

    #[test]
    fn a_continued_line_starts_past_a_blank_prompt() {
        let text = "(let ((x 1)\n      (y 2))\n  (+ x y))";
        let laid = laid(text, text.len(), 80);
        assert_eq!(laid.rows, ["user> (let ((x 1)", "            (y 2))", "        (+ x y))"]);
        assert_eq!(laid.cursor, (2, 16));
        assert_eq!(super::lay("user> ", "(a\n b)", 3, &Below::Nothing, 80).cursor, (1, 6));
    }

    #[test]
    fn a_line_wider_than_the_terminal_goes_on_in_the_row_below_wide_characters_whole() {
        assert_eq!(laid("abcdef", 6, 10).rows, ["user> abcd", "ef"]);
        assert_eq!(laid("abcd", 4, 10), Laid { rows: vec!["user> abcd".to_owned(), String::new()], cursor: (1, 0) });
        assert_eq!(laid("ab漢字", 4, 10).rows, ["user> ab漢", "字"]);
        assert_eq!(laid("abc漢", 3, 10).cursor, (1, 0));
    }

    #[test]
    fn what_shows_below_is_cut_to_the_width_and_a_list_fills_columns_down_first() {
        let below = Below::Line("(map function series)".to_owned());
        assert_eq!(lay("user> ", "(map", 4, &below, 14).rows, ["user> (map", "(map function "]);
        let names: Vec<String> = ["a", "bb", "ccc", "dddd", "e"].map(String::from).to_vec();
        let rows = lay("> ", "", 0, &Below::List(names), 14).rows;
        assert_eq!(rows, ["> ", "a     dddd", "bb    e", "ccc"]);
        let many: Vec<String> = (0..100).map(|at| format!("n{at:02}")).collect();
        let rows = lay("> ", "", 0, &Below::List(many), 10).rows;
        assert_eq!(rows.len(), 12);
        assert_eq!(rows[1], "n00  n50");
        assert_eq!(rows[11], "and 80 more");
    }
}
