//! Adapts tool input schemas to what the Anthropic Messages API accepts.
//!
//! Anthropic rejects `anyOf`, `oneOf`, and `allOf` at the top level of a tool's
//! `input_schema`. Cursor's own tools use them: Computer Use describes some
//! arguments as a union of object shapes, and one such tool makes every
//! request in the conversation fail with a 400. Other providers accept these
//! schemas, so only the Anthropic request is changed.
//!
//! The union is merged into one object schema. Properties from every branch
//! are kept; a property that differs between branches keeps each variant in a
//! nested `anyOf`, which Anthropic accepts below the top level. A field is
//! required only when every alternative requires it. The tool still validates
//! the full schema when it runs, and the accepted argument sets are added to
//! the description so the model knows which combinations are valid.
use serde_json::{Map, Value};

const UNIONS: [&str; 2] = ["anyOf", "oneOf"];

/// Returns the schema to send as `input_schema`.
pub(super) fn input_schema(schema: &Value) -> Value {
    match schema.as_object() {
        Some(root) if has_top_level_combinator(root) => Value::Object(flatten(root, root, 0)),
        _ => schema.clone(),
    }
}

fn has_top_level_combinator(schema: &Map<String, Value>) -> bool {
    UNIONS
        .iter()
        .chain(std::iter::once(&"allOf"))
        .any(|keyword| schema.get(*keyword).is_some_and(Value::is_array))
}

/// Merges the top-level combinators of `schema` into its own properties.
/// `root` holds the `$defs` that `$ref` branches point to.
fn flatten(
    schema: &Map<String, Value>,
    root: &Map<String, Value>,
    depth: u8,
) -> Map<String, Value> {
    let mut output = schema.clone();
    let all_of = take_branches(&mut output, "allOf", root, depth);
    let mut alternatives = Vec::new();
    for keyword in UNIONS {
        alternatives.extend(take_branches(&mut output, keyword, root, depth));
    }

    let mut properties = output
        .remove("properties")
        .and_then(|value| match value {
            Value::Object(properties) => Some(properties),
            _ => None,
        })
        .unwrap_or_default();
    let mut required = string_list(output.get("required"));

    // Every allOf branch applies, so all of their properties and required
    // fields apply too.
    for branch in &all_of {
        merge_properties(&mut properties, branch);
        for field in string_list(branch.get("required")) {
            if !required.contains(&field) {
                required.push(field);
            }
        }
    }

    // Only one alternative applies, so a field is required only when every
    // alternative requires it.
    if !alternatives.is_empty() {
        for branch in &alternatives {
            merge_properties(&mut properties, branch);
        }
        let mut shared = string_list(alternatives[0].get("required"));
        shared.retain(|field| {
            alternatives[1..]
                .iter()
                .all(|branch| string_list(branch.get("required")).contains(field))
        });
        for field in shared {
            if !required.contains(&field) {
                required.push(field);
            }
        }
        if !output.contains_key("additionalProperties")
            && alternatives
                .iter()
                .all(|branch| branch.get("additionalProperties") == Some(&Value::Bool(false)))
        {
            output.insert("additionalProperties".into(), Value::Bool(false));
        }
        if let Some(note) = alternatives_note(&alternatives) {
            let description = match output.get("description").and_then(Value::as_str) {
                Some(existing) if !existing.trim().is_empty() => format!("{existing}\n\n{note}"),
                _ => note,
            };
            output.insert("description".into(), Value::String(description));
        }
    }

    output.insert("type".into(), Value::String("object".into()));
    output.insert("properties".into(), Value::Object(properties));
    if required.is_empty() {
        output.remove("required");
    } else {
        output.insert(
            "required".into(),
            Value::Array(required.into_iter().map(Value::String).collect()),
        );
    }
    output
}

