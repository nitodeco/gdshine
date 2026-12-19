use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use gdshine_formatter::FormatError;
use gdshine_linter::{IncludeResolver, Source};
use gdshine_syntax::SyntaxError;

use crate::cache::{Cache, CacheKind, CacheUpdate, FileStamp, FormatEntry, read_to_string_with_stamp};
use crate::diagnostics::{Problem, plural, render_problems};
use crate::files::{self, Outcomes, ShaderFile};
use crate::includes::{CachedIncludes, RecordingIncludes, is_include};
use crate::{EXIT_CODE_ERROR, EXIT_CODE_FAILURE};

#[derive(Args)]
pub struct FormatArgs {
	/// Files or directories to format. Defaults to the current directory. Pass `-` to format standard input to
	/// standard output.
	paths: Vec<PathBuf>,

	/// Don't write anything; list the files that would change and fail if there are any.
	#[arg(long)]
	check: bool,

	/// Do not read or write the result cache.
	#[arg(long)]
	no_cache: bool,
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

struct FormatResult {
	outcome: FormatOutcome,
	maybe_cache_update: Option<CacheUpdate<FormatEntry>>,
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

	let mut cache = if arguments.no_cache {
		Cache::disabled()
	} else {
		Cache::load(workspace.cache_key(), CacheKind::Format)
	};
	let use_cache = cache.is_enabled();
	let includes = CachedIncludes::default();
	let Outcomes {
		results: mut outcomes,
		errors,
	} = if cache.is_empty() {
		workspace.map_files(|file| format_file(file, arguments.check, use_cache, &includes))
	} else {
		workspace.map_files_cached(
			|file| try_cached_format(&cache, file, arguments.check),
			|file| format_file(file, arguments.check, use_cache, &includes),
		)
	};

	if cache.is_enabled() {
		let updates: Vec<CacheUpdate<FormatEntry>> = outcomes
			.iter_mut()
			.filter_map(|(_, result)| result.maybe_cache_update.take())
			.collect();
		cache.save(updates);
	}

