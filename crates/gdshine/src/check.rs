use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use gdshine_linter::{Diagnostic, Rule, Source};
use gdshine_syntax::SyntaxError;
use rayon::prelude::*;

use crate::diagnostics::{Problem, plural, render_problems};
use crate::includes::{self, FileIncludes};
use crate::{EXIT_CODE_ERROR, EXIT_CODE_FAILURE, files};

#[derive(Args)]
pub struct CheckArgs {
	/// Files or directories to check. Defaults to the current directory.
	paths: Vec<PathBuf>,
}

enum CheckOutcome {
	Checked {
		source: String,
		syntax_errors: Vec<SyntaxError>,
		diagnostics: Vec<Diagnostic>,
	},
	Unreadable(std::io::Error),
}

/// Parses a shader and, if it has no syntax errors, checks it with the enabled rules.
fn check_source(path: &Path, source: String, enabled_rules: &[Rule]) -> CheckOutcome {
	let parsed = gdshine_syntax::parse(&source);
	let syntax_errors = parsed.errors().to_vec();
	let diagnostics = if syntax_errors.is_empty() {
		let name = includes::shader_name(path);
		let shader = Source {
			name: &name,
			text: &source,
			resolver: &FileIncludes,
			is_include: includes::is_include(path),
		};
		gdshine_linter::check(&parsed.syntax(), &shader)
			.into_iter()
			.filter(|diagnostic| enabled_rules.contains(&diagnostic.rule))
			.collect()
	} else {
		Vec::new()
	};

	CheckOutcome::Checked {
		source,
		syntax_errors,
		diagnostics,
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
			} => {
				failing_file_count += 1;
				problem_count += syntax_errors.len() + diagnostics.len();
				let problems = syntax_errors
					.iter()
					.map(Problem::from)
					.chain(diagnostics.iter().map(Problem::from));
				anstream::print!("{}", render_problems(path, source, problems));
			}
			CheckOutcome::Unreadable(error) => {
				failing_file_count += 1;
				problem_count += 1;
				anstream::println!("error: could not read {}: {error}\n", path.display());
			}
		}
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
