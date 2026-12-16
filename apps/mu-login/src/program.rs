//! Wires the configuration, the server and the console together.

use std::future::pending;
use std::path::PathBuf;
use std::sync::Arc;

use protocol::{ClientLayer, Plain};
use runtime::{Command, Limits, Service, Stats, UnknownCommand};
use tokio::io::AsyncBufRead;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

use crate::config::{self, ClientConfig, Config, ConfigError};
use crate::directory::Directory;
use crate::report;
use crate::session::LoginSession;

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("cannot listen on {address}: {source}")]
    Listen {
        address: std::net::SocketAddr,
        source: std::io::Error,
    },
}

type Typed = Result<Command, UnknownCommand>;

struct Program {
    config_path: PathBuf,
    config: Config,
    directory: watch::Sender<Arc<Directory>>,
    stats: Stats,
}

enum Control {
    Continue,
    Stop,
}

/// Runs until `quit`, Ctrl+C or the terminate signal. Without a console the server keeps running.
pub async fn run(config_path: PathBuf, input: impl AsyncBufRead + Unpin + Send + 'static) -> Result<(), StartError> {
    let config = config::load(&config_path)?;
    warn_about_open_files(config.limits.connections);
    let listener = bind(&config).await?;
    let (directory, receiver) = watch::channel(Arc::new(config.directory()));
    let program = Program {
        config_path,
        config,
        directory,
        stats: Stats::default(),
    };
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(start_serving(&program, listener, receiver, shutdown.clone()));
    let (commands_sender, commands) = mpsc::channel(16);
    tokio::spawn(runtime::read_commands(input, commands_sender));
    program.wait_for_the_end(commands).await;
    shutdown.cancel();
    let _ = server.await;
    Ok(())
}

async fn bind(config: &Config) -> Result<TcpListener, StartError> {
    let address = config.client.listen;
    let listener = TcpListener::bind(address)
        .await
        .map_err(|source| StartError::Listen { address, source })?;
    println!(
        "listening on {address} with {} worlds; type `help` for the commands",
        config.worlds.len()
    );
    Ok(listener)
}

fn warn_about_open_files(connections: usize) {
    let allowed = runtime::open_files_limit().and_then(|limit| usize::try_from(limit).ok());
    if let Some(allowed) = allowed.filter(|allowed| *allowed < connections) {
        eprintln!(
            "warning: the system lets this process open {allowed} files and the limit is {connections} connections"
        );
    }
}

fn start_serving(
    program: &Program,
    listener: TcpListener,
    directory: watch::Receiver<Arc<Directory>>,
    shutdown: CancellationToken,
) -> impl Future<Output = ()> + Send + 'static {
    let service = Service {
        layer: layer_for(&program.config.client),
        limits: Limits::from(&program.config.limits),
        stats: program.stats.clone(),
    };
    let launcher = program.config.client.launcher_version;
    runtime::serve(
        listener,
        service,
        move |_| LoginSession::new(directory.clone(), launcher),
        shutdown,
    )
}

#[cfg(feature = "obfuscation")]
fn layer_for(client: &ClientConfig) -> Arc<dyn ClientLayer> {
    if client.obfuscation {
        Arc::new(obfuscation::LoginLayer)
    } else {
        Arc::new(Plain)
    }
}

// The configuration already rejected `obfuscation = true` in a build without it.
#[cfg(not(feature = "obfuscation"))]
fn layer_for(_client: &ClientConfig) -> Arc<dyn ClientLayer> {
    Arc::new(Plain)
}

impl Program {
    async fn wait_for_the_end(&self, commands: mpsc::Receiver<Typed>) {
        let mut commands = Some(commands);
        // Listening for the whole loop, so a signal that arrives during a command is not lost.
        let termination = runtime::termination_requested();
        tokio::pin!(termination);
        loop {
            tokio::select! {
                () = &mut termination => return,
                typed = next_command(&mut commands) => if let Control::Stop = self.handle(typed) {
                    return;
                },
            }
        }
    }

    fn handle(&self, typed: Typed) -> Control {
        match typed {
            Ok(command) => self.execute(command),
            Err(unknown) => {
                println!("{unknown}");
                Control::Continue
            }
        }
    }

    fn execute(&self, command: Command) -> Control {
        match command {
            Command::Worlds => println!("{}", report::describe_worlds(&self.directory.borrow())),
            Command::Status => println!("{}", report::describe_status(&self.stats)),
            Command::Reload => self.reload(),
            Command::Help => println!("{}", report::HELP),
            Command::Quit => return Control::Stop,
        }
        Control::Continue
    }

    fn reload(&self) {
        match config::reload(&self.config_path, &self.config, &self.directory) {
            Ok(report) if report.restart_needed.is_empty() => println!("reloaded: {} worlds", report.worlds),
            Ok(report) => {
                println!(
                    "reloaded: {} worlds; restart to apply {}",
                    report.worlds,
                    report.restart_needed.join(", ")
                );
            }
            Err(error) => eprintln!("the previous list stays: {error}"),
        }
    }
}

/// Waits forever once the console is gone, so that only a signal ends the program.
async fn next_command(commands: &mut Option<mpsc::Receiver<Typed>>) -> Typed {
    if let Some(typed) = receive(commands).await {
        return typed;
    }
    *commands = None;
    pending().await
}

async fn receive(commands: &mut Option<mpsc::Receiver<Typed>>) -> Option<Typed> {
    commands.as_mut()?.recv().await
}
