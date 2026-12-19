mod check;
mod config;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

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
}

fn main() -> ExitCode {
	match Cli::parse().command {
		Command::Check(arguments) => check::run(&arguments),
	}
}
