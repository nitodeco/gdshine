use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use gdshine_formatter::FormatError;
use gdshine_linter::Source;
use gdshine_syntax::SyntaxError;

use crate::diagnostics::{Problem, plural, render_problems};
use crate::files::{self, Outcomes, ShaderFile};
use crate::includes::{CachedIncludes, is_include};
use crate::{EXIT_CODE_ERROR, EXIT_CODE_FAILURE};

#[derive(Args)]
pub struct FormatArgs {
	/// Files or directories to format. Defaults to the current directory. Pass `-` to format standard input to
	/// standard output.
	paths: Vec<PathBuf>,

	/// Don't write anything; list the files that would change and fail if there are any.
	#[arg(long)]
	check: bool,
}

enum FormatOutcome {
	Unchanged,
	Changed,
	/// The shader is valid, but only parses after preprocessing.
	Skipped,
	Failed(String),
	/// The file could not be read or written.
	Unreachable(String),
}

pub fn run(arguments: &FormatArgs) -> ExitCode {
	if matches!(arguments.paths.as_slice(), [path] if path.as_os_str() == "-") {
		return format_stdin(arguments.check);
	}

	let workspace = match files::discover(&arguments.paths) {
		Ok(workspace) => workspace,
		Err(message) => {
			anstream::eprintln!("error: {message}");
			return ExitCode::from(EXIT_CODE_ERROR);
		}
	};

	let includes = CachedIncludes::default();
	let Outcomes {
		results: outcomes,
		errors,
	} = workspace.map_files(|file| format_file(file, arguments.check, &includes));

	let mut output = String::new();
	let mut changed_count = 0_usize;
	let mut skipped_count = 0_usize;
	let mut failed_count = 0_usize;
	let mut has_unreachable_files = false;
	for (path, outcome) in &outcomes {
		match outcome {
			FormatOutcome::Unchanged => {}
			FormatOutcome::Skipped => {
				skipped_count += 1;
				let _ = writeln!(
					output,
					"Skipped {}: its code is only complete after preprocessing",
					path.display()
				);
			}
			FormatOutcome::Changed => {
				changed_count += 1;
				if arguments.check {
					let _ = writeln!(output, "Would reformat {}", path.display());
				}
			}
			FormatOutcome::Failed(message) => {
				failed_count += 1;
				output.push_str(message);
			}
			FormatOutcome::Unreachable(message) => {
				failed_count += 1;
				has_unreachable_files = true;
				output.push_str(message);
			}
		}
	}

	let file_count = outcomes.len();
	let unchanged_count = file_count - changed_count - skipped_count - failed_count;
	let changed_summary = if arguments.check {
		format!(
			"{changed_count} {} would be reformatted",
			plural(changed_count, "file", "files")
		)
	} else {
		format!("{changed_count} {} reformatted", plural(changed_count, "file", "files"))
	};
	let skipped_summary = if skipped_count > 0 {
		format!(", {skipped_count} skipped")
	} else {
		String::new()
	};
	let failed_summary = if failed_count > 0 {
		format!(", {failed_count} could not be formatted")
	} else {
		String::new()
	};
	anstream::println!(
		"{output}{changed_summary}, {unchanged_count} already formatted{skipped_summary}{failed_summary}."
	);

	for error in &errors {
		anstream::eprintln!("error: {error}");
	}

	let has_failed = failed_count > 0 || (arguments.check && changed_count > 0);
	if has_unreachable_files || !errors.is_empty() {
		ExitCode::from(EXIT_CODE_ERROR)
	} else if has_failed {
		ExitCode::from(EXIT_CODE_FAILURE)
	} else {
		ExitCode::SUCCESS
	}
}

/// Formats standard input to standard output, for editors. With `--check`, prints nothing and fails if it would change.
fn format_stdin(is_check_only: bool) -> ExitCode {
	let mut source = String::new();
	if let Err(error) = std::io::stdin().read_to_string(&mut source) {
		anstream::eprintln!("error: could not read standard input: {error}");
		return ExitCode::from(EXIT_CODE_ERROR);
	}

	match gdshine_formatter::format(&source) {
		Ok(formatted) if is_check_only => {
			if formatted == source {
				ExitCode::SUCCESS
			} else {
				ExitCode::from(EXIT_CODE_FAILURE)
			}
		}
		Ok(formatted) => match std::io::stdout().write_all(formatted.as_bytes()) {
			Ok(()) => ExitCode::SUCCESS,
			Err(error) => {
				anstream::eprintln!("error: could not write standard output: {error}");
				ExitCode::from(EXIT_CODE_ERROR)
			}
		},
		Err(FormatError::Syntax(errors)) => {
			let stdin_path = Path::new("<stdin>");
			anstream::eprint!(
				"{}",
				render_problems(stdin_path, &source, errors.iter().map(Problem::from))
			);
			ExitCode::from(EXIT_CODE_FAILURE)
		}
		Err(FormatError::ChangedMeaning) => {
			anstream::eprintln!("error: formatting standard input would change its meaning. This is a bug in gdshine.");
			ExitCode::from(EXIT_CODE_FAILURE)
		}
	}
}

/// What stops a shader that doesn't parse as written from compiling, if anything does: macros and conditionals can
/// make it whole.
fn compile_errors(file: &ShaderFile, source: &str, includes: &CachedIncludes) -> Vec<SyntaxError> {
	gdshine_linter::check(&Source {
		name: &file.canonical_path.to_string_lossy(),
		text: source,
		resolver: includes,
		is_include: is_include(&file.path),
	})
	.syntax_errors
}

fn format_file(file: &ShaderFile, is_check_only: bool, includes: &CachedIncludes) -> FormatOutcome {
	let path = file.path.as_path();
	let source = match fs::read_to_string(path) {
		Ok(source) => source,
		Err(error) => {
			return FormatOutcome::Unreachable(format!("error: could not read {}: {error}\n\n", path.display()));
		}
	};

	match gdshine_formatter::format(&source) {
		Ok(formatted) if formatted == source => FormatOutcome::Unchanged,
		Ok(formatted) => {
			if is_check_only {
				return FormatOutcome::Changed;
			}

			match fs::write(path, formatted) {
				Ok(()) => FormatOutcome::Changed,
				Err(error) => {
					FormatOutcome::Unreachable(format!("error: could not write {}: {error}\n\n", path.display()))
				}
			}
		}
		Err(FormatError::Syntax(_)) => {
			let errors = compile_errors(file, &source, includes);
			if errors.is_empty() {
				FormatOutcome::Skipped
			} else {
				FormatOutcome::Failed(render_problems(path, &source, errors.iter().map(Problem::from)))
			}
		}
		Err(FormatError::ChangedMeaning) => FormatOutcome::Failed(format!(
			"error: formatting {} would change its meaning, so it was left alone. This is a bug in gdshine.\n\n",
			path.display()
		)),
	}
}
