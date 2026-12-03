//! Turn result rows into text, CSV, or Markdown tables.

use crate::csvtext;
use crate::planner::{ClassRow, PlanRow, ScheduleRow};

pub const CLASS_COLS: [&str; 6] = ["rank", "item", "warehouse", "annual_value", "cum_share", "class"];
pub const PLAN_COLS: [&str; 12] = [
    "rank", "item", "warehouse", "annual_value", "cum_share", "class",
    "base_freq", "score", "multiplier", "freq", "interval_days", "reasons",
];
pub const SCHEDULE_COLS: [&str; 6] = ["date", "item", "warehouse", "class", "freq", "priority_reason"];

/// Output format of the table on stdout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Csv,
    Md,
}

impl Format {
    pub fn parse(text: &str) -> Option<Format> {
        match text {
            "text" => Some(Format::Text),
            "csv" => Some(Format::Csv),
            "md" => Some(Format::Md),
            _ => None,
        }
    }
}

pub fn class_cells(row: &ClassRow) -> Vec<String> {
    vec![
        row.rank.to_string(),
        row.item.clone(),
        row.warehouse.clone(),
        row.money(),
        row.cum_share_text(),
        row.class.to_string(),
    ]
}

pub fn plan_cells(p: &PlanRow) -> Vec<String> {
    let mut cells = class_cells(&p.row);
    cells.push(p.base_freq.to_string());
    cells.push(p.score.to_string());
    cells.push(p.multiplier.to_string());
    cells.push(p.freq.to_string());
    cells.push(p.interval_days.to_string());
    cells.push(p.reasons.clone());
    cells
}

pub fn schedule_cells(s: &ScheduleRow) -> Vec<String> {
    vec![
        s.date.to_string(),
        s.item.clone(),
        s.warehouse.clone(),
        s.class.to_string(),
        s.freq.to_string(),
        s.reason.clone(),
    ]
}

/// Render a table in the given format. Every result ends with a line break.
pub fn render(cols: &[&str], rows: &[Vec<String>], format: Format) -> String {
    match format {
        Format::Csv => csvtext::write(cols, rows),
        Format::Md => {
            let mut lines = vec![format!("| {} |", cols.join(" | "))];
            let rule: Vec<&str> = cols.iter().map(|_| " --- ").collect();
            lines.push(format!("|{}|", rule.join("|")));
            for row in rows {
                let cells: Vec<String> = row.iter().map(|c| c.replace('|', "\\|")).collect();
                lines.push(format!("| {} |", cells.join(" | ")));
            }
            lines.join("\n") + "\n"
        }
        Format::Text => {
            let widths: Vec<usize> = cols
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    rows.iter()
                        .map(|row| row[i].chars().count())
                        .fold(name.chars().count(), usize::max)
                })
                .collect();
            let line = |cells: Vec<String>| -> String {
                let padded: Vec<String> = cells
                    .iter()
                    .zip(widths.iter())
                    .map(|(value, width)| format!("{:<w$}", value, w = *width))
                    .collect();
                padded.join("  ").trim_end().to_string()
            };
            let mut lines = vec![line(cols.iter().map(|c| c.to_string()).collect())];
            for row in rows {
                lines.push(line(row.clone()));
            }
            lines.join("\n") + "\n"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Vec<String>> {
        vec![
            vec!["1".to_string(), "A|1".to_string()],
            vec!["10".to_string(), "B".to_string()],
        ]
    }

    #[test]
    fn text_pads_columns() {
        let text = render(&["rank", "item"], &sample(), Format::Text);
        assert_eq!(text, "rank  item\n1     A|1\n10    B\n");
    }

    #[test]
    fn markdown_escapes_pipes() {
        let text = render(&["rank", "item"], &sample(), Format::Md);
        assert_eq!(text, "| rank | item |\n| --- | --- |\n| 1 | A\\|1 |\n| 10 | B |\n");
    }

    #[test]
    fn format_names() {
        assert_eq!(Format::parse("csv"), Some(Format::Csv));
        assert_eq!(Format::parse("xml"), None);
    }
}
