//! Command line: parse options, run a command, collect stdout, stderr, and the exit code.

use std::fs;
use std::path::Path;

use crate::csvtext;
use crate::date::Date;
use crate::decimal::{self, Dec};
use crate::planner::{self, Check, Freq, Item, PlanRow, Source, UsageError};
use crate::report::{self, Format, CLASS_COLS, PLAN_COLS, SCHEDULE_COLS};
use crate::sample;

const DEMO_START: &str = "2026-03-02";
const DEMO_WEEKS: u64 = 8;
const DEMO_CAPACITY: usize = 6;
/// Cut values are compared at 18 decimals.
const CUT_SCALE: u32 = 18;

pub const USAGE: &str = "usage: cycleplan <command> [options]

commands:
  classify         --items FILE [--a-cut 0.80] [--b-cut 0.95]
  plan             --items FILE [--findings FILE [FILE ...]] [--freq A=12,B=4,C=1]
                   [--max-freq 52] [--a-cut 0.80] [--b-cut 0.95]
  schedule         the plan options, plus --start YYYY-MM-DD --capacity N [--weeks 12]
  generate-sample  --out DIR
  demo             [--out DIR]

classify, plan, and schedule also take --format text|csv|md and --out DIR.
";

const CLASSIFY_OPTS: &[&str] = &["items", "format", "out", "a-cut", "b-cut"];
const PLAN_OPTS: &[&str] = &["items", "format", "out", "a-cut", "b-cut", "findings", "freq", "max-freq"];
const SCHEDULE_OPTS: &[&str] = &[
    "items", "format", "out", "a-cut", "b-cut", "findings", "freq", "max-freq", "start", "weeks", "capacity",
];
const OUT_ONLY: &[&str] = &["out"];

/// Parsed command line options.
#[derive(Debug, Clone)]
pub struct Options {
    pub command: String,
    pub help: bool,
    pub items: Option<String>,
    pub format: Format,
    pub out: Option<String>,
    pub a_cut: Dec,
    pub b_cut: Dec,
    pub findings: Vec<String>,
    pub freq: String,
    pub max_freq: u64,
    pub start: Option<String>,
    pub weeks: u64,
    pub capacity: Option<u64>,
}

impl Options {
    /// Options with the default values.
    pub fn new(command: &str) -> Options {
        Options {
            command: command.to_string(),
            help: false,
            items: None,
            format: Format::Text,
            out: None,
            a_cut: Dec { digits: 80, scale: 2 },
            b_cut: Dec { digits: 95, scale: 2 },
            findings: Vec::new(),
            freq: "A=12,B=4,C=1".to_string(),
            max_freq: 52,
            start: None,
            weeks: 12,
            capacity: None,
        }
    }
}

fn allowed(command: &str) -> Option<&'static [&'static str]> {
    match command {
        "classify" => Some(CLASSIFY_OPTS),
        "plan" => Some(PLAN_OPTS),
        "schedule" => Some(SCHEDULE_OPTS),
        "generate-sample" | "demo" => Some(OUT_ONLY),
        _ => None,
    }
}

fn cut_value(name: &str, text: &str) -> Result<Dec, String> {
    match decimal::parse_decimal(text) {
        Some(dec) if dec.at_scale(CUT_SCALE).is_some() => Ok(dec),
        _ => Err(format!("argument --{}: not a number: {}", name, text)),
    }
}

fn positive_int(name: &str, text: &str) -> Result<u64, String> {
    let digits_only = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    match text.parse::<u64>() {
        Ok(value) if digits_only && value >= 1 => Ok(value),
        _ => Err(format!("argument --{}: must be a positive integer: {}", name, text)),
    }
}

