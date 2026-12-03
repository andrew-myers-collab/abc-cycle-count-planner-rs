use std::io::Write;
use std::process;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = String::new();
    let mut err = String::new();
    let code = cycleplan::cli::run(&args, &mut out, &mut err);
    // A closed pipe (for example "| head") is not an error for this tool.
    let _ = std::io::stdout().write_all(out.as_bytes());
    let _ = std::io::stderr().write_all(err.as_bytes());
    process::exit(code);
}
