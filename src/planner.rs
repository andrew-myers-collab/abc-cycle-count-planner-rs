//! Core rules: load items, classify A/B/C, score findings, plan frequencies, build the schedule.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::csvtext::{cell, Table};
use crate::date::Date;
use crate::decimal::{self, Dec};

pub const ITEM_COLS: [&str; 6] = ["item", "warehouse", "description", "annual_units", "unit_cost", "last_count_date"];
pub const FINDING_COLS: [&str; 5] = ["rule", "severity", "item", "warehouse", "status"];
/// Check codes that give exit code 1.
pub const ERROR_CODES: [&str; 2] = ["ABC001", "ABC005"];
/// Input numbers are kept at 6 decimals; annual values at 12 decimals.
pub const INPUT_SCALE: u32 = 6;
pub const VALUE_SCALE: u32 = 12;
/// Inputs must be below 10^9 (kept at INPUT_SCALE this is 10^15).
const INPUT_LIMIT: i128 = 1_000_000_000_000_000;

/// Item key: item and warehouse, trimmed and upper-cased.
pub type Key = (String, String);

/// A bad option, an unreadable file, or a missing column. Exit code 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageError(pub String);

/// One data check message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub code: &'static str,
    pub level: &'static str,
    pub text: String,
}

impl Check {
    fn new(code: &'static str, level: &'static str, text: String) -> Check {
        Check { code, level, text }
    }

    pub fn is_error(&self) -> bool {
        ERROR_CODES.contains(&self.code)
    }

    /// The stderr line, for example "ABC002 WARN: annual value is 0 for X/W1; class C".
    pub fn line(&self) -> String {
        format!("{} {}: {}", self.code, self.level, self.text)
    }
}

/// An input file: the path as given and its text.
#[derive(Debug, Clone)]
pub struct Source {
    pub path: String,
    pub text: String,
}

impl Source {
    pub fn new(path: &str, text: &str) -> Source {
        Source {
            path: path.to_string(),
            text: text.to_string(),
        }
    }

    /// The file name without its folder.
    pub fn file_name(&self) -> String {
        match self.path.rfind(|c: char| c == '/' || c == '\\') {
            Some(i) => self.path[i + 1..].to_string(),
            None => self.path.clone(),
        }
    }

    fn table(&self, required: &[&str]) -> Result<Table, UsageError> {
        let table = Table::parse(&self.text);
        let missing = table.missing(required);
        if missing.is_empty() {
            Ok(table)
        } else {
            Err(UsageError(format!("{}: missing column(s): {}", self.path, missing.join(", "))))
        }
    }
}

/// Count frequency per class (counts per year).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Freq {
    pub a: u64,
    pub b: u64,
    pub c: u64,
}

impl Default for Freq {
    fn default() -> Freq {
        Freq { a: 12, b: 4, c: 1 }
    }
}

impl Freq {
    pub fn of(&self, class: char) -> u64 {
        match class {
            'A' => self.a,
            'B' => self.b,
            _ => self.c,
        }
    }
}

/// A valid item row.
#[derive(Debug, Clone)]
pub struct Item {
    pub item: String,
    pub warehouse: String,
    pub last: Option<Date>,
    /// annual_units * unit_cost at VALUE_SCALE.
    pub value: i128,
}

/// One row of the ABC classification.
#[derive(Debug, Clone)]
pub struct ClassRow {
    pub rank: usize,
    pub item: String,
    pub warehouse: String,
    /// Annual value at VALUE_SCALE.
    pub value: i128,
    /// Cumulative share at 4 decimals (10000 is 1.0000).
    pub cum_share: i128,
    pub class: char,
}

impl ClassRow {
    /// Annual value rounded half up to cents, for example "2400.00".
    pub fn money(&self) -> String {
        let cents = decimal::div_round(self.value, decimal::pow10(VALUE_SCALE - 2), 0);
        decimal::format_scaled(cents, 2)
    }

    pub fn cum_share_text(&self) -> String {
        decimal::format_scaled(self.cum_share, 4)
    }
}

