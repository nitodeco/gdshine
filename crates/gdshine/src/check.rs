use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Args;
use gdshine_syntax::SyntaxError;
use rayon::prelude::*;

use crate::diagnostics::{plural, render_syntax_errors};
use crate::{EXIT_CODE_ERROR, EXIT_CODE_FAILURE, files};

#[derive(Args)]
pub struct CheckArgs {
	/// Files or directories to check. Defaults to the current directory.
	paths: Vec<PathBuf>,
}

enum CheckOutcome {
	Checked { source: String, errors: Vec<SyntaxError> },
	Unreadable(std::io::Error),
}

pub fn run(arguments: &CheckArgs) -> ExitCode {
	let shader_files = match files::discover(&arguments.paths) {
		Ok(shader_files) => shader_files,
		Err(message) => {
			anstream::eprintln!("error: {message}");
			return ExitCode::from(EXIT_CODE_ERROR);
		}
	};

	let outcomes: Vec<(PathBuf, CheckOutcome)> = shader_files
		.into_par_iter()
		.map(|path| {
			let outcome = match fs::read_to_string(&path) {
				Ok(source) => {
					let errors = gdshine_syntax::parse(&source).errors().to_vec();
					CheckOutcome::Checked { source, errors }
				}
				Err(error) => CheckOutcome::Unreadable(error),
			};
			(path, outcome)
		})
		.collect();

	let mut error_count = 0_usize;
	let mut failing_file_count = 0_usize;
	for (path, outcome) in &outcomes {
		match outcome {
			CheckOutcome::Checked { errors, .. } if errors.is_empty() => {}
			CheckOutcome::Checked { source, errors } => {
				failing_file_count += 1;
				error_count += errors.len();
				anstream::print!("{}", render_syntax_errors(path, source, errors));
			}
			CheckOutcome::Unreadable(error) => {
				failing_file_count += 1;
				error_count += 1;
				anstream::println!("error: could not read {}: {error}\n", path.display());
			}
		}
	}

	let file_count = outcomes.len();
	if error_count == 0 {
		anstream::println!(
			"Checked {file_count} {}, no errors.",
			plural(file_count, "file", "files")
		);
		return ExitCode::SUCCESS;
	}

	anstream::println!(
		"Found {error_count} {} in {failing_file_count} of {file_count} {}.",
		plural(error_count, "error", "errors"),
		plural(file_count, "file", "files"),
	);

	ExitCode::from(EXIT_CODE_FAILURE)
}
