//! A small CSV reader and writer (comma, double quote, CRLF or LF).

/// A CSV file split into a header row and data rows.
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// Parse CSV text. The first record is the header; its names are trimmed.
    /// Empty lines are skipped. A leading byte order mark is removed.
    pub fn parse(text: &str) -> Table {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut records = parse_records(text);
        if records.is_empty() {
            return Table::default();
        }
        let header: Vec<String> = records
            .remove(0)
            .iter()
            .map(|name| name.trim().to_string())
            .collect();
        Table {
            header,
            rows: records,
        }
    }

    /// Return the column index for a header name. The last one wins for a repeated name.
    pub fn column(&self, name: &str) -> Option<usize> {
        self.header.iter().rposition(|h| h == name)
    }

    /// Return the names in `required` that the header does not have.
    pub fn missing(&self, required: &[&str]) -> Vec<String> {
        required
            .iter()
            .filter(|name| self.column(name).is_none())
            .map(|name| name.to_string())
            .collect()
    }
}

/// Return the cell at `index`, or "" when the row is short.
pub fn cell(row: &[String], index: Option<usize>) -> String {
    match index {
        Some(i) => row.get(i).cloned().unwrap_or_default(),
        None => String::new(),
    }
}

/// Close the current record. Keep it only when the line had content.
fn end_record(records: &mut Vec<Vec<String>>, record: &mut Vec<String>, field: &mut String, has_content: bool) {
    if has_content {
        record.push(std::mem::take(field));
        records.push(std::mem::take(record));
    }
    field.clear();
    record.clear();
}

/// Split CSV text into records of fields.
pub fn parse_records(text: &str) -> Vec<Vec<String>> {
    let chars: Vec<char> = text.chars().collect();
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut field_was_quoted = false;
    let mut has_content = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_quotes {
            if c == '"' {
                if i + 1 < chars.len() && chars[i + 1] == '"' {
                    field.push('"');
                    i += 1;
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() && !field_was_quoted {
            in_quotes = true;
            field_was_quoted = true;
            has_content = true;
        } else if c == ',' {
            record.push(std::mem::take(&mut field));
            field_was_quoted = false;
            has_content = true;
        } else if c == '\n' || c == '\r' {
            if c == '\r' && i + 1 < chars.len() && chars[i + 1] == '\n' {
                i += 1;
            }
            end_record(&mut records, &mut record, &mut field, has_content);
            field_was_quoted = false;
            has_content = false;
        } else {
            field.push(c);
            has_content = true;
        }
        i += 1;
    }
    end_record(&mut records, &mut record, &mut field, has_content);
    records
}

/// Quote a field when it holds a comma, a quote, or a line break.
pub fn quote(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// Write a header and rows as CSV text with LF line ends.
pub fn write(header: &[&str], rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    let names: Vec<String> = header.iter().map(|name| quote(name)).collect();
    out.push_str(&names.join(","));
    out.push('\n');
    for row in rows {
        let cells: Vec<String> = row.iter().map(|value| quote(value)).collect();
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_quotes_blank_lines_and_crlf() {
        let text = "\u{feff} a ,b\r\n\"x, y\",\"say \"\"hi\"\"\"\r\n\r\nlast,\n";
        let table = Table::parse(text);
        assert_eq!(table.header, vec!["a", "b"]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0], vec!["x, y", "say \"hi\""]);
        assert_eq!(table.rows[1], vec!["last", ""]);
    }

    #[test]
    fn short_rows_and_missing_columns() {
        let table = Table::parse("item,warehouse,units\nX,W1\n");
        assert_eq!(cell(&table.rows[0], table.column("units")), "");
        assert_eq!(cell(&table.rows[0], table.column("nope")), "");
        assert_eq!(table.missing(&["item", "unit_cost", "units"]), vec!["unit_cost"]);
        assert!(Table::parse("").header.is_empty());
    }

    #[test]
    fn writes_quoted_fields() {
        let rows = vec![vec!["a,b".to_string(), "q\"".to_string(), "plain".to_string()]];
        assert_eq!(write(&["x", "y", "z"], &rows), "x,y,z\n\"a,b\",\"q\"\"\",plain\n");
    }
}
