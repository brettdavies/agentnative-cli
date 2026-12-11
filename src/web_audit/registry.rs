//! The vendored web-audit check registry, compiled into the binary.
//!
//! `build.rs` normalizes `src/web_audit/vendored/registry.yaml` and its
//! companions the way `agentnative-site:src/build/13-web-audit-registry.mjs`
//! does and emits every table as a `const` into
//! `$OUT_DIR/generated_web_registry.rs`, which this module includes. The
//! tables are the check definitions (`CHECKS`, in registry order, which is
//! also scorecard row order), the display categories, the MCP protocol
//! lanes, MCP discovery configuration, the fix catalog, the probe User-Agent strings, and the
//! pinned site commit (`SITE_SHA`). Nothing here is parsed at runtime.
//!
//! A check whose handler kind or eval rule the engine has not ported binds to
//! `HandlerBinding::Unsupported` / `EvalBinding::Unsupported` carrying the
//! registry name, so the engine reports it as a skip instead of the vendor
//! pin waiting on a port.

/// MCP endpoint discovery configuration (the registry's `mcp_discovery` block).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct McpDiscovery {
    /// Where ARD v0.91 publishes a domain's manifest, read with the
    /// well-known cards.
    pub ard: &'static str,
    /// The location ARD's predecessor specified, read beside `ard` and
    /// scored only when `ard` answers no JSON.
    pub ard_legacy: &'static str,
    /// The path SEP-2127 appends to an endpoint to locate its card.
    pub card_suffix: &'static str,
    /// SEP-1649 well-known card paths, read in the first document round.
    pub well_known: &'static [&'static str],
    /// Common endpoint paths POSTed to when no card names an endpoint.
    pub common_paths: &'static [&'static str],
    /// The MCP protocol version the legacy `initialize` probe claims.
    pub protocol_version: &'static str,
}

/// A regex-bearing `with` value, translated for the `regex` crate at build
/// time. `source` and `flags` are the JavaScript form the site evaluates;
/// `rust` compiles under the same semantics (see `build_support/js_regex.rs`
/// for the divergences the translation cannot close).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegexPattern {
    /// `content_type`, `header_regex`, `body_regex`, `body_not_regex` or
    /// `identifier_pattern`.
    pub field: &'static str,
    /// The pattern as written in the registry or its vendored schema.
    pub source: &'static str,
    /// The JavaScript flags the site applies (`i` or `im` in `assert.ts`,
    /// `u` in `ard-manifest.ts`).
    pub flags: &'static str,
    /// The equivalent `regex` crate pattern, inline flags included.
    pub rust: &'static str,
}

/// One registry check, normalized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WebCheck {
    /// Stable slug; also the remediation key.
    pub id: &'static str,
    /// Display category slug (one of `CATEGORY_ORDER`).
    pub category: &'static str,
    /// Registry tier.
    pub tier: WebCheckTier,
    /// Keyword derived from `tier`.
    pub keyword: WebCheckKeyword,
    /// Internal principle tag (`P1`..`P8`).
    pub principle: &'static str,
    /// Declared-type filter.
    pub site_types: &'static [WebCheckSiteType],
    /// Runtime gate.
    pub antecedent: AntecedentToken,
    /// Optional non-standard evaluation rule.
    pub eval: Option<EvalBinding>,
    /// Registry weight.
    pub weight: u32,
    /// Human title.
    pub title: &'static str,
    /// Short breadcrumb label.
    pub breadcrumb: &'static str,
    /// One-line remediation summary.
    pub hint: &'static str,
    /// The `MCP_LANES` id a `LANE_CATEGORY` check groups under; `None`
    /// outside that category. Display only: no probe or score reads it.
    pub lane: Option<&'static str>,
    /// Probe handler.
    pub handler: HandlerBinding,
    /// The `with` handler parameters as a JSON object, `{ua:...}` tokens
    /// already expanded, for the handler to deserialize.
    pub with_json: &'static str,
    /// Every regex-bearing value in `with`, translated.
    pub patterns: &'static [RegexPattern],
}

/// One protocol lane the MCP category's rows group under in the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct McpLane {
    /// The id a check's `lane` names.
    pub id: &'static str,
    /// Display label.
    pub label: &'static str,
    /// One line saying what the lane covers.
    pub note: &'static str,
}

/// One site design in a group of alternatives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlternativeVariant {
    /// The variant's name within its group.
    pub name: &'static str,
    /// The checks gated on these tokens form the variant; empty for a
    /// design with no checks of its own.
    pub antecedents: &'static [AntecedentToken],
    /// The variant is presented when a check gated on one of these tokens applied.
    pub presented_by: &'static [AntecedentToken],
}