/// Parse the arguments (without the program name). Err holds the message for "error: ...".
pub fn parse_args(args: &[String]) -> Result<Options, String> {
    let command = match args.first() {
        Some(command) => command.clone(),
        None => return Err("the following arguments are required: command".to_string()),
    };
    let mut opts = Options::new(&command);
    if command == "-h" || command == "--help" {
        opts.help = true;
        return Ok(opts);
    }
    let names = match allowed(&command) {
        Some(names) => names,
        None => return Err(format!("argument command: invalid choice: '{}'", command)),
    };
    let mut i = 1;
    while i < args.len() {
        let arg = args[i].clone();
        i += 1;
        if arg == "-h" || arg == "--help" {
            opts.help = true;
            continue;
        }
        if !arg.starts_with("--") {
            return Err(format!("unrecognized arguments: {}", arg));
        }
        let (name, inline) = match arg[2..].find('=') {
            Some(pos) => (arg[2..2 + pos].to_string(), Some(arg[3 + pos..].to_string())),
            None => (arg[2..].to_string(), None),
        };
        if !names.iter().any(|known| *known == name) {
            return Err(format!("unrecognized arguments: {}", arg));
        }
        if name == "findings" {
            // One or more file names, until the next option.
            match inline {
                Some(value) => opts.findings.push(value),
                None => {
                    let first = i;
                    while i < args.len() && !args[i].starts_with('-') {
                        opts.findings.push(args[i].clone());
                        i += 1;
                    }
                    if i == first {
                        return Err("argument --findings: expected at least one argument".to_string());
                    }
                }
            }
            continue;
        }
        let value = match inline {
            Some(value) => value,
            None => {
                if i >= args.len() || args[i].starts_with("--") {
                    return Err(format!("argument --{}: expected one argument", name));
                }
                i += 1;
                args[i - 1].clone()
            }
        };
        match name.as_str() {
            "items" => opts.items = Some(value),
            "format" => {
                opts.format = match Format::parse(&value) {
                    Some(format) => format,
                    None => {
                        return Err(format!(
                            "argument --format: invalid choice: '{}' (choose from 'text', 'csv', 'md')",
                            value
                        ))
                    }
                }
            }
            "out" => opts.out = Some(value),
            "a-cut" => opts.a_cut = cut_value("a-cut", &value)?,
            "b-cut" => opts.b_cut = cut_value("b-cut", &value)?,
            "freq" => opts.freq = value,
            "max-freq" => opts.max_freq = positive_int("max-freq", &value)?,
            "start" => opts.start = Some(value),
            "weeks" => opts.weeks = positive_int("weeks", &value)?,
            "capacity" => opts.capacity = Some(positive_int("capacity", &value)?),
            _ => {}
        }
    }
    if opts.help {
        return Ok(opts);
    }
    let mut missing: Vec<&str> = Vec::new();
    if matches!(command.as_str(), "classify" | "plan" | "schedule") && opts.items.is_none() {
        missing.push("--items");
    }
    if command == "schedule" && opts.start.is_none() {
        missing.push("--start");
    }
    if command == "schedule" && opts.capacity.is_none() {
        missing.push("--capacity");
    }
    if command == "generate-sample" && opts.out.is_none() {
        missing.push("--out");
    }
    if !missing.is_empty() {
        return Err(format!("the following arguments are required: {}", missing.join(", ")));
    }
    Ok(opts)
}

/// Parse "A=12,B=4,C=1". Classes that are not named keep their default.
pub fn parse_freq(text: &str) -> Result<Freq, UsageError> {
    let mut freq = Freq::default();
    for part in text.split(',') {
        let bad = || UsageError(format!("bad --freq entry '{}'; use A=12,B=4,C=1", part));
        let (name, number) = match part.find('=') {
            Some(pos) => (&part[..pos], &part[pos + 1..]),
            None => (part, ""),
        };
        let number = number.trim();
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        let value = match number.parse::<u64>() {
            Ok(value) if value >= 1 => value,
            _ => return Err(bad()),
        };
        match name.trim().to_uppercase().as_str() {
            "A" => freq.a = value,
            "B" => freq.b = value,
            "C" => freq.c = value,
            _ => return Err(bad()),
        }
    }
    Ok(freq)
}

