use super::*;

#[test]
fn names_are_unique_and_schemas_are_objects() {
    let tools = definitions();
    let mut names: Vec<_> = tools.iter().map(|t| t.name.clone()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), tools.len());
    for tool in &tools {
        assert_eq!(
            tool.input_schema.get("type").and_then(|t| t.as_str()),
            Some("object"),
            "{}",
            tool.name
        );
    }
}

/// The tool schemas are a contract with the agents: a change must be on purpose.
/// After a planned change, write the new snapshot with
/// `SOUNDER_UPDATE_SNAPSHOT=1 cargo test tool_schemas_match_snapshot`.
#[test]
fn tool_schemas_match_snapshot() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mcp/tools.snapshot.json");
    let text = serde_json::to_string_pretty(&definitions()).unwrap() + "\n";
    if std::env::var_os("SOUNDER_UPDATE_SNAPSHOT").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let snapshot = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        snapshot == text,
        "The tool schemas changed. Check the change, then update {} (see the test doc).",
        path.display()
    );
}
