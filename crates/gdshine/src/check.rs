use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use gdshine_linter::{Diagnostic, IncludeResolver, Rule, Source};
use gdshine_syntax::SyntaxError;
use rayon::prelude::*;

use crate::diagnostics::{OutputFormat, Problem, plural, render, render_file_error};
use crate::includes::{self, FileIncludes};
use crate::{EXIT_CODE_ERROR, EXIT_CODE_FAILURE, files};

#[derive(Args)]
pub struct CheckArgs {
	/// Files or directories to check. Defaults to the current directory.
	paths: Vec<PathBuf>,

	/// Fix problems that have a safe fix, such as unused variables and unreachable code, and report the rest.
	#[arg(long)]
	fix: bool,

	/// How to print problems.
	#[arg(long, value_enum, default_value_t)]
	output_format: OutputFormat,
}

/// How many times fixes are applied to one file. Each round can make more fixes possible, such as a variable that
/// only an unused variable's initializer used.
const MAX_FIX_ROUNDS: usize = 8;

enum CheckOutcome {
	Checked {
		source: String,
		syntax_errors: Vec<SyntaxError>,
		diagnostics: Vec<Diagnostic>,
		fixed_count: usize,
	},
	Unreadable(std::io::Error),
	Unwritable(std::io::Error),
}

/// Parses a shader and, if it has no syntax errors, checks it with the enabled rules.
pub fn check_text(
	path: &Path,
	source: &str,
	enabled_rules: &[Rule],
	resolver: &dyn IncludeResolver,
) -> (Vec<SyntaxError>, Vec<Diagnostic>) {
	let parsed = gdshine_syntax::parse(source);
	let syntax_errors = parsed.errors().to_vec();
	if !syntax_errors.is_empty() {
		return (syntax_errors, Vec::new());
	}

	let name = includes::shader_name(path);
	let shader = Source {
		name: &name,
		text: source,
		resolver,
		is_include: includes::is_include(path),
	};
	let diagnostics = gdshine_linter::check(&parsed.syntax(), &shader)
		.into_iter()
		.filter(|diagnostic| enabled_rules.contains(&diagnostic.rule))
		.collect();
	(syntax_errors, diagnostics)
}

/// Applies safe fixes and checks again until none are left. Returns the fixed text and how many problems were fixed.
pub fn fix_text(path: &Path, source: &str, enabled_rules: &[Rule], resolver: &dyn IncludeResolver) -> (String, usize) {
	let mut text = source.to_owned();
	let mut fixed_count = 0;
	for _ in 0..MAX_FIX_ROUNDS {
		let (_, diagnostics) = check_text(path, &text, enabled_rules, resolver);
		let Some(fixed) = gdshine_linter::apply_fixes(&text, &diagnostics) else {
			break;
		};

		fixed_count += diagnostics
			.iter()
			.filter(|diagnostic| diagnostic.maybe_fix.is_some())
			.count();
		text = fixed;
	}
	(text, fixed_count)
}

fn check_source(path: &Path, source: String, enabled_rules: &[Rule]) -> CheckOutcome {
	let (syntax_errors, diagnostics) = check_text(path, &source, enabled_rules, &FileIncludes);
	CheckOutcome::Checked {
		source,
		syntax_errors,
		diagnostics,
		fixed_count: 0,
	}
}

/// Checks a shader after applying safe fixes, and writes it back if it changed.
fn fix_source(path: &Path, original: &str, enabled_rules: &[Rule]) -> CheckOutcome {
	let (fixed, fixed_count) = fix_text(path, original, enabled_rules, &FileIncludes);
	if fixed == original {
		return check_source(path, fixed, enabled_rules);
	}

	if let Err(error) = fs::write(path, &fixed) {
		return CheckOutcome::Unwritable(error);
	}

	let (syntax_errors, diagnostics) = check_text(path, &fixed, enabled_rules, &FileIncludes);
	CheckOutcome::Checked {
		source: fixed,
		syntax_errors,
		diagnostics,
		fixed_count,
	}
}

pub fn run(arguments: &CheckArgs) -> ExitCode {
	let workspace = match files::discover(&arguments.paths) {
		Ok(workspace) => workspace,
		Err(message) => {
			anstream::eprintln!("error: {message}");
			return ExitCode::from(EXIT_CODE_ERROR);
		}
	};
	let enabled_rules = workspace.config.enabled_rules();

	let outcomes: Vec<(PathBuf, CheckOutcome)> = workspace
		.files
		.into_par_iter()
		.map(|path| {
			let outcome = match fs::read_to_string(&path) {
				Ok(source) if arguments.fix => fix_source(&path, &source, &enabled_rules),
				Ok(source) => check_source(&path, source, &enabled_rules),
				Err(error) => CheckOutcome::Unreadable(error),
			};
			(path, outcome)
		})
		.collect();

	let mut problem_count = 0_usize;
	let mut failing_file_count = 0_usize;
	for (path, outcome) in &outcomes {
		match outcome {
			CheckOutcome::Checked {
				syntax_errors,
				diagnostics,
				..
			} if syntax_errors.is_empty() && diagnostics.is_empty() => {}
			CheckOutcome::Checked {
				source,
				syntax_errors,
				diagnostics,
				..
			} => {
				failing_file_count += 1;
				problem_count += syntax_errors.len() + diagnostics.len();
				let problems = syntax_errors
					.iter()
					.map(Problem::from)
					.chain(diagnostics.iter().map(Problem::from));
				anstream::print!("{}", render(arguments.output_format, path, source, problems));
			}
			CheckOutcome::Unreadable(error) => {
				failing_file_count += 1;
				problem_count += 1;
				let message = format!("could not read {}: {error}", path.display());
				anstream::print!("{}", render_file_error(arguments.output_format, path, &message));
			}
			CheckOutcome::Unwritable(error) => {
				failing_file_count += 1;
				problem_count += 1;
				let message = format!("could not write {}: {error}", path.display());
				anstream::print!("{}", render_file_error(arguments.output_format, path, &message));
			}
		}
	}

	let fixed_count: usize = outcomes
		.iter()
		.map(|(_, outcome)| match outcome {
			CheckOutcome::Checked { fixed_count, .. } => *fixed_count,
			_ => 0,
		})
		.sum();
	if fixed_count > 0 {
		anstream::println!("Fixed {fixed_count} {}.", plural(fixed_count, "problem", "problems"));
	}

	let file_count = outcomes.len();
	if problem_count == 0 {
		anstream::println!(
			"Checked {file_count} {}, no problems.",
			plural(file_count, "file", "files")
		);
		return ExitCode::SUCCESS;
	}

	anstream::println!(
		"Found {problem_count} {} in {failing_file_count} of {file_count} {}.",
		plural(problem_count, "problem", "problems"),
		plural(file_count, "file", "files"),
	);

	ExitCode::from(EXIT_CODE_FAILURE)
}
