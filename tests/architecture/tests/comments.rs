//! Comments are one line long.

#![allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MARKERS: &[(&str, &str)] = &[
    ("rs", "//"),
    ("js", "//"),
    ("sql", "--"),
    ("sh", "# "),
    ("toml", "# "),
    ("yml", "# "),
];

fn tracked_files(root: &Path) -> Vec<PathBuf> {
    let output = Command::new("git")
        .args(["ls-files", "--cached", "--others", "--exclude-standard"])
        .current_dir(root)
        .output()
        .expect("git must be able to run");
    let listing = String::from_utf8(output.stdout).expect("file names are UTF-8");
    listing
        .lines()
        .map(|line| root.join(line))
        .filter(|path| path.is_file())
        .collect()
}

fn marker_of(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?;
    MARKERS
        .iter()
        .find(|(known, _)| *known == extension)
        .map(|(_, marker)| *marker)
}

fn first_long_comment(text: &str, marker: &str) -> Option<usize> {
    let is_comment: Vec<bool> = text.lines().map(|line| line.trim_start().starts_with(marker)).collect();
    is_comment
        .windows(2)
        .position(|pair| pair == [true, true])
        .map(|index| index + 1)
}

#[test]
fn finds_a_comment_of_two_lines() {
    assert_eq!(first_long_comment("let a = 1;\n// one\n// two\n", "//"), Some(2));
    assert_eq!(first_long_comment("// one\nlet a = 1; // two\n// three\n", "//"), None);
}

#[test]
fn comments_fit_in_one_line() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for path in tracked_files(&root) {
        let Some(marker) = marker_of(&path) else { continue };
        let text = fs::read_to_string(&path).expect("tracked text files can be read");
        if let Some(line) = first_long_comment(&text, marker) {
            panic!("{}:{line}: a comment takes more than one line", path.display());
        }
    }
}
