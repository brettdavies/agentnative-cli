//! The closed vocabularies and key sets the registry is validated against.

/// Handler kinds the Rust engine ports, in the site's declaration order.
pub const HANDLER_KINDS: &[&str] = &[
    "http",
    "cors-preflight",
    "mcp",
    "dns-doh",
    "auth-md",
    "webmcp",
    "scoped-llms",
    "markdown-frontmatter",
    "content-without-js",
    "llms-txt-quality",
    "api-hygiene",
    "protected-resource",
    "server-card",
    "ard-manifest",
];
/// Eval rules the Rust engine ports.
pub const EVAL_RULES: &[&str] = &[
    "api-description",
    "legacy-alias-redirects",
    "retained-document",
    "scoped-discovery",
];
pub(super) const SITE_TYPES: &[&str] = &["content", "api", "mcp", "all"];
pub(super) const ANTECEDENTS: &[&str] = &[
    "none",
    "http-root",
    "html-root",
    "mcp-present",
    "mcp-session",
    "mcp-auth",
    "mcp-auth-required",
    "mcp-resources",
    "api-surface",
    "schemas-ref",
    "docs-site",
    "root-llms-txt",
    "root-llms-full-txt",
    "markdown-twin",
    "robots-present",
    "auth-present",
];
pub(super) const TIERS: &[(&str, &str)] = &[
    ("required", "must"),
    ("recommended", "should"),
    ("optional", "may"),
];
pub(super) const LANE_CATEGORY: &str = "mcp";
pub(super) const CORS_SURFACES: &[&str] = &["preflight", "actual"];
pub(super) const PROTECTED_RESOURCE_OPS: &[&str] = &["challenge", "metadata"];
/// Documents discovery keeps for a `retained-document` check.
pub(super) const RETAINED_DOCUMENT_KEYS: &[&str] = &["ard", "api-catalog", "server-card"];
/// Handlers that score a retained document instead of issuing a request.
pub(super) const RETAINED_DOCUMENT_HANDLERS: &[&str] = &["http", "server-card", "ard-manifest"];
/// The field rules a server-card check reads; with none it would pass every card.
pub(super) const CARD_FIELD_PARAMS: &[&str] = &["required", "remote_required"];
/// The field rules an ard-manifest check reads; with none it would pass every manifest.
pub(super) const ARD_FIELD_PARAMS: &[&str] = &["manifest_required", "entry_required", "locators"];
/// The JSON Schema type names the server-card and ard-manifest handlers know. Any
/// other reads as a mismatch on every document.
pub(super) const JSON_TYPES: &[&str] = &[
    "string", "number", "integer", "boolean", "object", "array", "null",
];
/// Any other op runs the JSON-errors probe under the check's own id.
pub(super) const API_HYGIENE_OPS: &[&str] = &["json-errors", "rate-limit"];
/// Any other op runs the link crawl under the check's own id.
pub(super) const LLMS_TXT_OPS: &[&str] = &["format", "links", "when-to-use"];
/// Regex-bearing `with` values: path inside `with`, short field name, and the
/// JavaScript flags the site evaluates the value under (`assert.ts` for the
/// `expect` patterns, `handlers/ard-manifest.ts` for the identifier).
pub(super) const PATTERN_FIELDS: &[(&[&str], &str, &str)] = &[
    (&["expect", "content_type"], "content_type", "i"),
    (&["expect", "header_regex", "pattern"], "header_regex", "i"),
    (&["expect", "body_regex"], "body_regex", "im"),
    (&["expect", "body_not_regex"], "body_not_regex", "im"),
    (&["identifier_pattern"], "identifier_pattern", "u"),
];
