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
