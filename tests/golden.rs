//! Golden tests: the port must give the same stdout, stderr, and exit code as the
//! original Python tool gave on the same synthetic inputs (see golden/README.md).

use std::fs;
use std::path::{Path, PathBuf};

const CASES: [&str; 10] = [
    "classify_csv",
    "classify_edge",
    "classify_md_cuts",
    "demo",
    "plan_csv",
    "plan_custom_text",
    "plan_dup_key",
    "schedule_csv",
    "schedule_edge_md",
    "schedule_friday",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Read a text file and use LF line ends.
fn read(path: &Path) -> String {
    match fs::read_to_string(path) {
        Ok(text) => text.replace("\r\n", "\n"),
        Err(e) => panic!("cannot read {}: {}", path.display(), e),
    }
}

fn check_case(name: &str) {
    let dir = root().join("golden").join("cases").join(name);
    let args: Vec<String> = read(&dir.join("args.txt"))
        .lines()
        .filter(|line| !line.is_empty())
        .map(|arg| {
            if arg.starts_with("golden/") {
                root().join(arg).to_string_lossy().into_owned()
            } else {
                arg.to_string()
            }
        })
        .collect();
    let mut out = String::new();
    let mut err = String::new();
    let code = cycleplan::cli::run(&args, &mut out, &mut err);
    let expected_code: i32 = read(&dir.join("exit.txt")).trim().parse().expect("exit.txt holds a number");
    assert_eq!(code, expected_code, "exit code of case {}", name);
    assert_eq!(out, read(&dir.join("stdout.txt")), "stdout of case {}", name);
    assert_eq!(err, read(&dir.join("stderr.txt")), "stderr of case {}", name);
}

#[test]
fn golden_case_list_is_complete() {
    let mut found: Vec<String> = fs::read_dir(root().join("golden").join("cases"))
        .expect("golden/cases exists")
        .map(|entry| entry.expect("directory entry").file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    let expected: Vec<String> = CASES.iter().map(|name| name.to_string()).collect();
    assert_eq!(found, expected);
}

#[test]
fn golden_classify_csv() {
    check_case("classify_csv");
}

#[test]
fn golden_classify_edge() {
    check_case("classify_edge");
}

#[test]
fn golden_classify_md_cuts() {
    check_case("classify_md_cuts");
}

#[test]
fn golden_demo() {
    check_case("demo");
}

#[test]
fn golden_plan_csv() {
    check_case("plan_csv");
}

#[test]
fn golden_plan_custom_text() {
    check_case("plan_custom_text");
}

#[test]
fn golden_plan_dup_key() {
    check_case("plan_dup_key");
}

#[test]
fn golden_schedule_csv() {
    check_case("schedule_csv");
}

#[test]
fn golden_schedule_edge_md() {
    check_case("schedule_edge_md");
}

#[test]
fn golden_schedule_friday() {
    check_case("schedule_friday");
}
