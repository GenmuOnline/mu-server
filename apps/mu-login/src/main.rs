//! Serves the world list to the clients. See the README for how to run it.

use std::path::PathBuf;
use std::process::ExitCode;

use mu_login::args::{Args, USAGE};
use mu_login::{command, program};
use runtime::Console;
use tokio::runtime::Runtime;

fn main() -> ExitCode {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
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

async fn run(config: PathBuf) -> ExitCode {
    match program::run(config, Console::standard(command::COMMANDS, "mu-login")).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
