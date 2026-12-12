//! Required-field checks shared by the handlers that validate a document
//! against the field lists a check's `with` carries in the site's
//! `registry.json`, a mirror of the site's `handlers/json-fields.ts`.

use serde_json::Value;

use crate::web_audit::engine::discovery_documents::JsonObject;

/// One required field and the JSON types the schema allows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldRule {
    /// The field name.
    pub field: String,
    /// The JSON Schema type names it may hold.
    pub types: Vec<String>,
}

impl FieldRule {
    /// Read one `{ field, type }` rule from a check's `with` JSON.
    pub fn parse(rule: &Value) -> Option<FieldRule> {
        let types = rule.get("type")?.as_array()?;
        Some(FieldRule {
            field: rule.get("field")?.as_str()?.to_string(),
            types: types
                .iter()
                .filter_map(|t| t.as_str().map(str::to_string))
                .collect(),
        })
    }

    /// Whether `value` has one of the JSON types this rule allows.
    pub fn fits(&self, value: &Value) -> bool {
        self.types.iter().any(|t| has_type(value, t))
    }
}

/// The rules a check's `with` JSON lists under `key`.
pub fn field_rules(with: &Value, key: &str) -> Vec<FieldRule> {
    let rules = with.get(key).and_then(Value::as_array);
    rules
        .into_iter()
        .flatten()
        .filter_map(FieldRule::parse)
        .collect()
}

/// Whether `value` holds the JSON type the schema names. The build admits
/// only the seven JSON Schema type names.
pub fn has_type(value: &Value, json_type: &str) -> bool {
    match json_type {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.as_number().is_some_and(|n| {
            n.is_i64() || n.is_u64() || n.as_f64().is_some_and(|f| f.fract() == 0.0)
        }),
        "boolean" => value.is_boolean(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        "null" => value.is_null(),
        _ => false,
    }
}

/// What `value` lacks against `rules`, each problem prefixed with where it sits.
pub fn field_problems(value: &JsonObject, rules: &[FieldRule], at: &str) -> Vec<String> {
    let missing: Vec<&str> = rules
        .iter()
        .filter(|rule| !value.contains_key(&rule.field))
        .map(|rule| rule.field.as_str())
        .collect();
    let mut problems = Vec::new();
    if !missing.is_empty() {
        let plural = if missing.len() == 1 { "" } else { "s" };
        problems.push(format!(
            "{at}missing required field{plural} {}",
            missing.join(", ")
        ));
    }
    for rule in rules {
        if let Some(field) = value.get(&rule.field)
            && !rule.fits(field)
        {
            problems.push(format!(
                "{at}{} is not {}",
                rule.field,
                rule.types.join(" or ")
            ));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn json_types_admit_what_javascript_admits() {
        assert!(has_type(&json!(2.0), "integer"));
        assert!(!has_type(&json!(2.5), "integer"));
        assert!(has_type(&json!(2.5), "number"));
        assert!(!has_type(&json!([]), "object"));
        assert!(has_type(&Value::Null, "null"));
        assert!(!has_type(&json!("x"), "text"));
    }
}
