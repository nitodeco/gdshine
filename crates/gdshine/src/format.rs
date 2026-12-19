use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Args;
use gdshine_formatter::FormatError;
use rayon::prelude::*;

use crate::diagnostics::{Problem, plural, render_problems};
use crate::{EXIT_CODE_ERROR, EXIT_CODE_FAILURE, files};

#[derive(Args)]
pub struct FormatArgs {
	/// Files or directories to format. Defaults to the current directory.
	paths: Vec<PathBuf>,

	/// Don't write anything; list the files that would change and fail if there are any.
	#[arg(long)]
	check: bool,
}

enum FormatOutcome {
	Unchanged,
	Changed,
	Failed(String),
}

pub fn run(arguments: &FormatArgs) -> ExitCode {
	let shader_files = match files::discover(&arguments.paths) {
		Ok(workspace) => workspace.files,
		Err(message) => {
			anstream::eprintln!("error: {message}");
			return ExitCode::from(EXIT_CODE_ERROR);
		}
	};

	let outcomes: Vec<(PathBuf, FormatOutcome)> = shader_files
		.into_par_iter()
		.map(|path| {
			let outcome = format_file(&path, arguments.check);
			(path, outcome)
		})
		.collect();

	let mut changed_count = 0_usize;
	let mut failed_count = 0_usize;
	for (path, outcome) in &outcomes {
		match outcome {
			FormatOutcome::Unchanged => {}
			FormatOutcome::Changed => {
				changed_count += 1;
				if arguments.check {
					anstream::println!("Would reformat {}", path.display());
				}
			}
			FormatOutcome::Failed(message) => {
				failed_count += 1;
				anstream::print!("{message}");
			}
		}
	}

	let file_count = outcomes.len();
	let unchanged_count = file_count - changed_count - failed_count;
	let changed_summary = if arguments.check {
		format!(
			"{changed_count} {} would be reformatted",
			plural(changed_count, "file", "files")
		)
	} else {
		format!("{changed_count} {} reformatted", plural(changed_count, "file", "files"))
	};
	let failed_summary = if failed_count > 0 {
		format!(", {failed_count} could not be formatted")
	} else {
		String::new()
	};
	anstream::println!("{changed_summary}, {unchanged_count} already formatted{failed_summary}.");

	let has_failed = failed_count > 0 || (arguments.check && changed_count > 0);
	if has_failed {
		ExitCode::from(EXIT_CODE_FAILURE)
	} else {
		ExitCode::SUCCESS
	}
}

fn format_file(path: &PathBuf, is_check_only: bool) -> FormatOutcome {
	let source = match fs::read_to_string(path) {
		Ok(source) => source,
		Err(error) => return FormatOutcome::Failed(format!("error: could not read {}: {error}\n\n", path.display())),
	};

	match gdshine_formatter::format(&source) {
		Ok(formatted) if formatted == source => FormatOutcome::Unchanged,
		Ok(formatted) => {
			if is_check_only {
				return FormatOutcome::Changed;
			}

			match fs::write(path, formatted) {
				Ok(()) => FormatOutcome::Changed,
				Err(error) => FormatOutcome::Failed(format!("error: could not write {}: {error}\n\n", path.display())),
			}
		}
		Err(FormatError::Syntax(errors)) => {
			FormatOutcome::Failed(render_problems(path, &source, errors.iter().map(Problem::from)))
		}
		Err(FormatError::ChangedMeaning) => FormatOutcome::Failed(format!(
			"error: formatting {} would change its meaning, so it was left alone. This is a bug in gdshine.\n\n",
			path.display()
		)),
	}
}
