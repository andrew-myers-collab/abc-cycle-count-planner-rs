//! Command line tests: exit codes, output files, formats, sample files, and the demo binary.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use cycleplan::csvtext::parse_records;

const ITEM_HEAD: &str = "item,warehouse,description,annual_units,unit_cost,last_count_date\n";
const FIND_HEAD: &str = "rule,name,severity,item,warehouse,lot,status,wms_qty,erp_qty,drift,explained,residual,message\n";

fn run(list: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = list.iter().map(|s| s.to_string()).collect();
    let mut out = String::new();
    let mut err = String::new();
    let code = cycleplan::cli::run(&args, &mut out, &mut err);
    (code, out, err)
}

/// A temporary folder that is removed at the end of the test.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!("cycleplan-rs-{}-{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("make temp folder");
        TempDir(path)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }

    /// rows: (item, warehouse, units, cost, last_count_date)
    fn items(&self, name: &str, rows: &[(&str, &str, &str, &str, &str)]) -> String {
        let mut text = ITEM_HEAD.to_string();
        for r in rows {
            text.push_str(&format!("{},{},desc,{},{},{}\n", r.0, r.1, r.2, r.3, r.4));
        }
        let path = self.path(name);
        fs::write(&path, text).expect("write items");
        path
    }

    /// rows: (rule, severity, item, warehouse, status)
    fn findings(&self, name: &str, rows: &[(&str, &str, &str, &str, &str)]) -> String {
        let mut text = FIND_HEAD.to_string();
        for r in rows {
            text.push_str(&format!("{},n,{},{},{},,{},1,2,-1,0,-1,m\n", r.0, r.1, r.2, r.3, r.4));
        }
        let path = self.path(name);
        fs::write(&path, text).expect("write findings");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read_csv(path: &str) -> Vec<Vec<String>> {
    parse_records(&fs::read_to_string(path).expect("read csv"))
}

fn three_items(dir: &TempDir) -> String {
    dir.items("items.csv", &[("A1", "W1", "800", "1", ""), ("B1", "W1", "150", "1", "2026-01-05"), ("C1", "W2", "50", "1", "")])
}

#[test]
fn classification_csv_columns() {
    let dir = TempDir::new("class-cols");
    let items = three_items(&dir);
    let out = dir.path("o");
    assert_eq!(run(&["classify", "--items", items.as_str(), "--out", out.as_str()]).0, 0);
    let rows = read_csv(&dir.path("o/classification.csv"));
    assert_eq!(rows[0], vec!["rank", "item", "warehouse", "annual_value", "cum_share", "class"]);
    assert_eq!(rows[1], vec!["1", "A1", "W1", "800.00", "0.8000", "A"]);
}

#[test]
fn plan_csv_columns() {
    let dir = TempDir::new("plan-cols");
    let items = three_items(&dir);
    let out = dir.path("o");
    assert_eq!(run(&["plan", "--items", items.as_str(), "--out", out.as_str()]).0, 0);
    let rows = read_csv(&dir.path("o/plan.csv"));
    assert_eq!(rows[0].len(), 12);
    assert_eq!(rows[0][6..].to_vec(), vec!["base_freq", "score", "multiplier", "freq", "interval_days", "reasons"]);
    assert_eq!(rows[1][6..].to_vec(), vec!["12", "0", "1", "12", "30", ""]);
}

#[test]
fn schedule_csv_sorted() {
    let dir = TempDir::new("sched-sorted");
    let items = three_items(&dir);
    let out = dir.path("o");
    let (code, _, _) = run(&["schedule", "--items", items.as_str(), "--start", "2026-03-02", "--weeks", "8", "--capacity", "1", "--out", out.as_str()]);
    assert_eq!(code, 0);
    let rows = read_csv(&dir.path("o/schedule.csv"));
    assert_eq!(rows[0], vec!["date", "item", "warehouse", "class", "freq", "priority_reason"]);
    let keys: Vec<(String, String, String)> = rows[1..].iter().map(|r| (r[0].clone(), r[1].clone(), r[2].clone())).collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert!(keys.len() > 3);
    assert_eq!(keys, sorted);
}

#[test]
fn formats_csv_md_and_bad_format() {
    let dir = TempDir::new("formats");
    let items = three_items(&dir);
    assert!(run(&["classify", "--items", items.as_str(), "--format", "csv"]).1.starts_with("rank,item,warehouse"));
    assert!(run(&["classify", "--items", items.as_str(), "--format", "md"]).1.starts_with("| rank | item |"));
    assert_eq!(run(&["classify", "--items", items.as_str(), "--format", "xml"]).0, 2);
}

#[test]
fn bad_cuts_exit_2() {
    let dir = TempDir::new("cuts");
    let items = dir.items("items.csv", &[("X", "W1", "1", "1", "")]);
    for (a, b) in [("0.9", "0.5"), ("0", "0.5"), ("0.5", "1.5"), ("0.5", "0.5"), ("abc", "0.9")] {
        let (code, _, err) = run(&["classify", "--items", items.as_str(), "--a-cut", a, "--b-cut", b]);
        assert_eq!(code, 2, "{} {}", a, b);
        assert!(err.starts_with("error: "), "{}", err);
    }
    assert_eq!(run(&["classify", "--items", items.as_str(), "--a-cut", "0.5", "--b-cut", "1"]).0, 0);
}

#[test]
fn exit_1_on_error_checks() {
    let dir = TempDir::new("exit1");
    fs::write(dir.path("items_bad.csv"), cycleplan::sample::ITEMS_BAD).expect("write");
    let bad = dir.path("items_bad.csv");
    let (code, _, err) = run(&["plan", "--items", bad.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("ABC005 ERROR"));
    let negative = dir.items("neg.csv", &[("X", "W1", "-1", "1", "")]);
    assert_eq!(run(&["classify", "--items", negative.as_str()]).0, 1);
    let good = dir.items("good.csv", &[("X", "W1", "5", "1", "")]);
    assert_eq!(run(&["classify", "--items", good.as_str()]).0, 0);
}

#[test]
fn exit_2_missing_column() {
    let dir = TempDir::new("missing-col");
    let bad = dir.path("bad.csv");
    fs::write(&bad, "item,warehouse,annual_units\nX,W1,5\n").expect("write");
    let (code, _, err) = run(&["classify", "--items", bad.as_str()]);
    assert_eq!(code, 2);
    assert!(err.starts_with("error: "));
    assert!(err.contains("unit_cost"));
    let good = dir.items("good.csv", &[("X", "W1", "5", "1", "")]);
    let bad_find = dir.path("f.csv");
    fs::write(&bad_find, "rule,item\nR1,X\n").expect("write");
    assert_eq!(run(&["plan", "--items", good.as_str(), "--findings", bad_find.as_str()]).0, 2);
}

#[test]
fn exit_2_other_errors() {
    let dir = TempDir::new("exit2");
    let good = dir.items("good.csv", &[("X", "W1", "5", "1", "")]);
    let missing = dir.path("nope.csv");
    assert_eq!(run(&["classify", "--items", missing.as_str()]).0, 2);
    assert_eq!(run(&["schedule", "--items", good.as_str(), "--start", "2026-02-30", "--capacity", "1"]).0, 2);
    assert_eq!(run(&["schedule", "--items", good.as_str(), "--start", "2026-03-02", "--capacity", "0"]).0, 2);
    assert_eq!(run(&["plan", "--items", good.as_str(), "--freq", "A=0"]).0, 2);
    assert_eq!(run(&["plan", "--items", good.as_str(), "--freq", "D=3"]).0, 2);
    assert_eq!(run(&["nonsense"]).0, 2);
    fs::write(dir.path("latin1.csv"), b"item,warehouse,description,annual_units,unit_cost,last_count_date\nX,W1,\xe9,5,1,\n").expect("write");
    let latin1 = dir.path("latin1.csv");
    assert_eq!(run(&["classify", "--items", latin1.as_str()]).0, 2);
}

#[test]
fn findings_two_files_both_syntaxes() {
    let dir = TempDir::new("two-files");
    let items = dir.items("items.csv", &[("X", "W1", "5", "1", "")]);
    let f1 = dir.findings("a.csv", &[("R1", "high", "X", "W1", "EXPLAINED")]);
    let f2 = dir.findings("b.csv", &[("R2", "low", "X", "W1", "EXPLAINED")]);
    let (_, out, _) = run(&["plan", "--items", items.as_str(), "--findings", f1.as_str(), f2.as_str(), "--format", "csv"]);
    assert_eq!(out.lines().nth(1).unwrap().split(',').nth(7), Some("4"));
    let (_, out, _) = run(&["plan", "--items", items.as_str(), "--findings", f1.as_str(), "--findings", f2.as_str(), "--format", "csv"]);
    assert_eq!(out.lines().nth(1).unwrap().split(',').nth(7), Some("4"));
}

#[test]
fn generate_sample_files() {
    let dir = TempDir::new("gen");
    let out = dir.path("s");
    assert_eq!(run(&["generate-sample", "--out", out.as_str()]).0, 0);
    for name in ["items.csv", "findings_run1.csv", "findings_run2.csv", "items_bad.csv", "planted.json"] {
        assert!(dir.0.join("s").join(name).exists(), "{}", name);
    }
    let items = read_csv(&dir.path("s/items.csv"));
    assert_eq!(items.len(), 61);
    assert_eq!(read_csv(&dir.path("s/findings_run1.csv")).len(), 13);
    assert_eq!(read_csv(&dir.path("s/findings_run2.csv")).len(), 7);
    let warehouses: std::collections::BTreeSet<String> = items[1..].iter().map(|r| r[1].clone()).collect();
    assert_eq!(warehouses.into_iter().collect::<Vec<String>>(), vec!["W1", "W2"]);
}

#[test]
fn planted_items_match() {
    // The same values as samples/planted.json: item key, class, score, freq.
    let planted = [
        ("DEMO-1005/W1", "B", 3, 8),
        ("DEMO-1011/W1", "B", 4, 16),
        ("DEMO-1017/W1", "A", 4, 48),
        ("DEMO-1024/W1", "A", 0, 12),
        ("DEMO-1028/W2", "C", 2, 2),
        ("DEMO-1031/W2", "B", 4, 16),
        ("DEMO-1037/W2", "B", 2, 8),
        ("DEMO-1042/W2", "C", 5, 4),
        ("DEMO-1053/W1", "C", 2, 2),
        ("DEMO-1055/W1", "A", 1, 24),
        ("DEMO-1059/W1", "A", 3, 24),
    ];
    let dir = TempDir::new("planted");
    let out = dir.path("s");
    assert_eq!(run(&["generate-sample", "--out", out.as_str()]).0, 0);
    let items = dir.path("s/items.csv");
    let run1 = dir.path("s/findings_run1.csv");
    let run2 = dir.path("s/findings_run2.csv");
    let (code, text, err) = run(&[
        "plan", "--items", items.as_str(),
        "--findings", run1.as_str(), run2.as_str(),
        "--format", "csv",
    ]);
    assert_eq!(code, 0);
    let rows = parse_records(&text);
    for (key, class, score, freq) in planted.iter() {
        assert!(cycleplan::sample::PLANTED.contains(&format!("\"{}\"", key)), "{}", key);
        let row = rows[1..].iter().find(|r| format!("{}/{}", r[1], r[2]) == *key).expect("planted item in plan");
        assert_eq!((row[5].as_str(), row[7].clone(), row[9].clone()), (*class, score.to_string(), freq.to_string()), "{}", key);
    }
    for class in ["A", "B", "C"] {
        let count = rows[1..].iter().filter(|r| r[5] == class).count();
        let expected = match class {
            "A" => 10,
            "B" => 15,
            _ => 35,
        };
        assert_eq!(count, expected, "class {}", class);
    }
    for code in ["ABC002", "ABC003", "ABC004", "PLN003"] {
        assert!(err.contains(code), "{}", code);
    }
}

#[test]
fn demo_output_shape() {
    let (code, out, _) = run(&["demo"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("A 10 items 80.4% of value\nB 15 items "));
    assert!(out.contains("\nC 35 items "));
    assert!(out.contains("DEMO-1042/W2: class C, score 5, freq 1 -> 4, interval 91 days"));
    assert_eq!(out.lines().last(), Some("Scheduled 46 counts over 8 weeks; backlog at end: 2"));
    assert_eq!(out.lines().filter(|line| line.starts_with("2026-")).count(), 10);
}

#[test]
fn demo_out_is_deterministic() {
    let dir = TempDir::new("demo-out");
    let (d1, d2) = (dir.path("d1"), dir.path("d2"));
    let first = run(&["demo", "--out", d1.as_str()]);
    let second = run(&["demo", "--out", d2.as_str()]);
    assert_eq!((first.0, second.0), (0, 0));
    assert_eq!(first.1, second.1);
    for name in ["classification.csv", "plan.csv", "schedule.csv"] {
        let a = fs::read(dir.0.join("d1").join(name)).expect("read d1");
        let b = fs::read(dir.0.join("d2").join(name)).expect("read d2");
        assert_eq!(a, b, "{}", name);
    }
    assert_eq!(read_csv(&dir.path("d1/schedule.csv")).len(), 47);
}

#[test]
fn binary_demo_matches_golden() {
    let output = Command::new(env!("CARGO_BIN_EXE_cycleplan-cli"))
        .arg("demo")
        .output()
        .expect("run the binary");
    assert_eq!(output.status.code(), Some(0));
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("golden/cases/demo/stdout.txt");
    let expected = fs::read_to_string(golden).expect("read golden").replace("\r\n", "\n");
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

#[test]
fn binary_usage_error_exit_2() {
    let output = Command::new(env!("CARGO_BIN_EXE_cycleplan-cli"))
        .args(["classify", "--format", "xml"])
        .output()
        .expect("run the binary");
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("error: "));
}