/// A classification row with its count frequency.
#[derive(Debug, Clone)]
pub struct PlanRow {
    pub row: ClassRow,
    pub base_freq: u64,
    pub score: u64,
    pub multiplier: u64,
    pub freq: u64,
    pub interval_days: i64,
    /// Finding rules, sorted and joined with ";".
    pub reasons: String,
}

/// One scheduled count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleRow {
    pub date: Date,
    pub item: String,
    pub warehouse: String,
    pub class: char,
    pub freq: u64,
    pub reason: String,
}

/// Score of one item over all findings files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Score {
    pub score: u64,
    pub rules: BTreeSet<String>,
}

pub fn key_of(item: &str, warehouse: &str) -> Key {
    (item.trim().to_uppercase(), warehouse.trim().to_uppercase())
}

/// Parse a non-negative input number. None when it is bad, negative, or out of range.
fn amount(text: &str) -> Option<i128> {
    let value = decimal::parse_decimal(text)?.at_scale(INPUT_SCALE)?;
    if value < 0 || value >= INPUT_LIMIT {
        None
    } else {
        Some(value)
    }
}

/// Return the valid items and the set of all keys seen. Add ABC001 and ABC005 checks.
pub fn load_items(source: &Source, checks: &mut Vec<Check>) -> Result<(Vec<Item>, HashSet<Key>), UsageError> {
    let table = source.table(&ITEM_COLS)?;
    let col_item = table.column("item");
    let col_warehouse = table.column("warehouse");
    let col_units = table.column("annual_units");
    let col_cost = table.column("unit_cost");
    let col_last = table.column("last_count_date");
    let mut items = Vec::new();
    let mut seen: HashSet<Key> = HashSet::new();
    for (index, row) in table.rows.iter().enumerate() {
        let key = key_of(&cell(row, col_item), &cell(row, col_warehouse));
        let label = format!("{}/{} (line {})", key.0, key.1, index + 2);
        if !seen.insert(key.clone()) {
            checks.push(Check::new("ABC005", "ERROR", format!("duplicate key {}; row ignored", label)));
            continue;
        }
        let units = amount(&cell(row, col_units));
        let cost = amount(&cell(row, col_cost));
        let last_text = cell(row, col_last);
        let blank_date = last_text.trim().is_empty();
        let last = if blank_date { None } else { Date::parse(&last_text) };
        let mut problems: Vec<&str> = Vec::new();
        if units.is_none() {
            problems.push("annual_units");
        }
        if cost.is_none() {
            problems.push("unit_cost");
        }
        if !blank_date && last.is_none() {
            problems.push("last_count_date");
        }
        match (units, cost) {
            (Some(units), Some(cost)) if problems.is_empty() => items.push(Item {
                item: key.0,
                warehouse: key.1,
                last,
                value: units * cost,
            }),
            _ => checks.push(Check::new(
                "ABC001",
                "ERROR",
                format!("bad {} for {}; item skipped", problems.join(", "), label),
            )),
        }
    }
    Ok((items, seen))
}

/// Rank items by annual value and give each a class. Add ABC002 checks.
pub fn classify(items: &[Item], a_cut: &Dec, b_cut: &Dec, checks: &mut Vec<Check>) -> Vec<ClassRow> {
    let mut ordered: Vec<&Item> = items.iter().collect();
    ordered.sort_by(|x, y| {
        y.value
            .cmp(&x.value)
            .then_with(|| x.item.cmp(&y.item))
            .then_with(|| x.warehouse.cmp(&y.warehouse))
    });
    let total: i128 = ordered.iter().map(|it| it.value).sum();
    let mut rows = Vec::new();
    let mut running: i128 = 0;
    for (index, it) in ordered.iter().enumerate() {
        let (class, cum_share) = if total == 0 {
            ('C', 0)
        } else {
            // The class uses the share before this item, so the item that crosses a cut stays high.
            let class = if decimal::ratio_below(running, total, a_cut) {
                'A'
            } else if decimal::ratio_below(running, total, b_cut) {
                'B'
            } else {
                'C'
            };
            (class, decimal::div_round(running + it.value, total, 4))
        };
        if it.value == 0 {
            checks.push(Check::new(
                "ABC002",
                "WARN",
                format!("annual value is 0 for {}/{}; class C", it.item, it.warehouse),
            ));
        }
        running += it.value;
        rows.push(ClassRow {
            rank: index + 1,
            item: it.item.clone(),
            warehouse: it.warehouse.clone(),
            value: it.value,
            cum_share,
            class,
        });
    }
    rows
}

