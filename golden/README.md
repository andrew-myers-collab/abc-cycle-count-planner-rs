# Golden files

These files come from the original Python tool (`abc-cycle-count-planner`), run on synthetic data.
`tests/golden.rs` runs the port with the same arguments and requires the same stdout, stderr, and exit code.

- `inputs/`: the input files. `items.csv`, `items_bad.csv`, and the two `findings_run*.csv` files are the
  sample data of the original. `items_edge.csv` and `findings_edge.csv` hold edge cases: quoted fields,
  a blank line, `1e3` and ` +40 ` numbers, a bad number, a bad date, a zero value, a duplicate key,
  an unknown severity, an unknown item, and a short row.
- `cases/<name>/args.txt`: the command line, one argument per line. Paths are relative to the repository root.
- `cases/<name>/stdout.txt`, `stderr.txt`, `exit.txt`: the output of the original for these arguments.

The original has no JSON report. Its outputs are tables (text, CSV, Markdown) and check lines, so the
golden files keep those. Line ends are LF.

To make a case again, run the original from the root of this repository with its package on the path:
`python -m cycleplan <arguments from args.txt>`, and save stdout, stderr, and the exit code.
