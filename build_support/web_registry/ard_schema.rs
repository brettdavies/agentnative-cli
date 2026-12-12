//! The ARD manifest rules, read from the vendored ARD v0.91 entry JSON Schema.

use serde_json::Value;

use super::common::{Mapping, yaml_display};

const MANIFEST_DEF: &str = "ArdManifest";
const ENTRY_DEF: &str = "ArdEntry";
const IDENTIFIER_FIELD: &str = "identifier";
const JSON_TYPES: &[&str] = &[
    "string", "number", "integer", "boolean", "object", "array", "null",
];
/// The JSON Schema formats the `ard-manifest` handler checks.
const KNOWN_FORMATS: &[&str] = &["uri"];

/// What an ARD manifest and each of its entries must carry, read from the
/// vendored schema the way the site's `web-audit-ard-schema.mjs` reads it:
/// the manifest's and the entry's required fields with their JSON types, the
/// pattern an entry identifier matches, and the fields of which an entry
/// carries exactly one.
pub(super) fn ard_requirements(schema_text: &str) -> Result<Mapping, String> {
    let schema: Value = serde_json::from_str(schema_text).map_err(|e| {
        format!("web-audit registry: ARD schema is not JSON ({e}); run scripts/sync-web-audit.sh")
    })?;
    let defs = schema.get("$defs").and_then(Value::as_object);
    let def = |name: &str| defs.and_then(|d| d.get(name)).filter(|d| d.is_object());
    let (Some(manifest), Some(entry), Some(defs)) = (def(MANIFEST_DEF), def(ENTRY_DEF), defs)
    else {
        return Err(format!(
            "web-audit registry: ARD schema needs $defs.{MANIFEST_DEF} and $defs.{ENTRY_DEF}"
        ));
    };
    let entry_properties = properties_of(defs, entry);
    let pattern = entry_properties
        .get(IDENTIFIER_FIELD)
        .and_then(|p| p.get("pattern"))
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty())
        .ok_or_else(|| {
            format!(
                "web-audit registry: ARD schema's {ENTRY_DEF}.{IDENTIFIER_FIELD} declares no pattern"
            )
        })?;
    let mut out = Mapping::new();
    out.insert(
        "manifest_required".to_string(),
        required_fields(defs, manifest, &format!("$defs.{MANIFEST_DEF}"))?,
    );
    out.insert(
        "entry_required".to_string(),
        required_fields(defs, entry, &format!("$defs.{ENTRY_DEF}"))?,
    );
    out.insert(
        "identifier_pattern".to_string(),
        Value::String(pattern.to_string()),
    );
    out.insert(
        "locators".to_string(),
        locator_fields(&entry_properties, entry)?,
    );
    Ok(out)
}

/// The definition a local `#/$defs/<name>` reference names.
fn local_def<'a>(defs: &'a Mapping, reference: Option<&Value>) -> Option<&'a Value> {
    let name = reference?.as_str()?.strip_prefix("#/$defs/")?;
    (!name.is_empty() && !name.contains('/'))
        .then(|| defs.get(name))
        .flatten()
}

/// A definition's own properties merged over those of every local `allOf` reference.
fn properties_of(defs: &Mapping, def: &Value) -> Mapping {
    let mut merged = Mapping::new();
    let parts = def.get("allOf").and_then(Value::as_array);
    for part in parts.into_iter().flatten() {
        let inherited = local_def(defs, part.get("$ref"))
            .and_then(|d| d.get("properties"))
            .and_then(Value::as_object);
        merged.extend(
            inherited
                .into_iter()
                .flatten()
                .map(|(k, v)| (k.clone(), v.clone())),
        );
    }
    let own = def.get("properties").and_then(Value::as_object);
    merged.extend(
        own.into_iter()
            .flatten()
            .map(|(k, v)| (k.clone(), v.clone())),
    );
    merged
}

/// One field with the JSON types, and the format when one is declared, its property gives it.
fn field_rule(properties: &Mapping, field: &Value, label: &str) -> Result<Value, String> {
    let name = field.as_str();
    let property = name.and_then(|n| properties.get(n));
    let declared = property.and_then(|p| p.get("type"));
    let types: Vec<Value> = match declared {
        Some(Value::Array(a)) => a.clone(),
        Some(v) => vec![v.clone()],
        None => vec![Value::Null],
    };
    let typed = !types.is_empty()
        && types
            .iter()
            .all(|t| t.as_str().is_some_and(|t| JSON_TYPES.contains(&t)));
    let Some(name) = name.filter(|_| typed) else {
        return Err(format!(
            "web-audit registry: ARD schema field {label}.{} declares no JSON type (got {})",
            name.unwrap_or("?"),
            yaml_display(declared)
        ));
    };
    let mut rule = Mapping::new();
    rule.insert("field".to_string(), Value::String(name.to_string()));
    rule.insert("type".to_string(), Value::Array(types));
    match property.and_then(|p| p.get("format")) {
        None => {}
        Some(Value::String(format)) if KNOWN_FORMATS.contains(&format.as_str()) => {
            rule.insert("format".to_string(), Value::String(format.clone()));
        }
        Some(other) => {
            return Err(format!(
                "web-audit registry: ARD schema field {label}.{name} declares format {}, which the ard-manifest handler does not check",
                yaml_display(Some(other))
            ));
        }
    }
    Ok(Value::Object(rule))
}

fn required_fields(defs: &Mapping, def: &Value, label: &str) -> Result<Value, String> {
    let required = def
        .get("required")
        .and_then(Value::as_array)
        .filter(|r| !r.is_empty())
        .ok_or_else(|| {
            format!("web-audit registry: ARD schema carries no required array at {label}")
        })?;
    let properties = properties_of(defs, def);
    required
        .iter()
        .map(|field| field_rule(&properties, field, label))
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}

/// The fields of which an entry carries exactly one, from the entry's
/// `oneOf`: each branch requires one field and forbids the others.
fn locator_fields(properties: &Mapping, entry: &Value) -> Result<Value, String> {
    let branches = entry.get("oneOf").and_then(Value::as_array);
    let fields: Vec<&Value> = branches
        .into_iter()
        .flatten()
        .filter_map(|branch| {
            let required = branch.get("required")?.as_array()?;
            (required.len() == 1).then(|| &required[0])
        })
        .collect();
    if fields.len() < 2 || branches.is_none_or(|b| b.len() != fields.len()) {
        return Err(format!(
            "web-audit registry: ARD schema's $defs.{ENTRY_DEF}.oneOf is not one required field per branch"
        ));
    }
    fields
        .into_iter()
        .map(|field| field_rule(properties, field, &format!("$defs.{ENTRY_DEF}")))
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}