pub fn multiplier_for(score: u64) -> u64 {
    match score {
        0 => 1,
        1..=3 => 2,
        _ => 4,
    }
}

fn severity_weight(severity: &str) -> Option<u64> {
    match severity {
        "high" => Some(3),
        "medium" => Some(2),
        "low" => Some(1),
        _ => None,
    }
}

/// Sum finding weights per item over all files. Each row counts once. Add ABC003 and ABC004 checks.
pub fn score_findings(
    sources: &[Source],
    known: &HashSet<Key>,
    checks: &mut Vec<Check>,
) -> Result<HashMap<Key, Score>, UsageError> {
    let mut result: HashMap<Key, Score> = HashMap::new();
    for source in sources {
        let table = source.table(&FINDING_COLS)?;
        let name = source.file_name();
        let col_rule = table.column("rule");
        let col_severity = table.column("severity");
        let col_item = table.column("item");
        let col_warehouse = table.column("warehouse");
        let col_status = table.column("status");
        for (index, row) in table.rows.iter().enumerate() {
            let line = index + 2;
            let key = key_of(&cell(row, col_item), &cell(row, col_warehouse));
            if !known.contains(&key) {
                checks.push(Check::new(
                    "ABC003",
                    "WARN",
                    format!("{} line {}: {}/{} not in items; ignored", name, line, key.0, key.1),
                ));
                continue;
            }
            let severity = cell(row, col_severity);
            let mut weight = match severity_weight(&severity.trim().to_lowercase()) {
                Some(weight) => weight,
                None => {
                    checks.push(Check::new(
                        "ABC004",
                        "WARN",
                        format!(
                            "{} line {}: unknown severity '{}' for {}/{}; weight 1",
                            name,
                            line,
                            severity.trim(),
                            key.0,
                            key.1
                        ),
                    ));
                    1
                }
            };
            if cell(row, col_status).trim().to_uppercase() == "UNEXPLAINED" {
                weight += 1;
            }
            let rule = cell(row, col_rule).trim().to_string();
            let entry = result.entry(key).or_default();
            entry.score += weight;
            if !rule.is_empty() {
                entry.rules.insert(rule);
            }
        }
    }
    Ok(result)
}

/// Add frequency columns to the classification rows. Add PLN003 checks.
pub fn build_plan(
    classes: &[ClassRow],
    scores: &HashMap<Key, Score>,
    freq: &Freq,
    max_freq: u64,
    checks: &mut Vec<Check>,
) -> Vec<PlanRow> {
    let empty = Score::default();
    let mut plan = Vec::new();
    for row in classes {
        let key: Key = (row.item.clone(), row.warehouse.clone());
        let found = scores.get(&key).unwrap_or(&empty);
        let multiplier = multiplier_for(found.score);
        let base_freq = freq.of(row.class);
        let final_freq = max_freq.min(base_freq.saturating_mul(multiplier));
        let rules: Vec<String> = found.rules.iter().cloned().collect();
        if multiplier > 1 {
            let listed = if rules.is_empty() { "none".to_string() } else { rules.join(", ") };
            checks.push(Check::new(
                "PLN003",
                "INFO",
                format!(
                    "{}/{} multiplier x{} (score {}); rules: {}",
                    row.item, row.warehouse, multiplier, found.score, listed
                ),
            ));
        }
        plan.push(PlanRow {
            row: row.clone(),
            base_freq,
            score: found.score,
            multiplier,
            freq: final_freq,
            interval_days: (365 / final_freq) as i64,
            reasons: rules.join(";"),
        });
    }
    plan
}