/// Require 0 < a-cut < b-cut <= 1.
pub fn check_cuts(a_cut: &Dec, b_cut: &Dec) -> Result<(), UsageError> {
    let one = decimal::pow10(CUT_SCALE);
    match (a_cut.at_scale(CUT_SCALE), b_cut.at_scale(CUT_SCALE)) {
        (Some(a), Some(b)) if 0 < a && a < b && b <= one => Ok(()),
        _ => Err(UsageError("cut values must satisfy 0 < a-cut < b-cut <= 1".to_string())),
    }
}

fn read_source(path: &str) -> Result<Source, UsageError> {
    let bytes = fs::read(path).map_err(|e| UsageError(format!("cannot read {}: {}", path, e)))?;
    match String::from_utf8(bytes) {
        Ok(text) => Ok(Source {
            path: path.to_string(),
            text,
        }),
        Err(e) => Err(UsageError(format!("cannot read {}: {}", path, e))),
    }
}

fn read_items(opts: &Options) -> Result<Source, UsageError> {
    let path = opts.items.clone().unwrap_or_default();
    read_source(&path)
}

fn read_findings(opts: &Options) -> Result<Vec<Source>, UsageError> {
    let mut sources = Vec::new();
    for path in &opts.findings {
        sources.push(read_source(path)?);
    }
    Ok(sources)
}

fn write_csv(dir: &str, name: &str, cols: &[&str], rows: &[Vec<String>]) -> Result<(), UsageError> {
    let path = Path::new(dir).join(name);
    fs::create_dir_all(dir)
        .and_then(|_| fs::write(&path, csvtext::write(cols, rows)))
        .map_err(|e| UsageError(format!("cannot write {}: {}", path.display(), e)))
}

/// Load, classify, score, and plan. Return the items and the plan rows.
fn plan_from(
    opts: &Options,
    freq: &Freq,
    items_source: &Source,
    finding_sources: &[Source],
    checks: &mut Vec<Check>,
) -> Result<(Vec<Item>, Vec<PlanRow>), UsageError> {
    let (items, known) = planner::load_items(items_source, checks)?;
    let classes = planner::classify(&items, &opts.a_cut, &opts.b_cut, checks);
    let scores = planner::score_findings(finding_sources, &known, checks)?;
    let plan = planner::build_plan(&classes, &scores, freq, opts.max_freq, checks);
    Ok((items, plan))
}

fn cmd_classify(opts: &Options, out: &mut String, checks: &mut Vec<Check>) -> Result<(), UsageError> {
    check_cuts(&opts.a_cut, &opts.b_cut)?;
    let source = read_items(opts)?;
    let (items, _) = planner::load_items(&source, checks)?;
    let classes = planner::classify(&items, &opts.a_cut, &opts.b_cut, checks);
    let rows: Vec<Vec<String>> = classes.iter().map(report::class_cells).collect();
    out.push_str(&report::render(&CLASS_COLS, &rows, opts.format));
    if let Some(dir) = &opts.out {
        write_csv(dir, "classification.csv", &CLASS_COLS, &rows)?;
    }
    Ok(())
}

fn cmd_plan(opts: &Options, out: &mut String, checks: &mut Vec<Check>) -> Result<(), UsageError> {
    check_cuts(&opts.a_cut, &opts.b_cut)?;
    let freq = parse_freq(&opts.freq)?;
    let items_source = read_items(opts)?;
    let finding_sources = read_findings(opts)?;
    let (_, plan) = plan_from(opts, &freq, &items_source, &finding_sources, checks)?;
    let rows: Vec<Vec<String>> = plan.iter().map(report::plan_cells).collect();
    out.push_str(&report::render(&PLAN_COLS, &rows, opts.format));
    if let Some(dir) = &opts.out {
        write_csv(dir, "plan.csv", &PLAN_COLS, &rows)?;
    }
    Ok(())
}

fn parse_start(text: &str) -> Result<Date, UsageError> {
    Date::parse(text).ok_or_else(|| UsageError(format!("bad --start '{}'; use YYYY-MM-DD", text)))
}

