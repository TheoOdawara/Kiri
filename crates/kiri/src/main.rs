//! The `kiri` binary: the interactive interface by default, and `kiri acp` for IDEs.

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use kiri_core::session::Engine;

#[derive(Parser)]
#[command(name = "kiri", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Speaks the Agent Client Protocol on stdin and stdout, for an IDE.
    Acp,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match kiri_core::log::start() {
        Ok(warnings) => warnings.iter().for_each(|warning| eprintln!("{warning}")),
        Err(cause) => {
            eprintln!("{cause}");
            return ExitCode::FAILURE;
        }
    }
    let runtime =
        tokio::runtime::Runtime::new().expect("the OS provides threads and an event queue");
    let exit_code = runtime.block_on(async {
        match cli.command {
            Some(Command::Acp) => {
                kiri_core::protocol::serve_stdio(Engine::from_env()).await;
                Ok(())
            }
            None => match Engine::from_env() {
                Ok(engine) => kiri_tui::line_client::run(engine).await,
                Err(cause) => Err(cause.into()),
            },
        }
    });
    // tokio's stdin holds a blocking thread that a normal drop of the runtime would wait for.
    runtime.shutdown_background();
    match exit_code {
        Ok(()) => ExitCode::SUCCESS,
        Err(cause) => {
            eprintln!("{cause}");
            ExitCode::FAILURE
        }
    }
}
