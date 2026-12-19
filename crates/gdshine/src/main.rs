mod check;
mod config;
mod diagnostics;
mod files;
mod format;
mod includes;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

/// The exit code when shaders have errors or need formatting.
const EXIT_CODE_FAILURE: u8 = 1;
/// The exit code when gdshine itself could not run, such as for an invalid configuration.
const EXIT_CODE_ERROR: u8 = 2;

/// A fast linter and formatter for Godot's shading language.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
	#[command(subcommand)]
	command: Command,
}

#[derive(Subcommand)]
enum Command {
	/// Check shaders for errors.
	Check(check::CheckArgs),
	/// Format shaders in place.
	Format(format::FormatArgs),
}

fn main() -> ExitCode {
	match Cli::parse().command {
		Command::Check(arguments) => check::run(&arguments),
		Command::Format(arguments) => format::run(&arguments),
	}
}

#[cfg(test)]
#[path = "fuzz.test.rs"]
mod fuzz_tests;
