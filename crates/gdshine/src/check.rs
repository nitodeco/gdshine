use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Args;
use gdshine_linter::{Diagnostic, IncludeResolver, Report, Rule, Source};
use gdshine_syntax::SyntaxError;

use crate::diagnostics::{OutputFormat, Problem, plural, render, render_file_error};
use crate::files::{self, Outcomes, ShaderFile};
use crate::includes::{self, CachedIncludes, FileIncludes};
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
}

/// How to check the files of one run.
struct CheckContext<'a> {
	enabled_rules: &'a [Rule],
	output_format: OutputFormat,
	is_fixing: bool,
	resolver: &'a (dyn IncludeResolver + Sync),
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

fn file_error(context: &CheckContext, path: &Path, message: &str) -> FileReport {
	FileReport {
		output: render_file_error(context.output_format, path, message),
		problem_count: 1,
		fixed_count: 0,
		is_unchecked: true,
	}
}

/// Checks one file, after applying safe fixes and writing them back if asked to.
fn check_file(context: &CheckContext, file: &ShaderFile) -> FileReport {
	let path = file.path.as_path();
	let original = match fs::read_to_string(path) {
		Ok(original) => original,
		Err(error) => return file_error(context, path, &format!("could not read {}: {error}", path.display())),
	};
	let name = file.canonical_path.to_string_lossy();
	let is_include = includes::is_include(path);

	let (source, fixed_count) = if context.is_fixing {
		let (fixed, fixed_count) = fix_text(&name, is_include, &original, context.enabled_rules, context.resolver);
		if fixed == original {
			(original, 0)
		} else if let Err(error) = fs::write(path, &fixed) {
			return file_error(context, path, &format!("could not write {}: {error}", path.display()));
		} else {
			(fixed, fixed_count)
		}
	} else {
		(original, 0)
	};

	let (syntax_errors, diagnostics) = check_text(&name, is_include, &source, context.enabled_rules, context.resolver);
	let problems = syntax_errors
		.iter()
		.map(Problem::from)
		.chain(diagnostics.iter().map(Problem::from));

	FileReport {
		output: render(context.output_format, path, &source, problems),
		problem_count: syntax_errors.len() + diagnostics.len(),
		fixed_count,
		is_unchecked: false,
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
	// Fixing changes files that others include, so nothing read can be kept.
	let cached_includes = CachedIncludes::default();
	let context = CheckContext {
		enabled_rules: &enabled_rules,
		output_format: arguments.output_format,
		is_fixing: arguments.fix,
		resolver: if arguments.fix { &FileIncludes } else { &cached_includes },
	};

	let Outcomes { results, errors } = workspace.map_files(|file| check_file(&context, file));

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