fn cmd_schedule(opts: &Options, out: &mut String, checks: &mut Vec<Check>) -> Result<(), UsageError> {
    let start = parse_start(&opts.start.clone().unwrap_or_default())?;
    check_cuts(&opts.a_cut, &opts.b_cut)?;
    let freq = parse_freq(&opts.freq)?;
    let items_source = read_items(opts)?;
    let finding_sources = read_findings(opts)?;
    let (items, plan) = plan_from(opts, &freq, &items_source, &finding_sources, checks)?;
    let capacity = opts.capacity.unwrap_or(1) as usize;
    let (schedule, _) = planner::build_schedule(&plan, &items, start, opts.weeks, capacity, checks);
    let rows: Vec<Vec<String>> = schedule.iter().map(report::schedule_cells).collect();
    out.push_str(&report::render(&SCHEDULE_COLS, &rows, opts.format));
    if let Some(dir) = &opts.out {
        write_csv(dir, "schedule.csv", &SCHEDULE_COLS, &rows)?;
    }
    Ok(())
}

fn cmd_generate_sample(opts: &Options, out: &mut String) -> Result<(), UsageError> {
    let dir = opts.out.clone().unwrap_or_default();
    sample::write_all(Path::new(&dir)).map_err(|e| UsageError(format!("cannot write {}: {}", dir, e)))?;
    out.push_str(&format!("Wrote sample files to {}\n", dir));
    Ok(())
}

/// Share of `part` in `total` as a percent with 1 decimal, rounded half up.
fn percent(part: i128, total: i128) -> String {
    if total == 0 {
        return "0.0".to_string();
    }
    decimal::format_scaled(decimal::div_round(part, total, 3), 1)
}

fn cmd_demo(opts: &Options, out: &mut String, checks: &mut Vec<Check>) -> Result<(), UsageError> {
    let defaults = Options::new("demo");
    let items_source = Source::new("items.csv", sample::ITEMS);
    let finding_sources = vec![
        Source::new("findings_run1.csv", sample::FINDINGS_RUN1),
        Source::new("findings_run2.csv", sample::FINDINGS_RUN2),
    ];
    let start = parse_start(DEMO_START)?;
    let (items, plan) = plan_from(&defaults, &Freq::default(), &items_source, &finding_sources, checks)?;
    let (schedule, backlog) = planner::build_schedule(&plan, &items, start, DEMO_WEEKS, DEMO_CAPACITY, checks);

    let total: i128 = plan.iter().map(|p| p.row.value).sum();
    let mut lines: Vec<String> = Vec::new();
    for class in ['A', 'B', 'C'] {
        let mine: Vec<&PlanRow> = plan.iter().filter(|p| p.row.class == class).collect();
        let part: i128 = mine.iter().map(|p| p.row.value).sum();
        lines.push(format!("{} {} items {}% of value", class, mine.len(), percent(part, total)));
    }
    lines.push(String::new());
    lines.push("Uplifted items:".to_string());
    let mut uplifted: Vec<&PlanRow> = plan.iter().filter(|p| p.multiplier > 1).collect();
    uplifted.sort_by(|x, y| {
        x.row
            .item
            .cmp(&y.row.item)
            .then_with(|| x.row.warehouse.cmp(&y.row.warehouse))
    });
    for p in uplifted {
        lines.push(format!(
            "{}/{}: class {}, score {}, freq {} -> {}, interval {} days",
            p.row.item, p.row.warehouse, p.row.class, p.score, p.base_freq, p.freq, p.interval_days
        ));
    }
    lines.push(String::new());
    lines.push("First 10 schedule rows:".to_string());
    let first: Vec<Vec<String>> = schedule.iter().take(10).map(report::schedule_cells).collect();
    out.push_str(&lines.join("\n"));
    out.push('\n');
    out.push_str(&report::render(&SCHEDULE_COLS, &first, Format::Text));
    out.push('\n');
    out.push_str(&format!(
        "Scheduled {} counts over {} weeks; backlog at end: {}\n",
        schedule.len(),
        DEMO_WEEKS,
        backlog
    ));

    if let Some(dir) = &opts.out {
        let class_rows: Vec<Vec<String>> = plan.iter().map(|p| report::class_cells(&p.row)).collect();
        let plan_rows: Vec<Vec<String>> = plan.iter().map(report::plan_cells).collect();
        let schedule_rows: Vec<Vec<String>> = schedule.iter().map(report::schedule_cells).collect();
        write_csv(dir, "classification.csv", &CLASS_COLS, &class_rows)?;
        write_csv(dir, "plan.csv", &PLAN_COLS, &plan_rows)?;
        write_csv(dir, "schedule.csv", &SCHEDULE_COLS, &schedule_rows)?;
    }
    Ok(())
}

