use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use annotate_snippets::{AnnotationKind, Level, Renderer, Snippet};
use clap::Args;
use gdshine_syntax::SyntaxError;
use rayon::prelude::*;

use crate::config::{self, Config};

const EXIT_CODE_FAILURE: u8 = 1;
const EXIT_CODE_ERROR: u8 = 2;

#[derive(Args)]
pub struct CheckArgs {
	/// Files or directories to check. Defaults to the current directory.
	paths: Vec<PathBuf>,
}

enum FileOutcome {
	Checked { source: String, errors: Vec<SyntaxError> },
	Unreadable(std::io::Error),
}

struct FileReport {
	path: PathBuf,
	outcome: FileOutcome,
}

pub fn run(arguments: &CheckArgs) -> ExitCode {
	let config = match std::env::current_dir()
		.map_err(|error| error.to_string())
		.and_then(|directory| config::load(&directory).map_err(|error| error.to_string()))
	{
		Ok(config) => config,
		Err(message) => {
			anstream::eprintln!("error: {message}");
			return ExitCode::from(EXIT_CODE_ERROR);
		}
	};

	let roots = if arguments.paths.is_empty() {
		vec![PathBuf::from(".")]
	} else {
		arguments.paths.clone()
	};

	let files = match discover_files(&roots, &config) {
		Ok(files) => files,
		Err(message) => {
			anstream::eprintln!("error: {message}");
			return ExitCode::from(EXIT_CODE_ERROR);
		}
	};

	let reports: Vec<FileReport> = files
		.into_par_iter()
		.map(|path| {
			let outcome = match fs::read_to_string(&path) {
				Ok(source) => {
					let errors = gdshine_syntax::parse(&source).errors().to_vec();
					FileOutcome::Checked { source, errors }
				}
				Err(error) => FileOutcome::Unreadable(error),
			};

			FileReport { path, outcome }
		})
		.collect();

	print_reports(&reports)
}

fn discover_files(roots: &[PathBuf], config: &Config) -> Result<Vec<PathBuf>, String> {
	let mut files = Vec::new();

	for root in roots {
		if root.is_file() {
			files.push(root.clone());
			continue;
		}

		if !root.is_dir() {
			return Err(format!("{} does not exist", root.display()));
		}

		for entry in ignore::WalkBuilder::new(root).build() {
			let entry = entry.map_err(|error| error.to_string())?;
			let is_shader = entry.file_type().is_some_and(|file_type| file_type.is_file())
				&& has_shader_extension(entry.path(), config);
			if is_shader {
				files.push(entry.into_path());
			}
		}
	}

	files.sort();
	files.dedup();

	Ok(files)
}

fn has_shader_extension(path: &Path, config: &Config) -> bool {
	path.extension()
		.and_then(|extension| extension.to_str())
		.is_some_and(|extension| config.extensions.iter().any(|candidate| candidate == extension))
}

fn print_reports(reports: &[FileReport]) -> ExitCode {
	let renderer = Renderer::styled();
	let mut error_count = 0_usize;
	let mut failing_file_count = 0_usize;

	for report in reports {
		let display_path = report.path.display().to_string();
		match &report.outcome {
			FileOutcome::Checked { source, errors } => {
				if errors.is_empty() {
					continue;
				}

				failing_file_count += 1;
				error_count += errors.len();
				let diagnostics_output = errors.iter().fold(String::new(), |mut output, syntax_error| {
					let span = usize::from(syntax_error.range.start())..usize::from(syntax_error.range.end());
					let message = [Level::ERROR.primary_title(&syntax_error.message).element(
						Snippet::source(source.as_str())
							.path(display_path.as_str())
							.annotation(AnnotationKind::Primary.span(span)),
					)];
					let _ = writeln!(output, "{}\n", renderer.render(&message));
					output
				});
				anstream::print!("{diagnostics_output}");
			}
			FileOutcome::Unreadable(error) => {
				failing_file_count += 1;
				error_count += 1;
				anstream::println!("error: could not read {display_path}: {error}\n");
			}
		}
	}

	let file_count = reports.len();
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

fn plural<'a>(count: usize, singular: &'a str, plural: &'a str) -> &'a str {
	if count == 1 { singular } else { plural }
}