fn class_order(class: char) -> u8 {
    match class {
        'A' => 0,
        'B' => 1,
        _ => 2,
    }
}

/// Build the day-by-day schedule. Return the rows (sorted by date, item, warehouse)
/// and the number of items still due at the end. Add PLN001 and PLN002 checks.
pub fn build_schedule(
    plan: &[PlanRow],
    items: &[Item],
    start: Date,
    weeks: u64,
    capacity: usize,
    checks: &mut Vec<Check>,
) -> (Vec<ScheduleRow>, usize) {
    let last: HashMap<Key, Option<Date>> = items
        .iter()
        .map(|it| ((it.item.clone(), it.warehouse.clone()), it.last))
        .collect();
    // due[i] is the next due date of plan[i].
    let mut due: Vec<Date> = Vec::new();
    for p in plan {
        let key: Key = (p.row.item.clone(), p.row.warehouse.clone());
        let next = match last.get(&key) {
            Some(Some(date)) => date.add_days(p.interval_days),
            _ => start,
        };
        if next < start {
            checks.push(Check::new(
                "PLN001",
                "WARN",
                format!("{}/{} overdue at start (due {})", p.row.item, p.row.warehouse, next),
            ));
        }
        due.push(next);
    }
    let horizon = (weeks as i64) * 7;
    let mut rows: Vec<ScheduleRow> = Vec::new();
    for offset in 0..horizon {
        let day = start.add_days(offset);
        if day.weekday() >= 5 {
            continue;
        }
        let mut ready: Vec<usize> = (0..plan.len()).filter(|&i| due[i] <= day).collect();
        // Priority: days late (more first), multiplier (higher first), class, item, warehouse.
        ready.sort_by(|&x, &y| {
            day.days_since(due[y])
                .cmp(&day.days_since(due[x]))
                .then_with(|| plan[y].multiplier.cmp(&plan[x].multiplier))
                .then_with(|| class_order(plan[x].row.class).cmp(&class_order(plan[y].row.class)))
                .then_with(|| plan[x].row.item.cmp(&plan[y].row.item))
                .then_with(|| plan[x].row.warehouse.cmp(&plan[y].row.warehouse))
        });
        for &i in ready.iter().take(capacity) {
            let p = &plan[i];
            let late = day.days_since(due[i]);
            let reason = if late > 0 {
                format!("overdue {}d", late)
            } else if p.multiplier > 1 {
                format!("uplift x{} (score {})", p.multiplier, p.score)
            } else {
                format!("class {}", p.row.class)
            };
            rows.push(ScheduleRow {
                date: day,
                item: p.row.item.clone(),
                warehouse: p.row.warehouse.clone(),
                class: p.row.class,
                freq: p.freq,
                reason,
            });
            due[i] = day.add_days(p.interval_days);
        }
    }
    let end = start.add_days(horizon - 1);
    let backlog = due.iter().filter(|&&d| d <= end).count();
    if backlog > 0 {
        checks.push(Check::new(
            "PLN002",
            "WARN",
            format!("{} item(s) still due at end of horizon ({}) and not scheduled", backlog, end),
        ));
    }
    rows.sort_by(|x, y| {
        x.date
            .cmp(&y.date)
            .then_with(|| x.item.cmp(&y.item))
            .then_with(|| x.warehouse.cmp(&y.warehouse))
    });
    (rows, backlog)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM_HEAD: &str = "item,warehouse,description,annual_units,unit_cost,last_count_date\n";
    const FIND_HEAD: &str = "rule,name,severity,item,warehouse,lot,status\n";

    /// rows: (item, warehouse, units, cost, last_count_date)
    fn items_source(rows: &[(&str, &str, &str, &str, &str)]) -> Source {
        let mut text = ITEM_HEAD.to_string();
        for r in rows {
            text.push_str(&format!("{},{},desc,{},{},{}\n", r.0, r.1, r.2, r.3, r.4));
        }
        Source::new("items.csv", &text)
    }

    /// rows: (rule, severity, item, warehouse, status)
    fn findings_source(name: &str, rows: &[(&str, &str, &str, &str, &str)]) -> Source {
        let mut text = FIND_HEAD.to_string();
        for r in rows {
            text.push_str(&format!("{},n,{},{},{},,{}\n", r.0, r.1, r.2, r.3, r.4));
        }
        Source::new(name, &text)
    }

    fn cut(text: &str) -> Dec {
        decimal::parse_decimal(text).unwrap()
    }

    struct Outcome {
        classes: Vec<ClassRow>,
        plan: Vec<PlanRow>,
        rows: Vec<ScheduleRow>,
        backlog: usize,
        checks: Vec<Check>,
    }

    fn pipeline_with(
        item_rows: &[(&str, &str, &str, &str, &str)],
        finds: &[Vec<(&str, &str, &str, &str, &str)>],
        start: &str,
        weeks: u64,
        capacity: usize,
        freq: Freq,
        max_freq: u64,
        cuts: (&str, &str),
    ) -> Outcome {
        let mut checks = Vec::new();
        let (items, known) = load_items(&items_source(item_rows), &mut checks).unwrap();
        let classes = classify(&items, &cut(cuts.0), &cut(cuts.1), &mut checks);
        let sources: Vec<Source> = finds
            .iter()
            .enumerate()
            .map(|(i, rows)| findings_source(&format!("f{}.csv", i), rows))
            .collect();
        let scores = score_findings(&sources, &known, &mut checks).unwrap();
        let plan = build_plan(&classes, &scores, &freq, max_freq, &mut checks);
        let start = Date::parse(start).unwrap();
        let (rows, backlog) = build_schedule(&plan, &items, start, weeks, capacity, &mut checks);
        Outcome {
            classes,
            plan,
            rows,
            backlog,
            checks,
        }
    }

    fn pipeline(item_rows: &[(&str, &str, &str, &str, &str)], capacity: usize) -> Outcome {
        pipeline_with(item_rows, &[], "2026-03-02", 2, capacity, Freq::default(), 52, ("0.80", "0.95"))
    }

    fn codes(checks: &[Check]) -> Vec<&'static str> {
        checks.iter().map(|c| c.code).collect()
    }

    fn classes_of(out: &Outcome) -> String {
        out.classes.iter().map(|r| r.class).collect()
    }

    fn blanks(n: usize) -> Vec<(String, &'static str, &'static str, &'static str, &'static str)> {
        (0..n).map(|i| (format!("I{:02}", i), "W1", "10", "1", "")).collect()
    }

    fn as_refs<'a>(rows: &'a [(String, &'static str, &'static str, &'static str, &'static str)]) -> Vec<(&'a str, &'a str, &'a str, &'a str, &'a str)> {
        rows.iter().map(|r| (r.0.as_str(), r.1, r.2, r.3, r.4)).collect()
    }

    #[test]
    fn value_sort_and_tiebreak() {
        let out = pipeline(&[("B", "W2", "10", "1", ""), ("B", "W1", "10", "1", ""), ("A", "W1", "10", "1", ""), ("Z", "W1", "20", "1", "")], 5);
        let order: Vec<String> = out.classes.iter().map(|r| format!("{}/{}", r.item, r.warehouse)).collect();
        assert_eq!(order, vec!["Z/W1", "A/W1", "B/W1", "B/W2"]);
        let ranks: Vec<usize> = out.classes.iter().map(|r| r.rank).collect();
        assert_eq!(ranks, vec![1, 2, 3, 4]);
    }

    #[test]
    fn cut_item_stays_in_high_class() {
        let out = pipeline_with(&[("X", "W1", "60", "1", ""), ("Y", "W1", "40", "1", "")], &[], "2026-03-02", 2, 5, Freq::default(), 52, ("0.5", "0.95"));
        assert_eq!(classes_of(&out), "AB");
        assert_eq!(out.classes[0].cum_share_text(), "0.6000");
    }

    #[test]
    fn cum_share_rounds_half_up() {
        let out = pipeline(&[("X", "W1", "10001", "1", ""), ("Y", "W1", "9999", "1", "")], 5);
        let shares: Vec<String> = out.classes.iter().map(|r| r.cum_share_text()).collect();
        assert_eq!(shares, vec!["0.5001", "1.0000"]);
    }

    #[test]
    fn zero_total_gives_all_c() {
        let out = pipeline(&[("X", "W1", "0", "1", ""), ("Y", "W1", "5", "0", "")], 5);
        assert_eq!(classes_of(&out), "CC");
        assert_eq!(out.classes[0].cum_share_text(), "0.0000");
        assert_eq!(codes(&out.checks).iter().filter(|c| **c == "ABC002").count(), 2);
    }

    #[test]
    fn custom_cuts() {
        let rows = [("X", "W1", "50", "1", ""), ("Y", "W1", "30", "1", ""), ("Z", "W1", "20", "1", "")];
        let out = pipeline_with(&rows, &[], "2026-03-02", 2, 5, Freq::default(), 52, ("0.5", "0.8"));
        assert_eq!(classes_of(&out), "ABC");
        assert_eq!(classes_of(&pipeline(&rows, 5)), "AAB");
    }

    #[test]
    fn money_rounds_half_up() {
        let out = pipeline(&[("X", "W1", "3", "0.335", ""), ("Y", "W1", "1e3", "2.40", "")], 5);
        let money: Vec<String> = out.classes.iter().map(|r| r.money()).collect();
        assert_eq!(money, vec!["2400.00", "1.01"]);
    }

    #[test]
    fn weights_unexplained_and_two_runs() {
        let mut checks = Vec::new();
        let (_, known) = load_items(&items_source(&[("X", "W1", "10", "1", ""), ("Y", "W1", "10", "1", ""), ("Z", "W1", "10", "1", "")]), &mut checks).unwrap();
        let run1 = findings_source("a.csv", &[("R1", "high", "X", "W1", "UNEXPLAINED"), ("R1", "medium", "Y", "W1", "EXPLAINED_PENDING"), ("R1", "low", "Z", "W1", "unexplained")]);
        let run2 = findings_source("b.csv", &[("R2", "low", "X", "W1", "EXPLAINED")]);
        let scores = score_findings(&[run1, run2], &known, &mut checks).unwrap();
        let get = |item: &str| scores.get(&key_of(item, "W1")).unwrap().score;
        assert_eq!((get("X"), get("Y"), get("Z")), (5, 2, 2));
        let rules: Vec<String> = scores.get(&key_of("X", "W1")).unwrap().rules.iter().cloned().collect();
        assert_eq!(rules, vec!["R1", "R2"]);
        assert!(checks.is_empty());
    }

    #[test]
    fn multiplier_bands() {
        let bands: Vec<u64> = [0, 1, 3, 4, 9].iter().map(|&s| multiplier_for(s)).collect();
        assert_eq!(bands, vec![1, 2, 2, 4, 4]);
    }

    #[test]
    fn max_freq_cap() {
        let finds = vec![vec![("R1", "high", "X", "W1", "UNEXPLAINED")]];
        let rows = [("X", "W1", "10", "1", "")];
        let out = pipeline_with(&rows, &finds, "2026-03-02", 2, 5, Freq::default(), 52, ("0.80", "0.95"));
        assert_eq!((out.plan[0].freq, out.plan[0].interval_days), (48, 7));
        let out = pipeline_with(&rows, &finds, "2026-03-02", 2, 5, Freq::default(), 24, ("0.80", "0.95"));
        assert_eq!((out.plan[0].freq, out.plan[0].interval_days), (24, 15));
    }

    #[test]
    fn interval_days_floor() {
        let rows = [("A", "W1", "800", "1", ""), ("B", "W1", "150", "1", ""), ("C", "W1", "50", "1", "")];
        let days: Vec<i64> = pipeline(&rows, 5).plan.iter().map(|p| p.interval_days).collect();
        assert_eq!(days, vec![30, 91, 365]);
        let freq = Freq { a: 48, b: 24, c: 1 };
        let out = pipeline_with(&rows, &[], "2026-03-02", 2, 5, freq, 52, ("0.80", "0.95"));
        let days: Vec<i64> = out.plan.iter().map(|p| p.interval_days).collect();
        assert_eq!(days, vec![7, 15, 365]);
    }

    #[test]
    fn unknown_severity_and_unknown_item() {
        let mut checks = Vec::new();
        let (_, known) = load_items(&items_source(&[("X", "W1", "10", "1", "")]), &mut checks).unwrap();
        let run = findings_source("dir/f.csv", &[("R1", "critical", "X", "W1", "UNEXPLAINED"), ("R1", "high", "NOPE", "W1", "UNEXPLAINED"), ("R1", "low", " x ", " w1", "EXPLAINED")]);
        let scores = score_findings(&[run], &known, &mut checks).unwrap();
        assert_eq!(scores.get(&key_of("X", "W1")).unwrap().score, 3);
        assert_eq!(scores.len(), 1);
        assert_eq!(codes(&checks), vec!["ABC004", "ABC003"]);
        assert_eq!(checks[1].text, "f.csv line 3: NOPE/W1 not in items; ignored");
    }

    #[test]
    fn schedule_skips_weekends() {
        let rows = blanks(10);
        let out = pipeline_with(&as_refs(&rows), &[], "2026-03-06", 1, 1, Freq::default(), 52, ("0.80", "0.95"));
        let days: BTreeSet<String> = out.rows.iter().map(|r| r.date.to_string()).collect();
        let days: Vec<String> = days.into_iter().collect();
        assert_eq!(days, vec!["2026-03-06", "2026-03-09", "2026-03-10", "2026-03-11", "2026-03-12"]);
    }

    #[test]
    fn capacity_and_carry_forward() {
        let rows = blanks(4);
        let out = pipeline(&as_refs(&rows), 2);
        let first: Vec<&ScheduleRow> = out.rows.iter().filter(|r| r.date.to_string() == "2026-03-02").collect();
        let second: Vec<&ScheduleRow> = out.rows.iter().filter(|r| r.date.to_string() == "2026-03-03").collect();
        assert_eq!((first.len(), second.len()), (2, 2));
        assert!(second.iter().all(|r| r.reason == "overdue 1d"));
        let distinct: HashSet<String> = first.iter().chain(second.iter()).map(|r| r.item.clone()).collect();
        assert_eq!(distinct.len(), 4);
    }

    #[test]
    fn priority_overdue_first() {
        let out = pipeline(&[("HI", "W1", "1000", "1", ""), ("LO", "W1", "1", "1", "2025-01-01")], 1);
        let row = &out.rows[0];
        assert_eq!((row.date.to_string(), row.item.as_str(), row.class), ("2026-03-02".to_string(), "LO", 'C'));
        assert_eq!(row.reason, "overdue 60d");
    }

    #[test]
    fn priority_class_then_multiplier() {
        let out = pipeline(&[("C1", "W1", "50", "1", ""), ("A1", "W1", "800", "1", ""), ("B1", "W1", "150", "1", "")], 1);
        let first: Vec<&str> = out.rows.iter().take(3).map(|r| r.item.as_str()).collect();
        assert_eq!(first, vec!["A1", "B1", "C1"]);
        assert_eq!(out.rows[0].reason, "class A");
        let finds = vec![vec![("R1", "high", "LOWC", "W1", "UNEXPLAINED")]];
        let out = pipeline_with(&[("HIA", "W1", "1000", "1", ""), ("LOWC", "W1", "1", "1", "")], &finds, "2026-03-02", 2, 1, Freq::default(), 52, ("0.80", "0.95"));
        assert_eq!((out.rows[0].item.as_str(), out.rows[0].reason.as_str()), ("LOWC", "uplift x4 (score 4)"));
    }

    #[test]
    fn repeat_after_interval_and_horizon_end() {
        let out = pipeline_with(&[("X", "W1", "10", "1", "")], &[], "2026-03-02", 6, 1, Freq::default(), 52, ("0.80", "0.95"));
        let dates: Vec<String> = out.rows.iter().map(|r| r.date.to_string()).collect();
        assert_eq!(dates, vec!["2026-03-02", "2026-04-01"]);
        let finds = vec![vec![("R1", "high", "X", "W1", "UNEXPLAINED")]];
        let out = pipeline_with(&[("X", "W1", "10", "1", "")], &finds, "2026-03-02", 1, 1, Freq::default(), 52, ("0.80", "0.95"));
        assert_eq!(out.rows.len(), 1); // next due 2026-03-09 is outside
        assert!(!codes(&out.checks).contains(&"PLN001"));
    }

    #[test]
    fn pln001_and_pln002() {
        let out = pipeline(&[("X", "W1", "10", "1", "2025-01-01"), ("Y", "W1", "10", "1", ""), ("Z", "W1", "10", "1", "2026-03-01")], 5);
        let pln001: Vec<&Check> = out.checks.iter().filter(|c| c.code == "PLN001").collect();
        assert_eq!(pln001.len(), 1);
        assert!(pln001[0].text.starts_with("X/W1 "));
        let rows = blanks(7);
        let out = pipeline_with(&as_refs(&rows), &[], "2026-03-06", 1, 1, Freq::default(), 52, ("0.80", "0.95"));
        assert_eq!(out.backlog, 2);
        let pln002: Vec<&Check> = out.checks.iter().filter(|c| c.code == "PLN002").collect();
        assert_eq!(pln002.len(), 1);
        assert_eq!(pln002[0].text, "2 item(s) still due at end of horizon (2026-03-12) and not scheduled");
        let rows = blanks(2);
        assert_eq!(pipeline(&as_refs(&rows), 5).backlog, 0);
    }

    #[test]
    fn pln003_lists_sorted_rules() {
        let finds = vec![vec![("REC002", "low", "X", "W1", "EXPLAINED"), ("REC001", "low", "X", "W1", "EXPLAINED")]];
        let out = pipeline_with(&[("X", "W1", "10", "1", ""), ("Y", "W1", "10", "1", "")], &finds, "2026-03-02", 2, 5, Freq::default(), 52, ("0.80", "0.95"));
        let texts: Vec<&Check> = out.checks.iter().filter(|c| c.code == "PLN003").collect();
        assert_eq!(texts.len(), 1);
        assert!(texts[0].text.ends_with("rules: REC001, REC002"));
        assert_eq!(out.plan[0].reasons, "REC001;REC002");
    }

    #[test]
    fn abc001_bad_numbers_and_dates() {
        let mut checks = Vec::new();
        let rows = [("X", "W1", "-5", "1", ""), ("Y", "W1", "5", "NaN", ""), ("Z", "W1", "", "1", ""), ("D", "W1", "5", "1", "2026-13-45"), ("E", "W1", "5", "1", "03/01/2026"), ("OK", "W1", "5", "1", "")];
        let (items, _) = load_items(&items_source(&rows), &mut checks).unwrap();
        assert_eq!(codes(&checks), vec!["ABC001"; 5]);
        assert!(checks.iter().all(|c| c.is_error()));
        assert_eq!(items.len(), 1);
        assert_eq!(checks[0].text, "bad annual_units for X/W1 (line 2); item skipped");
    }

    #[test]
    fn abc005_duplicate_key_after_trim_and_case() {
        let mut checks = Vec::new();
        let (items, known) = load_items(&items_source(&[("DEMO-1", "W1", "5", "1", ""), (" demo-1 ", "w1", "9", "1", "")]), &mut checks).unwrap();
        assert_eq!(codes(&checks), vec!["ABC005"]);
        assert_eq!((items.len(), known.len()), (1, 1));
    }

    #[test]
    fn missing_column_is_usage_error() {
        let mut checks = Vec::new();
        let source = Source::new("bad.csv", "item,warehouse,annual_units\nX,W1,5\n");
        let err = load_items(&source, &mut checks).unwrap_err();
        assert!(err.0.contains("unit_cost"));
        assert_eq!(Source::new("a\\b/c.csv", "").file_name(), "c.csv");
    }
}
