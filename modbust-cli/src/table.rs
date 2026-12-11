//! Plain text tables with box-drawing borders.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
    Center,
}

/// A table of text cells. Column widths follow the widest cell.
#[derive(Debug, Clone)]
pub struct Table {
    align: Vec<Align>,
    min_width: usize,
    header: Option<Vec<String>>,
    rows: Vec<Vec<String>>,
}

impl Table {
    /// A table with one column per entry of `align`.
    pub fn new(align: impl Into<Vec<Align>>) -> Self {
        Self {
            align: align.into(),
            min_width: 0,
            header: None,
            rows: Vec::new(),
        }
    }

    /// Makes every column at least `width` characters wide, so columns of
    /// different content stay the same size.
    pub fn with_min_width(mut self, width: usize) -> Self {
        self.min_width = width;
        self
    }

    /// Adds a header row, drawn above the rows and set off by a rule.
    pub fn with_header<S: Into<String>>(mut self, cells: impl IntoIterator<Item = S>) -> Self {
        self.header = Some(cells.into_iter().map(Into::into).collect());
        self
    }

    /// Appends a row. Missing trailing cells are left empty.
    pub fn push<S: Into<String>>(&mut self, cells: impl IntoIterator<Item = S>) {
        self.rows.push(cells.into_iter().map(Into::into).collect());
    }

    fn widths(&self) -> Vec<usize> {
        let mut widths = vec![self.min_width; self.align.len()];
        for row in self.header.iter().chain(&self.rows) {
            for (width, cell) in widths.iter_mut().zip(row) {
                *width = (*width).max(cell.chars().count());
            }
        }
        widths
    }

    fn rule(widths: &[usize], left: char, middle: char, right: char) -> String {
        let segments: Vec<_> = widths.iter().map(|width| "─".repeat(width + 2)).collect();
        format!("{left}{}{right}\n", segments.join(&middle.to_string()))
    }

    fn line(&self, widths: &[usize], cells: &[String]) -> String {
        let mut line = String::from("│");
        for ((width, align), index) in widths.iter().zip(&self.align).zip(0..) {
            let cell = cells.get(index).map(String::as_str).unwrap_or("");
            let padding = width - cell.chars().count();
            let (before, after) = match align {
                Align::Left => (0, padding),
                Align::Right => (padding, 0),
                Align::Center => (padding / 2, padding - padding / 2),
            };
            line.push_str(&format!(
                " {}{cell}{} │",
                " ".repeat(before),
                " ".repeat(after)
            ));
        }
        line.push('\n');
        line
    }

    /// The table as lines of text, each ending in a newline.
    pub fn render(&self) -> String {
        let widths = self.widths();
        let mut table = Self::rule(&widths, '┌', '┬', '┐');
        if let Some(header) = &self.header {
            table.push_str(&self.line(&widths, header));
            table.push_str(&Self::rule(&widths, '├', '┼', '┤'));
        }
        for row in &self.rows {
            table.push_str(&self.line(&widths, row));
        }
        table.push_str(&Self::rule(&widths, '└', '┴', '┘'));
        table
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_borders_and_separators() {
        let mut table = Table::new([Align::Left, Align::Right]).with_header(["NAME", "UNIT"]);
        table.push(["plc", "1"]);
        table.push(["gateway", "12"]);
        assert_eq!(
            table.render(),
            "\
┌─────────┬──────┐
│ NAME    │ UNIT │
├─────────┼──────┤
│ plc     │    1 │
│ gateway │   12 │
└─────────┴──────┘
"
        );
    }

    #[test]
    fn centers_and_tolerates_missing_cells() {
        let mut table = Table::new([Align::Center, Align::Center]);
        table.push(["abcde", "x"]);
        table.push(["ab"]);
        assert_eq!(
            table.render(),
            "\
┌───────┬───┐
│ abcde │ x │
│  ab   │   │
└───────┴───┘
"
        );
    }

    #[test]
    fn min_width_keeps_narrow_columns_even() {
        let mut table = Table::new([Align::Center, Align::Center]).with_min_width(3);
        table.push(["ON", "OFF"]);
        assert_eq!(
            table.render(),
            "\
┌─────┬─────┐
│ ON  │ OFF │
└─────┴─────┘
"
        );
    }

    #[test]
    fn every_line_has_the_same_width() {
        let mut table = Table::new([Align::Left, Align::Right]).with_header(["a", "bbbbbb"]);
        table.push(["ccccccc", "d"]);
        let rendered = table.render();
        let widths: Vec<_> = rendered.lines().map(|line| line.chars().count()).collect();
        assert!(
            widths.windows(2).all(|pair| pair[0] == pair[1]),
            "{widths:?}"
        );
    }
}
