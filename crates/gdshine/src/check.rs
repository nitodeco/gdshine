use std::fmt::Write;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Args;
use gdshine_linter::{Diagnostic, IncludeResolver, Report, Rule, Source};
use gdshine_syntax::SyntaxError;

use crate::cache::{Cache, CacheKind, CacheUpdate, CheckEntry, read_to_string_with_stamp};
use crate::diagnostics::{OutputFormat, Problem, plural, render, render_file_error};
use crate::files::{self, Outcomes, ShaderFile};
use crate::includes::{self, CachedIncludes, FileIncludes, RecordingIncludes};
use crate::{EXIT_CODE_ERROR, EXIT_CODE_FAILURE};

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

	/// Do not read or write the result cache.
	#[arg(long)]
	no_cache: bool,
}

/// How many times fixes are applied to one file. Each round can make more fixes possible, such as a variable that
/// only an unused variable's initializer used.
const MAX_FIX_ROUNDS: usize = 8;

/// What checking one file found, ready to print.
#[derive(Default)]
struct FileReport {
	output: String,
	problem_count: usize,
	fixed_count: usize,
	/// Whether the file could not be read or written, so it was not checked.
	is_unchecked: bool,
	maybe_cache_update: Option<CacheUpdate<CheckEntry>>,
}

/// How to check the files of one run.
struct CheckContext<'a> {
	enabled_rules: &'a [Rule],
	enabled_rules_mask: u64,
	output_format: OutputFormat,
	is_fixing: bool,
	use_cache: bool,
	resolver: &'a (dyn IncludeResolver + Sync),
	maybe_cached_includes: Option<&'a CachedIncludes>,
}

fn rules_mask(enabled_rules: &[Rule]) -> u64 {
	let mut mask = 0_u64;
	for (bit, rule) in Rule::all().enumerate() {
		if bit < u64::BITS as usize && enabled_rules.contains(&rule) {
			mask |= 1_u64 << bit;
		}
	}
	mask
}

/// Checks a shader with the enabled rules.
pub fn check_text(
	name: &str,
	is_include: bool,
	source: &str,
	enabled_rules: &[Rule],
	resolver: &dyn IncludeResolver,
) -> (Vec<SyntaxError>, Vec<Diagnostic>) {
	let Report {
		syntax_errors,
		mut diagnostics,
	} = gdshine_linter::check(&Source {
		name,
		text: source,
		resolver,
		is_include,
	});
	diagnostics.retain(|diagnostic| enabled_rules.contains(&diagnostic.rule));

	(syntax_errors, diagnostics)
}

