mod archive_args;
mod archive_command;
mod args;
mod cancel;
mod compare_command;
mod dupes_command;
mod engine;
mod error;
#[cfg(windows)]
mod explorer_menu;
mod hash_command;
mod large;
mod manifest_command;
mod output;
mod profile;
mod scan_command;
#[cfg(windows)]
mod user_path;

use std::process::ExitCode;
use std::time::Instant;

use args::Command;
use cancel::Cancellation;
use error::{CliResult, EXIT_USAGE};

fn main() -> ExitCode {
    // Elevated file-table helper, started by a scan. The same entry point the GUI uses.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--fast-service") {
        std::process::exit(timberstat_engine::fast::service_main(&args[2..]));
    }
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("error: {}", error.message);
            if error.code == EXIT_USAGE {
                eprintln!("try 'timberstat-cli --help'");
            }
            ExitCode::from(error.code)
        }
    }
}

fn run() -> CliResult<u8> {
    let command = args::parse(std::env::args_os().skip(1))?;
    match command {
        Command::Help => {
            output::stdout(args::HELP)?;
            return Ok(error::EXIT_SUCCESS);
        }
        Command::Version => {
            output::stdout(concat!("timberstat-cli ", env!("CARGO_PKG_VERSION"), "\n"))?;
            return Ok(error::EXIT_SUCCESS);
        }
        #[cfg(windows)]
        Command::UserPath(edit) => return user_path::run(edit),
        #[cfg(windows)]
        Command::ExplorerMenu(edit) => return explorer_menu::run(edit),
        _ => {}
    }

    let cancellation = Cancellation::install()?;
    // Whole-command timer: starts before the work and is reported after it, success or failure.
    let started = Instant::now();
    let result = match command {
        Command::Scan {
            roots,
            filters,
            export,
        } => scan_command::run(&roots, &filters, &export, &cancellation),
        Command::Large { root, filters, top } => large::run(&root, &filters, top, &cancellation),
        Command::Hash { file, algorithms } => hash_command::run(&file, &algorithms, &cancellation),
        Command::Dupes {
            root,
            filters,
            export,
        } => dupes_command::run(&root, &filters, &export, &cancellation),
        Command::Compare { before, after } => compare_command::run(&before, &after, &cancellation),
        Command::Profile { name, root } => profile::run(&name, &root, &cancellation),
        Command::Archive(command) => archive_command::run(&command, &cancellation),
        Command::Manifest(command) => manifest_command::run(&command, &cancellation),
        Command::Help | Command::Version => unreachable!("handled before signal setup"),
        #[cfg(windows)]
        Command::UserPath(_) | Command::ExplorerMenu(_) => {
            unreachable!("handled before signal setup")
        }
    };
    eprintln!(
        "{}",
        timberstat_core::timing::line("total", started.elapsed())
    );
    result
}
