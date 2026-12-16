// Release builds must not open a console window next to the app. Debug builds
// keep it for log output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod logging;
mod window;

use std::{env, process::ExitCode, time::Instant};

use freephoenix_platform::{AppPaths, attach_parent_console, exit_without_handlers};

use crate::cli::Command;

const VERSION: &str = env!("CARGO_PKG_VERSION");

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

    let success = window::run(started, smoke_test);
    tracing::info!(success, "stopped");
    // Writes the rest of the log file.
    drop(log_guard);
    exit_without_handlers(success)
}
