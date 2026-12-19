use clap::Parser;

/// A fast linter and formatter for Godot's shading language.
#[derive(Parser)]
#[command(version, about)]
struct Cli {}

fn main() {
	Cli::parse();
}
