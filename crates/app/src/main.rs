// Release builds must not open a console window next to the app. Debug builds
// keep it for log output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod logging;

use std::{env, process::ExitCode, sync::Arc, time::Instant};

use freephoenix_api::{Endpoints, Files};
use freephoenix_app::{
    VERSION,
    core::{Core, Options},
    window,
};
use freephoenix_auth::{BotSignIn, KeyringStore, MemoryStore, SignIn, TokenStore};
use freephoenix_platform::{AppPaths, attach_parent_console, exit_without_handlers};

use crate::cli::Command;

fn main() -> ExitCode {
    let started = Instant::now();

    let command = match cli::parse(env::args_os().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            attach_parent_console();
            eprintln!("{error}\n\n{}", cli::HELP);
            return ExitCode::from(2);
        }
    };
    let smoke_test = match command {
        Command::Version => {
            attach_parent_console();
            println!("freephoenix {VERSION}");
            return ExitCode::SUCCESS;
        }
        Command::Help => {
            attach_parent_console();
            println!("{}", cli::HELP);
            return ExitCode::SUCCESS;
        }
        Command::SmokeTest => true,
        Command::Run => false,
    };
    if smoke_test {
        attach_parent_console();
    }

    let paths = match AppPaths::prepare() {
        Ok(paths) => paths,
        Err(error) => {
            logging::print_error(&error);
            return ExitCode::FAILURE;
        }
    };
    let log_guard = logging::init(&paths.logs);
    tracing::info!(version = VERSION, mode = ?paths.mode, "starting");

    let sign_in = BotSignIn::default();
    // The smoke test must neither wait for the keyring nor go online.
    let tokens: Arc<dyn TokenStore> = if smoke_test {
        Arc::new(MemoryStore::default())
    } else {
        Arc::new(KeyringStore::new(sign_in.id()))
    };
    let options = Options {
        sign_in,
        tokens,
        cache_directory: paths.cache,
        files: Files::new(&Endpoints::default()),
    };
    let (core, bridge) = match Core::start(options) {
        Ok(started) => started,
        Err(error) => {
            tracing::error!(%error, "cannot start the network threads");
            logging::print_error(&error);
            return ExitCode::FAILURE;
        }
    };

    let success = window::run(bridge, started, smoke_test);
    core.wait_until_stopped();
    tracing::info!(success, "stopped");
    // Writes the rest of the log file.
    drop(log_guard);
    exit_without_handlers(success)
}