/// Site designs that cannot both be satisfied at full access, whatever the
/// audit's vantage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlternativeGroup {
    /// The group's name.
    pub group: &'static str,
    /// Its designs, in registry order.
    pub variants: &'static [AlternativeVariant],
}

/// A doc link attached to a fix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemediationResource {
    /// Link text.
    pub label: &'static str,
    /// Absolute URL.
    pub url: &'static str,
}

/// The fix catalog entry for one check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WebRemediation {
    /// The check id.
    pub id: &'static str,
    /// Short human title.
    pub title: &'static str,
    /// One-line imperative goal.
    pub goal: &'static str,
    /// The canonical fix, markdown.
    pub fix: &'static str,
    /// Doc links.
    pub resources: &'static [RemediationResource],
}

include!(concat!(env!("OUT_DIR"), "/generated_web_registry.rs"));

impl WebCheck {
    /// The translated pattern for a `with` field, when the check carries one.
    pub fn pattern(&self, field: &str) -> Option<&'static RegexPattern> {
        self.patterns.iter().find(|p| p.field == field)
    }
}

/// The check with this id, if any.
pub fn check_by_id(id: &str) -> Option<&'static WebCheck> {
    CHECKS.iter().find(|c| c.id == id)
}

/// The fix catalog entry for a check id, if any. A retired id with no entry
/// of its own answers with its successor's, as anc.dev's `/fix/` page for it
/// redirects to the successor's.
pub fn remediation_for(id: &str) -> Option<&'static WebRemediation> {
    let own = |id: &str| {
        REMEDIATION
            .binary_search_by(|r| r.id.cmp(id))
            .ok()
            .map(|i| &REMEDIATION[i])
    };
    own(id).or_else(|| {
        let (_, successor) = RETIRED_CHECKS.iter().find(|(retired, _)| *retired == id)?;
        own(successor)
    })
}

/// The protocol lane a check groups under, if any.
pub fn lane_of(id: &str) -> Option<&'static McpLane> {
    let lane = check_by_id(id)?.lane?;
    MCP_LANES.iter().find(|l| l.id == lane)
}