	summarize_and_exit(&outcomes, &errors, arguments.check)
}

fn summarize_and_exit(outcomes: &[(PathBuf, FormatResult)], errors: &[String], is_check_only: bool) -> ExitCode {
	let mut output = String::new();
	let mut changed_count = 0_usize;
	let mut skipped_count = 0_usize;
	let mut failed_count = 0_usize;
	let mut has_unreachable_files = false;
	for (path, result) in outcomes {
		match &result.outcome {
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
				if is_check_only {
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
	let changed_summary = if is_check_only {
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

	for error in errors {
		anstream::eprintln!("error: {error}");
	}

	let has_failed = failed_count > 0 || (is_check_only && changed_count > 0);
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
fn compile_errors(file: &ShaderFile, source: &str, includes: &dyn IncludeResolver) -> Vec<SyntaxError> {
	gdshine_linter::check(&Source {
		name: &file.canonical_path.to_string_lossy(),
		text: source,
		resolver: includes,
		is_include: is_include(&file.path),
	})
	.syntax_errors
}

fn try_cached_format(cache: &Cache<FormatEntry>, file: &ShaderFile, is_check_only: bool) -> Option<FormatResult> {
	let entry = cache.get(&file.path, &file.canonical_path)?;
	let outcome = match entry {
		FormatEntry::Unchanged => FormatOutcome::Unchanged,
		FormatEntry::Skipped => FormatOutcome::Skipped,
		FormatEntry::Changed if is_check_only => FormatOutcome::Changed,
		FormatEntry::Failed { display_path, message } if *display_path == file.path.display().to_string() => {
			FormatOutcome::Failed(message.clone())
		}
		FormatEntry::Changed | FormatEntry::Failed { .. } => return None,
	};
	Some(FormatResult {
		outcome,
		maybe_cache_update: None,
	})
}

fn cache_remove(use_cache: bool, file: &ShaderFile) -> Option<CacheUpdate<FormatEntry>> {
	use_cache
		.then(|| file.canonical_path.to_str().map(str::to_owned))
		.flatten()
		.map(|canonical_path| CacheUpdate::Remove { canonical_path })
}

fn cache_put(
	use_cache: bool,
	file: &ShaderFile,
	maybe_stamp: Option<FileStamp>,
	dependencies: Vec<PathBuf>,
	value: FormatEntry,
) -> Option<CacheUpdate<FormatEntry>> {
	if !use_cache {
		return None;
	}
	let canonical_path = file.canonical_path.to_str()?.to_owned();
	Some(match maybe_stamp {
		Some(stamp) => CacheUpdate::Put {
			canonical_path,
			stamp,
			dependencies,
			value,
		},
		None => CacheUpdate::Remove { canonical_path },
	})
}

fn format_file(file: &ShaderFile, is_check_only: bool, use_cache: bool, includes: &CachedIncludes) -> FormatResult {
	let path = file.path.as_path();
	let (source, maybe_stamp) = if use_cache {
		match read_to_string_with_stamp(path) {
			Ok(read) => read,
			Err(error) => {
				return FormatResult {
					outcome: FormatOutcome::Unreachable(format!(
						"error: could not read {}: {error}\n\n",
						path.display()
					)),
					maybe_cache_update: cache_remove(use_cache, file),
				};
			}
		}
	} else {
		match fs::read_to_string(path) {
			Ok(source) => (source, None),
			Err(error) => {
				return FormatResult {
					outcome: FormatOutcome::Unreachable(format!(
						"error: could not read {}: {error}\n\n",
						path.display()
					)),
					maybe_cache_update: None,
				};
			}
		}
	};

	match gdshine_formatter::format(&source) {
		Ok(formatted) if formatted == source => FormatResult {
			outcome: FormatOutcome::Unchanged,
			maybe_cache_update: cache_put(use_cache, file, maybe_stamp, Vec::new(), FormatEntry::Unchanged),
		},
		Ok(formatted) => {
			if is_check_only {
				return FormatResult {
					outcome: FormatOutcome::Changed,
					maybe_cache_update: cache_put(use_cache, file, maybe_stamp, Vec::new(), FormatEntry::Changed),
				};
			}

			match fs::write(path, formatted) {
				Ok(()) => FormatResult {
					outcome: FormatOutcome::Changed,
					maybe_cache_update: cache_put(
						use_cache,
						file,
						FileStamp::from_path(path),
						Vec::new(),
						FormatEntry::Unchanged,
					),
				},
				Err(error) => FormatResult {
					outcome: FormatOutcome::Unreachable(format!(
						"error: could not write {}: {error}\n\n",
						path.display()
					)),
					maybe_cache_update: cache_remove(use_cache, file),
				},
			}
		}
		Err(FormatError::Syntax(_)) => format_syntax_error(file, &source, maybe_stamp, use_cache, includes),
		Err(FormatError::ChangedMeaning) => FormatResult {
			outcome: FormatOutcome::Failed(format!(
				"error: formatting {} would change its meaning, so it was left alone. This is a bug in gdshine.\n\n",
				path.display()
			)),
			maybe_cache_update: cache_remove(use_cache, file),
		},
	}
}

fn format_syntax_error(
	file: &ShaderFile,
	source: &str,
	maybe_stamp: Option<FileStamp>,
	use_cache: bool,
	includes: &CachedIncludes,
) -> FormatResult {
	let (errors, maybe_dependencies) = if use_cache {
		let recording = RecordingIncludes::new(includes);
		let errors = compile_errors(file, source, &recording);
		(errors, recording.into_dependencies())
	} else {
		(compile_errors(file, source, includes), None)
	};

	if errors.is_empty() {
		let maybe_cache_update = match maybe_dependencies {
			Some(dependencies) => cache_put(use_cache, file, maybe_stamp, dependencies, FormatEntry::Skipped),
			None => cache_remove(use_cache, file),
		};
		return FormatResult {
			outcome: FormatOutcome::Skipped,
			maybe_cache_update,
		};
	}

	let message = render_problems(&file.path, source, errors.iter().map(Problem::from));
	let maybe_cache_update = match maybe_dependencies {
		Some(dependencies) => cache_put(
			use_cache,
			file,
			maybe_stamp,
			dependencies,
			FormatEntry::Failed {
				display_path: file.path.display().to_string(),
				message: message.clone(),
			},
		),
		None => cache_remove(use_cache, file),
	};
	FormatResult {
		outcome: FormatOutcome::Failed(message),
		maybe_cache_update,
	}
}