/// Removes `keyword` from `schema` and returns its object branches, with
/// `$ref`s resolved and nested top-level combinators already merged.
fn take_branches(
    schema: &mut Map<String, Value>,
    keyword: &str,
    root: &Map<String, Value>,
    depth: u8,
) -> Vec<Map<String, Value>> {
    let Some(Value::Array(branches)) = schema.remove(keyword) else {
        return Vec::new();
    };
    branches
        .iter()
        .filter_map(|branch| resolve(branch, root))
        // Tool arguments are always an object; other branch types cannot match.
        .filter(|branch| {
            branch.get("type").is_none_or(|kind| {
                kind == "object"
                    || kind
                        .as_array()
                        .is_some_and(|kinds| kinds.iter().any(|kind| kind == "object"))
            })
        })
        .map(|branch| {
            if depth < 8 && has_top_level_combinator(&branch) {
                flatten(&branch, root, depth + 1)
            } else {
                branch
            }
        })
        .collect()
}

fn resolve(branch: &Value, root: &Map<String, Value>) -> Option<Map<String, Value>> {
    let branch = branch.as_object()?;
    let Some(reference) = branch.get("$ref").and_then(Value::as_str) else {
        return Some(branch.clone());
    };
    let (container, name) = reference
        .strip_prefix("#/$defs/")
        .map(|name| ("$defs", name))
        .or_else(|| {
            reference
                .strip_prefix("#/definitions/")
                .map(|name| ("definitions", name))
        })?;
    let mut target = root.get(container)?.get(name)?.as_object()?.clone();
    // Keywords written next to a $ref still apply.
    for (key, value) in branch {
        if key != "$ref" {
            target.insert(key.clone(), value.clone());
        }
    }
    Some(target)
}

fn merge_properties(properties: &mut Map<String, Value>, branch: &Map<String, Value>) {
    let Some(branch_properties) = branch.get("properties").and_then(Value::as_object) else {
        return;
    };
    for (name, schema) in branch_properties {
        match properties.get_mut(name) {
            None => {
                properties.insert(name.clone(), schema.clone());
            }
            Some(existing) if existing == schema => {}
            Some(existing) => {
                let mut variants = match existing.as_object() {
                    Some(object) if object.len() == 1 => object
                        .get("anyOf")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_else(|| vec![existing.clone()]),
                    _ => vec![existing.clone()],
                };
                if !variants.contains(schema) {
                    variants.push(schema.clone());
                }
                *existing = serde_json::json!({ "anyOf": variants });
            }
        }
    }
}