/// The display name of a category slug, if any.
pub fn category_name(slug: &str) -> Option<&'static str> {
    CATEGORIES
        .iter()
        .find(|(s, _)| *s == slug)
        .map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn counters_match_the_vendored_registry() {
        assert_eq!(CHECKS.len(), 68, "check count (bump deliberately)");
        assert_eq!(
            CATEGORY_ORDER.len(),
            6,
            "category count (bump deliberately)"
        );
        assert_eq!(CATEGORIES.len(), CATEGORY_ORDER.len());
        let handlers: BTreeSet<&str> = CHECKS.iter().map(|c| c.handler.as_str()).collect();
        assert_eq!(handlers.len(), 14, "handler kinds (bump deliberately)");
        let evals: BTreeSet<&str> = CHECKS
            .iter()
            .filter_map(|c| c.eval.map(|e| e.as_str()))
            .collect();
        assert_eq!(evals.len(), 4, "eval rules (bump deliberately)");
        assert_eq!(
            RETIRED_CHECKS,
            [
                ("well-known-mcp-card", "mcp-server-card"),
                ("ai-catalog", "ard")
            ]
        );
        assert_eq!(HANDLER_KINDS.len(), 14);
        assert_eq!(EVAL_RULES.len(), 4);
    }

    #[test]
    fn the_lane_map_lists_its_lanes_in_display_order() {
        let ids: Vec<&str> = MCP_LANES.iter().map(|l| l.id).collect();
        assert_eq!(ids, ["shared", "legacy", "modern", "browser"]);
        for lane in MCP_LANES {
            assert!(!lane.label.is_empty() && !lane.note.is_empty(), "{lane:?}");
        }
    }

    #[test]
    fn every_mcp_check_and_no_other_resolves_to_a_lane() {
        for c in CHECKS {
            assert_eq!(
                lane_of(c.id).is_some(),
                c.category == LANE_CATEGORY,
                "{}: lane {:?}",
                c.id,
                c.lane
            );
        }
        assert_eq!(lane_of("no-such-check"), None);
    }

    /// The unported set is exact, so each port that lands shrinks it here.
    #[test]
    fn the_unported_bindings_are_exactly_the_known_ones() {
        let handlers: BTreeSet<&str> = CHECKS
            .iter()
            .filter(|c| matches!(c.handler, HandlerBinding::Unsupported(_)))
            .map(|c| c.handler.as_str())
            .collect();
        assert!(handlers.is_empty(), "{handlers:?}");
        let evals: BTreeSet<&str> = CHECKS
            .iter()
            .filter_map(|c| match c.eval {
                Some(EvalBinding::Unsupported(name)) => Some(name),
                _ => None,
            })
            .collect();
        assert!(evals.is_empty(), "{evals:?}");
    }

    #[test]
    fn every_ua_token_is_expanded_to_a_vendored_literal() {
        let literals: Vec<&str> = PROBE_UA_TOKENS.iter().map(|(_, v)| *v).collect();
        for c in CHECKS {
            assert!(
                !c.with_json.contains("{ua:"),
                "{}: unexpanded token in {}",
                c.id,
                c.with_json
            );
            let with: serde_json::Value =
                serde_json::from_str(c.with_json).expect("with_json parses");
            if let Some(ua) = with
                .get("headers")
                .and_then(|h| h.get("User-Agent"))
                .and_then(|v| v.as_str())
            {
                assert!(
                    literals.contains(&ua),
                    "{}: User-Agent {ua:?} is not a vendored literal",
                    c.id
                );
            }
        }
        assert_eq!(
            AUDIT_USER_AGENT,
            "anc-web-audit/1.0 (+https://anc.dev/audit)"
        );
    }

    #[test]
    fn remediation_is_one_to_one_and_sorted() {
        let own = |id: &str| REMEDIATION.iter().any(|r| r.id == id);
        let paged = RETIRED_CHECKS.iter().filter(|(id, _)| own(id)).count();
        assert_eq!(REMEDIATION.len(), CHECKS.len() + paged);
        for (id, _) in RETIRED_CHECKS {
            assert!(remediation_for(id).is_some(), "{id}: no remediation");
        }
        for c in CHECKS {
            let r = remediation_for(c.id).unwrap_or_else(|| panic!("{}: no remediation", c.id));
            assert!(!r.goal.is_empty() && !r.fix.is_empty());
        }
        assert!(REMEDIATION.windows(2).all(|w| w[0].id < w[1].id));
    }

    #[test]
    fn a_retired_id_without_its_own_fix_reads_its_successors() {
        assert_eq!(remediation_for("ai-catalog").map(|r| r.id), Some("ard"));
        assert_eq!(
            remediation_for("well-known-mcp-card").map(|r| r.id),
            Some("well-known-mcp-card")
        );
        assert_eq!(remediation_for("no-such-check"), None);
    }

    #[test]
    fn site_sha_is_a_full_commit_sha() {
        assert_eq!(SITE_SHA.len(), 40);
        assert!(SITE_SHA.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn keyword_follows_tier() {
        for c in CHECKS {
            let expected = match c.tier {
                WebCheckTier::Required => WebCheckKeyword::Must,
                WebCheckTier::Recommended => WebCheckKeyword::Should,
                WebCheckTier::Optional => WebCheckKeyword::May,
            };
            assert_eq!(c.keyword, expected, "{}", c.id);
        }
    }

    #[test]
    fn category_lookups_resolve() {
        for slug in CATEGORY_ORDER {
            assert!(category_name(slug).is_some(), "{slug}");
        }
        for c in CHECKS {
            assert!(
                CATEGORY_ORDER.contains(&c.category),
                "{}: {}",
                c.id,
                c.category
            );
        }
        assert!(check_by_id("robots").is_some());
        assert!(check_by_id("no-such-check").is_none());
    }

    #[test]
    fn every_pattern_compiles_at_runtime() {
        let mut count = 0;
        for c in CHECKS {
            for p in c.patterns {
                assert!(matches!(
                    p.field,
                    "content_type"
                        | "header_regex"
                        | "body_regex"
                        | "body_not_regex"
                        | "identifier_pattern"
                ));
                let prefix_fits = match p.flags {
                    "u" => !p.rust.starts_with("(?"),
                    _ => p.rust.starts_with("(?i)") || p.rust.starts_with("(?imR)"),
                };
                assert!(prefix_fits, "{}/{}", c.id, p.field);
                count += 1;
            }
        }
        assert!(
            count > 20,
            "expected the vendored registry to carry patterns, got {count}"
        );
        let robots = check_by_id("robots-ai-rules").expect("robots-ai-rules");
        assert!(robots.pattern("body_regex").is_some());
        assert!(robots.pattern("content_type").is_none());
    }
}
