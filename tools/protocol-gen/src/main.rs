use std::path::PathBuf;
use std::process::ExitCode;

use protocol_gen::{Mode, run};

const USAGE: &str = "usage: protocol-gen [--check]";

fn main() -> ExitCode {
    let mode = match std::env::args().nth(1).as_deref() {
        None => Mode::Write,
        Some("--check") => Mode::Check,
        Some(_) => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    match run(&root, mode) {
        Ok(changed) if changed.is_empty() || mode == Mode::Write => ExitCode::SUCCESS,
        Ok(changed) => {
            for path in changed {
                eprintln!("would change: {}", path.display());
            }
            eprintln!("run `cargo run -p protocol-gen` and commit the result");
            ExitCode::FAILURE
        }
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}