/// Applies safe fixes and checks again until none are left. Returns the fixed text and how many problems were fixed.
pub fn fix_text(
	name: &str,
	is_include: bool,
	source: &str,
	enabled_rules: &[Rule],
	resolver: &dyn IncludeResolver,
) -> (String, usize) {
	let mut text = source.to_owned();
	let mut fixed_count = 0;
	for _ in 0..MAX_FIX_ROUNDS {
		let (_, diagnostics) = check_text(name, is_include, &text, enabled_rules, resolver);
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

fn file_error(context: &CheckContext, file: &ShaderFile, message: &str) -> FileReport {
	let maybe_cache_update = context
		.use_cache
		.then(|| file.canonical_path.to_str().map(str::to_owned))
		.flatten()
		.map(|canonical_path| CacheUpdate::Remove { canonical_path });
	FileReport {
		output: render_file_error(context.output_format, &file.path, message),
		problem_count: 1,
		fixed_count: 0,
		is_unchecked: true,
		maybe_cache_update,
	}
}

fn try_cached_report(cache: &Cache<CheckEntry>, context: &CheckContext, file: &ShaderFile) -> Option<FileReport> {
	let entry = cache.get(&file.path, &file.canonical_path)?;
	if entry.enabled_rules_mask != context.enabled_rules_mask {
		return None;
	}
	if entry.problem_count > 0 {
		if entry.output_format != context.output_format.as_u8() {
			return None;
		}
		if entry.display_path != file.path.display().to_string() {
			return None;
		}
	}

	Some(FileReport {
		output: entry.output.clone(),
		problem_count: entry.problem_count as usize,
		fixed_count: 0,
		is_unchecked: false,
		maybe_cache_update: None,
	})
}

/// Checks one file, after applying safe fixes and writing them back if asked to.
fn check_file(context: &CheckContext, file: &ShaderFile) -> FileReport {
	let path = file.path.as_path();
	let (original, maybe_stamp) = if context.use_cache {
		match read_to_string_with_stamp(path) {
			Ok(read) => read,
			Err(error) => return file_error(context, file, &format!("could not read {}: {error}", path.display())),
		}
	} else {
		match fs::read_to_string(path) {
			Ok(original) => (original, None),
			Err(error) => return file_error(context, file, &format!("could not read {}: {error}", path.display())),
		}
	};
	let name = file.canonical_path.to_string_lossy();
	let is_include = includes::is_include(path);
	if is_include && let Some(cached_includes) = context.maybe_cached_includes {
		cached_includes.seed(&file.canonical_path, &original);
	}

	let (source, fixed_count) = if context.is_fixing {
		let (fixed, fixed_count) = fix_text(&name, is_include, &original, context.enabled_rules, context.resolver);
		if fixed == original {
			(original, 0)
		} else if let Err(error) = fs::write(path, &fixed) {
			return file_error(context, file, &format!("could not write {}: {error}", path.display()));
		} else {
			(fixed, fixed_count)
		}
	} else {
		(original, 0)
	};

	let ((syntax_errors, diagnostics), maybe_dependencies) = if context.use_cache {
		let recording = RecordingIncludes::new(context.resolver);
		let result = check_text(&name, is_include, &source, context.enabled_rules, &recording);
		(result, recording.into_dependencies())
	} else {
		let result = check_text(&name, is_include, &source, context.enabled_rules, context.resolver);
		(result, None)
	};
	let problems = syntax_errors
		.iter()
		.map(Problem::from)
		.chain(diagnostics.iter().map(Problem::from));
	let output = render(context.output_format, path, &source, problems);
	let problem_count = syntax_errors.len() + diagnostics.len();

	let maybe_cache_update = if context.use_cache {
		file.canonical_path.to_str().map(|canonical_path| {
			if let (Some(stamp), Some(dependencies), Ok(count)) =
				(maybe_stamp, maybe_dependencies, u32::try_from(problem_count))
			{
				CacheUpdate::Put {
					canonical_path: canonical_path.to_owned(),
					stamp,
					dependencies,
					value: CheckEntry {
						enabled_rules_mask: context.enabled_rules_mask,
						output_format: context.output_format.as_u8(),
						display_path: if count > 0 {
							path.display().to_string()
						} else {
							String::new()
						},
						problem_count: count,
						output: if count > 0 { output.clone() } else { String::new() },
					},
				}
			} else {
				CacheUpdate::Remove {
					canonical_path: canonical_path.to_owned(),
				}
			}
		})
	} else {
		None
	};

	FileReport {
		output,
		problem_count,
		fixed_count,
		is_unchecked: false,
		maybe_cache_update,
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
	let enabled_rules_mask = rules_mask(&enabled_rules);
	let mut cache = if arguments.no_cache || arguments.fix {
		Cache::disabled()
	} else {
		Cache::load(workspace.cache_key(), CacheKind::Check)
	};
	// Fixing changes files that others include, so nothing read can be kept.
	let cached_includes = CachedIncludes::default();
	let context = CheckContext {
		enabled_rules: &enabled_rules,
		enabled_rules_mask,
		output_format: arguments.output_format,
		is_fixing: arguments.fix,
		use_cache: cache.is_enabled(),
		resolver: if arguments.fix { &FileIncludes } else { &cached_includes },
		maybe_cached_includes: (!arguments.fix).then_some(&cached_includes),
	};

	let Outcomes { mut results, errors } = if cache.is_empty() {
		workspace.map_files(|file| check_file(&context, file))
	} else {
		workspace.map_files_cached(
			|file| try_cached_report(&cache, &context, file),
			|file| check_file(&context, file),
		)
	};

	if cache.is_enabled() {
		let updates: Vec<CacheUpdate<CheckEntry>> = results
			.iter_mut()
			.filter_map(|(_, report)| report.maybe_cache_update.take())
			.collect();
		cache.save(updates);
	}

	let file_count = results.len();
	let failing_file_count = results.iter().filter(|(_, report)| report.problem_count > 0).count();
	let problem_count: usize = results.iter().map(|(_, report)| report.problem_count).sum();
	let fixed_count: usize = results.iter().map(|(_, report)| report.fixed_count).sum();
	let has_unchecked_files = results.iter().any(|(_, report)| report.is_unchecked);

	let mut output: String = results.into_iter().map(|(_, report)| report.output).collect();
	if fixed_count > 0 {
		let _ = writeln!(
			output,
			"Fixed {fixed_count} {}.",
			plural(fixed_count, "problem", "problems")
		);
	}

	if problem_count == 0 {
		let _ = writeln!(
			output,
			"Checked {file_count} {}, no problems.",
			plural(file_count, "file", "files")
		);
	} else {
		let _ = writeln!(
			output,
			"Found {problem_count} {} in {failing_file_count} of {file_count} {}.",
			plural(problem_count, "problem", "problems"),
			plural(file_count, "file", "files"),
		);
	}
	anstream::print!("{output}");

	for error in &errors {
		anstream::eprintln!("error: {error}");
	}

	if has_unchecked_files || !errors.is_empty() {
		ExitCode::from(EXIT_CODE_ERROR)
	} else if problem_count > 0 {
		ExitCode::from(EXIT_CODE_FAILURE)
	} else {
		ExitCode::SUCCESS
	}
}