/// Run the command line. Write stdout text to `out` and stderr text to `err`.
/// Return the exit code: 0 done, 1 at least one ERROR check, 2 usage error.
pub fn run(args: &[String], out: &mut String, err: &mut String) -> i32 {
    let opts = match parse_args(args) {
        Ok(opts) => opts,
        Err(message) => {
            err.push_str(&format!("error: {}\n", message));
            return 2;
        }
    };
    if opts.help {
        out.push_str(USAGE);
        return 0;
    }
    let mut checks: Vec<Check> = Vec::new();
    let result = match opts.command.as_str() {
        "classify" => cmd_classify(&opts, out, &mut checks),
        "plan" => cmd_plan(&opts, out, &mut checks),
        "schedule" => cmd_schedule(&opts, out, &mut checks),
        "generate-sample" => cmd_generate_sample(&opts, out),
        _ => cmd_demo(&opts, out, &mut checks),
    };
    if let Err(UsageError(message)) = result {
        err.push_str(&format!("error: {}\n", message));
        return 2;
    }
    for check in &checks {
        err.push_str(&check.line());
        err.push('\n');
    }
    if checks.iter().any(|c| c.is_error()) {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_findings_lists_and_inline_values() {
        let opts = parse_args(&args(&["plan", "--items", "i.csv", "--findings", "a.csv", "b.csv", "--findings=c.csv", "--max-freq=24"])).unwrap();
        assert_eq!(opts.findings, vec!["a.csv", "b.csv", "c.csv"]);
        assert_eq!(opts.max_freq, 24);
        assert_eq!(opts.items.as_deref(), Some("i.csv"));
    }

    #[test]
    fn rejects_bad_options() {
        let cases: [&[&str]; 9] = [
            &[],
            &["nonsense"],
            &["classify"],
            &["classify", "--items", "i.csv", "--format", "xml"],
            &["classify", "--items", "i.csv", "--findings", "f.csv"],
            &["classify", "--items", "i.csv", "--a-cut", "abc"],
            &["schedule", "--items", "i.csv", "--start", "2026-03-02"],
            &["schedule", "--items", "i.csv", "--start", "2026-03-02", "--capacity", "0"],
            &["plan", "--items", "i.csv", "--findings"],
        ];
        for case in cases.iter() {
            assert!(parse_args(&args(case)).is_err(), "{:?}", case);
        }
    }

    #[test]
    fn parse_freq_rules() {
        assert_eq!(parse_freq("A=24, b=6").unwrap(), Freq { a: 24, b: 6, c: 1 });
        for bad in ["A=0", "D=3", "A", "A=x", ""] {
            assert!(parse_freq(bad).is_err(), "{}", bad);
        }
    }

    #[test]
    fn cut_rules() {
        let dec = |t: &str| decimal::parse_decimal(t).unwrap();
        assert!(check_cuts(&dec("0.5"), &dec("1")).is_ok());
        for (a, b) in [("0.9", "0.5"), ("0", "0.5"), ("0.5", "1.5"), ("0.5", "0.5")] {
            assert!(check_cuts(&dec(a), &dec(b)).is_err(), "{} {}", a, b);
        }
    }

    #[test]
    fn percent_rounds_half_up() {
        assert_eq!(percent(804, 1000), "80.4");
        assert_eq!(percent(1, 2000), "0.1"); // 0.05 rounds up
        assert_eq!(percent(0, 0), "0.0");
    }
}
