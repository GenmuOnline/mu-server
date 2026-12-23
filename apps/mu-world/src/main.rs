//! One game world. See the README for how to run it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use mu_world::args::{Args, USAGE};
use mu_world::program;
use tokio::runtime::Runtime;

fn main() -> ExitCode {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if args.muna_types {
        return print_muna_types(&args.config);
    }
    let runtime = match Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("cannot start the runtime: {error}");
            return ExitCode::FAILURE;
        }
    };
    let code = runtime.block_on(run(args.config));
    // A read of the console may still be waiting for a key, and nothing needs it now.
    runtime.shutdown_background();
    code
}

/// Standard output carries only the declarations, so it can be redirected to a file.
fn print_muna_types(config: &Path) -> ExitCode {
    let printed = program::muna_types(config)
        .map_err(|error| error.to_string())
        .and_then(|types| {
            let mut output = std::io::stdout().lock();
            output.write_all(types.as_bytes()).map_err(|error| error.to_string())
        });
    match printed {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(config: PathBuf) -> ExitCode {
    match program::run(config).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
