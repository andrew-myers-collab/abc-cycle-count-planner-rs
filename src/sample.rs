//! Synthetic sample files, built into the binary. All names and numbers are fake.

use std::fs;
use std::io;
use std::path::Path;

pub const ITEMS: &str = include_str!("../samples/items.csv");
pub const ITEMS_BAD: &str = include_str!("../samples/items_bad.csv");
pub const FINDINGS_RUN1: &str = include_str!("../samples/findings_run1.csv");
pub const FINDINGS_RUN2: &str = include_str!("../samples/findings_run2.csv");
pub const PLANTED: &str = include_str!("../samples/planted.json");

/// File name and text of each sample file.
pub const FILES: [(&str, &str); 5] = [
    ("findings_run1.csv", FINDINGS_RUN1),
    ("findings_run2.csv", FINDINGS_RUN2),
    ("items.csv", ITEMS),
    ("items_bad.csv", ITEMS_BAD),
    ("planted.json", PLANTED),
];

/// Write the sample files to `dir`. Make the folder when it does not exist.
pub fn write_all(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for &(name, text) in FILES.iter() {
        // Keep LF line ends on every platform.
        fs::write(dir.join(name), text.replace("\r\n", "\n"))?;
    }
    Ok(())
}
