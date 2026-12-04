# abc-cycle-count-planner-rs

[![ci](https://github.com/andrew-myers-collab/abc-cycle-count-planner-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/andrew-myers-collab/abc-cycle-count-planner-rs/actions/workflows/ci.yml)

A Rust port of the Python project `abc-cycle-count-planner`. Cycle counting works best when valuable items are counted often and items that keep showing stock differences are counted even more often. This tool classifies items A, B, or C by annual value, raises the count frequency of items that have reconciliation findings, and builds a day-by-day count schedule within a daily capacity. It reads the `findings.csv` format of the sibling `inventory-reconciler` project. The tool never decides a count result. It only proposes which items to count and when.

## Quick start

Rust stable (edition 2021). No dependencies. Synthetic input files are in `samples/`.

```
cargo run --quiet -- demo
cargo run --quiet -- classify --items samples/items.csv
cargo run --quiet -- plan --items samples/items.csv --findings samples/findings_run1.csv samples/findings_run2.csv
cargo run --quiet -- schedule --items samples/items.csv --findings samples/findings_run1.csv samples/findings_run2.csv --start 2026-03-02 --weeks 8 --capacity 6
cargo run --quiet -- generate-sample --out my-samples
cargo test
```

The commands, options, and output formats are the same as in the original: `--format text|csv|md` (default `text`), `--out DIR` (also write `classification.csv`, `plan.csv`, or `schedule.csv`), and for `plan` and `schedule` also `--freq A=12,B=4,C=1`, `--max-freq 52`, `--a-cut 0.80`, and `--b-cut 0.95`. `--findings` takes one or more files. Check messages go to stderr, so `--format csv` output on stdout stays clean.

## Sample output

Output of `cargo run --quiet -- demo` (stdout). It is the same, byte for byte, as the output of the original demo; `tests/golden.rs` checks this.

```
A 10 items 80.4% of value
B 15 items 14.8% of value
C 35 items 4.9% of value

Uplifted items:
DEMO-1005/W1: class B, score 3, freq 4 -> 8, interval 45 days
DEMO-1011/W1: class B, score 4, freq 4 -> 16, interval 22 days
DEMO-1017/W1: class A, score 4, freq 12 -> 48, interval 7 days
DEMO-1028/W2: class C, score 2, freq 1 -> 2, interval 182 days
DEMO-1031/W2: class B, score 4, freq 4 -> 16, interval 22 days
DEMO-1037/W2: class B, score 2, freq 4 -> 8, interval 45 days
DEMO-1042/W2: class C, score 5, freq 1 -> 4, interval 91 days
DEMO-1053/W1: class C, score 2, freq 1 -> 2, interval 182 days
DEMO-1055/W1: class A, score 1, freq 12 -> 24, interval 15 days
DEMO-1059/W1: class A, score 3, freq 12 -> 24, interval 15 days

First 10 schedule rows:
date        item       warehouse  class  freq  priority_reason
2026-03-02  DEMO-1021  W2         A      12    overdue 39d
2026-03-02  DEMO-1022  W2         B      4     class B
2026-03-02  DEMO-1045  W1         C      1     overdue 36d
2026-03-02  DEMO-1046  W1         B      4     overdue 11d
2026-03-02  DEMO-1049  W1         C      1     class C
2026-03-03  DEMO-1055  W1         A      24    uplift x2 (score 1)
2026-03-09  DEMO-1011  W1         B      16    overdue 1d
2026-03-09  DEMO-1017  W1         A      48    overdue 1d
2026-03-09  DEMO-1056  W1         A      12    overdue 2d
2026-03-10  DEMO-1012  W1         A      12    class A

Scheduled 46 counts over 8 weeks; backlog at end: 2
```

First rows of `plan --format csv` on the sample data:

```
rank,item,warehouse,annual_value,cum_share,class,base_freq,score,multiplier,freq,interval_days,reasons
1,DEMO-1039,W2,239998.50,0.2495,A,12,0,1,12,30,
2,DEMO-1024,W1,128611.00,0.3832,A,12,0,1,12,30,
3,DEMO-1055,W1,89290.50,0.4761,A,12,1,2,24,15,REC001
```

## Rules (same as the original)

- `annual_value = annual_units * unit_cost`. Sort by value descending, then item, then warehouse.
- Class A if the cumulative share before the item is below `a-cut`, else B if below `b-cut`, else C. The item that crosses a cut stays in the higher class. A total of 0 makes every item C. `cum_share` includes the item's own value (4 decimals, round half up).
- Finding weight: high 3, medium 2, low 1, other 1 (check `ABC004`); plus 1 when the status is `UNEXPLAINED`. Score 0 gives multiplier 1, 1 to 3 gives 2, 4 or more gives 4. `freq = min(max-freq, base_freq * multiplier)` and `interval_days = floor(365 / freq)`.
- Schedule: `next_due = last_count_date + interval_days` (blank date: the start). Monday to Friday only. Each day takes up to `capacity` items with `next_due <= day`, in this order: days overdue, multiplier, class, item, warehouse. Rows are sorted by date, item, warehouse.
- Checks: `ABC001` ERROR bad number or date, `ABC002` WARN value 0, `ABC003` WARN finding key not in items, `ABC004` WARN unknown severity, `ABC005` ERROR duplicate key, `PLN001` WARN overdue at start, `PLN002` WARN still due at the end of the horizon, `PLN003` INFO multiplier above 1.
- Exit codes: 0 done; 1 at least one ERROR check; 2 usage error, unreadable file, missing column, or bad option (`error: <text>` on stderr).

## Design notes

- No floating point. Input numbers become integers at 6 decimals; annual values are integers at 12 decimals (`i128`). Shares and percents use long division with round half up.
- Dates are day numbers since 1970-01-01, with the civil-date formulas of H. Hinnant. No date crate.
- A small hand-written CSV reader and writer (`src/csvtext.rs`) handles quotes, doubled quotes, CRLF, a byte order mark, blank lines, and short rows like the Python `csv` module does for these files.
- The core (`src/planner.rs`) works on text, not on paths, so the demo runs on the sample files that are built into the binary with `include_str!`.
- `cli::run` returns stdout text, stderr text, and the exit code, so tests call it without a process. Two tests also run the binary.
- Golden tests (`tests/golden.rs`, data in `golden/`) compare stdout, stderr, and exit code with the output of the original for 10 cases. See `golden/README.md`.

## Differences from the original

- `generate-sample` writes the committed sample files that are built into the binary. The original makes them with the Python random generator (seed 42). The files are the same, but the port has no random generator.
- `demo` uses the built-in sample files directly. The original writes them to a temporary folder first. The output is the same.
- The original has no JSON report, so the golden files keep its text, CSV, and Markdown output.
- Numbers: the port accepts at most 6 decimals and values below 1,000,000,000 for `annual_units` and `unit_cost` (other values give `ABC001`). The original accepts any finite decimal. Digit separators (`1_000`) are not accepted. Cut values accept at most 18 decimals.
- The port compares shares with exact fractions. The original divides with 28 significant digits first. Results can differ only when a share is within about 10^-28 of a cut.
- Help text and the wording of usage error messages differ from Python `argparse`. Exit codes are the same.
- An output folder that cannot be written gives exit code 2 with `error:`. The original stops with a Python traceback.

## Limits

- Reads CSV files only. No live system, count entry, or variance posting.
- Item-level plans only. No lot or bin plans, no location routes, no labor planning by person.
- Workdays are Monday to Friday. No holidays or shifts.
- ABC (Pareto) classification and cycle counting are general inventory practice. No standard applies, so none is cited.

All data in this repository is synthetic.

## License

MIT. See [LICENSE](LICENSE).