/// Describes which fields each alternative requires, when they differ.
fn alternatives_note(alternatives: &[Map<String, Value>]) -> Option<String> {
    let sets = alternatives
        .iter()
        .map(|branch| string_list(branch.get("required")))
        .collect::<Vec<_>>();
    if sets.len() < 2 || sets.iter().all(|set| set == &sets[0]) {
        return None;
    }
    let forms = sets
        .iter()
        .map(|set| {
            if set.is_empty() {
                "no required fields".to_owned()
            } else {
                set.join(" + ")
            }
        })
        .collect::<Vec<_>>();
    Some(format!(
        "Arguments must match exactly one of these forms (required fields): {}.",
        forms.join("; or ")
    ))
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn keys(schema: &Value) -> Vec<&str> {
        let mut keys = schema["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        keys.sort_unstable();
        keys
    }

    fn assert_no_top_level_combinator(schema: &Value) {
        for keyword in ["anyOf", "oneOf", "allOf"] {
            assert!(schema.get(keyword).is_none(), "{keyword} left in {schema}");
        }
        assert_eq!(schema["type"], "object");
    }

    #[test]
    fn plain_object_schemas_are_unchanged() {
        let schema = json!({
            "type": "object",
            "properties": {"path": {"type": "string", "anyOf": [{"minLength": 1}]}},
            "required": ["path"]
        });
        assert_eq!(input_schema(&schema), schema);
    }

    #[test]
    fn object_alternatives_merge_into_one_object() {
        // Shape of Cursor Computer Use: click by element or by coordinate token.
        let schema = json!({
            "type": "object",
            "anyOf": [
                {
                    "type": "object",
                    "properties": {
                        "session_id": {"type": "string", "minLength": 1},
                        "element_id": {"type": "integer"},
                        "snapshot_id": {"type": "string", "minLength": 1}
                    },
                    "required": ["session_id", "element_id", "snapshot_id"],
                    "additionalProperties": false
                },
                {
                    "type": "object",
                    "properties": {
                        "session_id": {"type": "string", "minLength": 1},
                        "element_id": {"type": "string"},
                        "coordinate_token": {"type": "string", "minLength": 1}
                    },
                    "required": ["session_id", "coordinate_token"],
                    "additionalProperties": false
                }
            ]
        });

        let flattened = input_schema(&schema);

        assert_no_top_level_combinator(&flattened);
        assert_eq!(flattened["required"], json!(["session_id"]));
        assert_eq!(flattened["additionalProperties"], false);
        assert_eq!(
            keys(&flattened),
            [
                "coordinate_token",
                "element_id",
                "session_id",
                "snapshot_id"
            ]
        );
        assert_eq!(
            flattened["properties"]["element_id"],
            json!({"anyOf": [{"type": "integer"}, {"type": "string"}]})
        );
        assert_eq!(
            flattened["description"],
            "Arguments must match exactly one of these forms (required fields): \
             session_id + element_id + snapshot_id; or session_id + coordinate_token."
        );
    }

    #[test]
    fn all_of_branches_all_apply() {
        let schema = json!({
            "properties": {"session_id": {"type": "string"}},
            "required": ["session_id"],
            "allOf": [
                {"type": "object", "properties": {"x": {"type": "number"}}, "required": ["x"]},
                {"type": "object", "properties": {"y": {"type": "number"}}, "required": ["y"]}
            ]
        });

        let flattened = input_schema(&schema);

        assert_no_top_level_combinator(&flattened);
        assert_eq!(flattened["required"], json!(["session_id", "x", "y"]));
        assert_eq!(keys(&flattened), ["session_id", "x", "y"]);
        assert!(flattened.get("description").is_none());
    }

    #[test]
    fn referenced_and_nested_alternatives_are_resolved() {
        let schema = json!({
            "description": "Move the pointer.",
            "oneOf": [
                {"$ref": "#/$defs/byElement"},
                {
                    "anyOf": [
                        {"type": "object", "properties": {"x": {"type": "number"}, "y": {"type": "number"}}, "required": ["x", "y"]},
                        {"type": "object", "properties": {"token": {"type": "string"}}, "required": ["token"]}
                    ]
                },
                {"type": "null"}
            ],
            "$defs": {
                "byElement": {"type": "object", "properties": {"element_id": {"type": "integer"}}, "required": ["element_id"]}
            }
        });

        let flattened = input_schema(&schema);

        assert_no_top_level_combinator(&flattened);
        assert!(flattened.get("required").is_none());
        assert_eq!(keys(&flattened), ["element_id", "token", "x", "y"]);
        assert_eq!(
            flattened["description"],
            "Move the pointer.\n\nArguments must match exactly one of these forms \
             (required fields): element_id; or no required fields."
        );
        assert!(flattened.get("$defs").is_some());
    }

    #[test]
    fn flattening_is_byte_stable_across_requests() {
        // The tool list is part of the cached prompt prefix, so every request
        // must serialize the adapted schema identically.
        let schema = json!({
            "description": "Click.",
            "anyOf": [
                {"type": "object", "properties": {"z": {"type": "string"}, "a": {"type": "integer"}}, "required": ["z"]},
                {"type": "object", "properties": {"a": {"type": "string"}, "m": {"type": "number"}}, "required": ["m"]}
            ]
        });
        let first = serde_json::to_string(&input_schema(&schema)).unwrap();
        for _ in 0..16 {
            assert_eq!(
                serde_json::to_string(&input_schema(&schema)).unwrap(),
                first
            );
        }
    }

    #[test]
    fn flattening_is_idempotent() {
        let schema = json!({
            "anyOf": [
                {"type": "object", "properties": {"a": {"type": "string"}}, "required": ["a"]},
                {"type": "object", "properties": {"b": {"type": "string"}}, "required": ["b"]}
            ]
        });
        let once = input_schema(&schema);
        assert_eq!(input_schema(&once), once);
    }
}
