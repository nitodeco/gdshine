use super::*;

#[test]
fn uses_default_extensions_when_empty() {
	assert_eq!(parse("").expect("empty config is valid"), Config::default());
}

#[test]
fn reads_custom_extensions() {
	let config = parse(r#"extensions = ["clsl", "clslinc"]"#).expect("config is valid");

	assert_eq!(config.extensions, ["clsl", "clslinc"]);
}

#[test]
fn rejects_unknown_settings() {
	assert!(parse("line_width = 80").is_err());
}

#[test]
fn ignores_configured_rules() {
	let config = parse("[lint]\nignore = [\"unused-variable\"]").expect("config is valid");

	assert!(!config.enabled_rules().contains(&Rule::UnusedVariable));
	assert_eq!(config.enabled_rules().len(), Rule::all().count() - 1);
	assert_eq!(config.unknown_rule(), None);
}

#[test]
fn finds_unknown_rules() {
	let config = parse("[lint]\nignore = [\"no-such-rule\"]").expect("config is valid");

	assert_eq!(config.unknown_rule(), Some("no-such-rule"));
}

#[test]
fn reads_extensions_written_with_dot() {
	let config = parse(r#"extensions = [".clsl", "clslinc"]"#).expect("config is valid");

	assert_eq!(config.extensions, ["clsl", "clslinc"]);
}
