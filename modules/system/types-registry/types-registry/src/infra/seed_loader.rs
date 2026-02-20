//! Filesystem seed loader for pre-populating the types registry at startup.

use std::path::{Path, PathBuf};

use tracing::{debug, info};

/// Loads GTS entities from JSON files in the given seed directories.
///
/// Each path must be an existing directory. All `*.json` files in each directory
/// (non-recursive) are read, parsed, and returned as JSON objects.
///
/// Files within each directory are loaded in alphabetical order for deterministic behavior.
///
/// # Errors
///
/// Returns an error if:
/// - A path does not exist or cannot be canonicalized
/// - A path is not a directory
/// - A `.json` file cannot be read or parsed
/// - A `.json` file contains a non-object JSON value (e.g., array, string)
pub fn load_seed_entities(seed_paths: &[PathBuf]) -> anyhow::Result<Vec<serde_json::Value>> {
    let mut all_entities = Vec::new();

    for path in seed_paths {
        let entities = load_directory(path)?;
        all_entities.extend(entities);
    }

    info!(total = all_entities.len(), "Finished loading seed entities");
    Ok(all_entities)
}

/// Loads all `*.json` files from a single seed directory.
fn load_directory(path: &Path) -> anyhow::Result<Vec<serde_json::Value>> {
    let canonical = path.canonicalize().map_err(|e| {
        anyhow::anyhow!(
            "Seed path '{}' does not exist or is inaccessible: {e}",
            path.display()
        )
    })?;

    if !canonical.is_dir() {
        anyhow::bail!("Seed path '{}' is not a directory", canonical.display());
    }

    let mut json_files: Vec<PathBuf> = std::fs::read_dir(&canonical)
        .map_err(|e| {
            anyhow::anyhow!(
                "Failed to read seed directory '{}': {e}",
                canonical.display()
            )
        })?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let p = entry.path();
            if p.is_file() && p.extension().is_some_and(|ext| ext == "json") {
                Some(p)
            } else {
                None
            }
        })
        .collect();

    json_files.sort();

    info!(
        directory = %canonical.display(),
        file_count = json_files.len(),
        "Scanning seed directory"
    );

    json_files.iter().map(load_json_file).collect()
}

/// Reads and parses a single JSON file, verifying it contains an object.
fn load_json_file(file_path: &PathBuf) -> anyhow::Result<serde_json::Value> {
    let content = std::fs::read_to_string(file_path).map_err(|e| {
        anyhow::anyhow!("Failed to read seed file '{}': {e}", file_path.display())
    })?;

    let value: serde_json::Value = serde_json::from_str(&content).map_err(|e| {
        anyhow::anyhow!("Failed to parse seed file '{}': {e}", file_path.display())
    })?;

    if !value.is_object() {
        anyhow::bail!(
            "Seed file '{}' must contain a JSON object, found {}",
            file_path.display(),
            value_type_name(&value)
        );
    }

    debug!(file = %file_path.display(), "Loaded seed file");
    Ok(value)
}

fn value_type_name(value: &serde_json::Value) -> &'static str {
    match value {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_seed_paths_returns_empty_vec() {
        let result = load_seed_entities(&[]).unwrap();
        assert!(result.is_empty());
    }

    #[test]
    fn loads_json_files_from_directory() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("a.json"),
            r#"{"$id": "type-a", "name": "A"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("b.json"),
            r#"{"$id": "type-b", "name": "B"}"#,
        )
        .unwrap();

        let result = load_seed_entities(&[dir.path().to_path_buf()]).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0]["$id"], "type-a");
        assert_eq!(result[1]["$id"], "type-b");
    }

    #[test]
    fn non_existent_path_returns_error() {
        let result = load_seed_entities(&[PathBuf::from("/nonexistent/path/xyz")]);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("does not exist"), "unexpected error: {err}");
    }

    #[test]
    fn file_path_not_directory_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("not_a_dir.json");
        std::fs::write(&file_path, r#"{"id": "x"}"#).unwrap();

        let result = load_seed_entities(&[file_path]);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("not a directory"), "unexpected error: {err}");
    }

    #[test]
    fn invalid_json_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("bad.json"), "not valid json {{{").unwrap();

        let result = load_seed_entities(&[dir.path().to_path_buf()]);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("Failed to parse"), "unexpected error: {err}");
    }

    #[test]
    fn non_object_json_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("array.json"), r#"[1, 2, 3]"#).unwrap();

        let result = load_seed_entities(&[dir.path().to_path_buf()]);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("must contain a JSON object"), "unexpected error: {err}");
        assert!(err.contains("array"), "unexpected error: {err}");
    }

    #[test]
    fn non_json_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("readme.txt"), "hello").unwrap();
        std::fs::write(dir.path().join("data.yaml"), "key: val").unwrap();
        std::fs::write(
            dir.path().join("entity.json"),
            r#"{"$id": "only-one"}"#,
        )
        .unwrap();

        let result = load_seed_entities(&[dir.path().to_path_buf()]).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["$id"], "only-one");
    }

    #[test]
    fn files_loaded_in_alphabetical_order() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("c_third.json"),
            r#"{"$id": "third"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("a_first.json"),
            r#"{"$id": "first"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("b_second.json"),
            r#"{"$id": "second"}"#,
        )
        .unwrap();

        let result = load_seed_entities(&[dir.path().to_path_buf()]).unwrap();
        assert_eq!(result.len(), 3);
        assert_eq!(result[0]["$id"], "first");
        assert_eq!(result[1]["$id"], "second");
        assert_eq!(result[2]["$id"], "third");
    }
}
