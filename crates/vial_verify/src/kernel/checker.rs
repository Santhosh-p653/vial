//! # Trusted proof-checking kernel
//!
//! This module is the **trusted computing base** of Vial's verification engine.
//! It is the only component that must be correct for the verification guarantee to hold.
//!
//! ## Design constraints
//!
//! - No external crate dependencies beyond the sibling modules.
//! - Pure functional: `check` has no side effects and no mutable state.
//! - Every `(ProofTerm, Prop)` pair is handled explicitly.
//! - A mismatched pair always returns `Invalid`.
//! - `TrustMetadata` can NEVER return `Valid`. It always returns `Assumed`.
//! - Same inputs always produce the same output (deterministic).
//!
//! ## What the kernel does NOT do
//!
//! - It does not execute Python code.
//! - It does not call the discharger or extractor.
//! - It does not trust flags or booleans injected by the Python layer.
//! - It does not silently accept unrecognized proof term shapes.

use crate::contracts::propositions::Prop;
use crate::kernel::proof_terms::{ProofTerm, SegmentKind};

/// The result of checking a proof term against a proposition.
#[derive(Debug, Clone, PartialEq)]
pub enum CheckResult {
    /// The proof term is valid evidence for the proposition.
    Valid,
    /// The proof term is an explicit assumption. Not a proof.
    /// A verified build must not have any mandatory obligation in this state.
    Assumed(String),
    /// The proof term is invalid or does not match the proposition.
    Invalid(String),
}

impl CheckResult {
    pub fn is_valid(&self) -> bool {
        matches!(self, CheckResult::Valid)
    }

    pub fn is_assumed(&self) -> bool {
        matches!(self, CheckResult::Assumed(_))
    }

    pub fn is_invalid(&self) -> bool {
        matches!(self, CheckResult::Invalid(_))
    }
}

/// The compile-time constant set of supported HTTP methods.
/// Part of the trusted computing base. Changing this requires a Rust recompile.
const SUPPORTED_METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE"];

/// Check a proof term against a proposition.
///
/// This is the single entry point of the trusted kernel.
/// Returns `Valid`, `Assumed`, or `Invalid`.
///
/// A returned `Valid` means: the proof term is a valid justification for
/// the proposition, given the data it carries.
pub fn check(term: &ProofTerm, prop: &Prop) -> CheckResult {
    match (term, prop) {
        // ── V002: Method is supported ────────────────────────────────────────
        (
            ProofTerm::MethodInAllowedSet { method, checked_against },
            Prop::MethodIsSupported { method: prop_method },
        ) => {
            // The term must carry the same constant we use internally.
            // This prevents a discharger bug from accepting a fake set.
            let canonical: Vec<String> = SUPPORTED_METHODS
                .iter()
                .map(|s| s.to_string())
                .collect();
            if checked_against != &canonical {
                return CheckResult::Invalid(
                    "proof term's checked_against set does not match the kernel's \
                     SUPPORTED_METHODS constant".to_string()
                );
            }
            let m = method.to_uppercase();
            if m != prop_method.to_uppercase() {
                return CheckResult::Invalid(format!(
                    "proof term method '{}' does not match proposition method '{}'",
                    method, prop_method
                ));
            }
            if SUPPORTED_METHODS.contains(&m.as_str()) {
                CheckResult::Valid
            } else {
                CheckResult::Invalid(format!(
                    "'{}' is not a supported HTTP method; \
                     supported: {:?}", m, SUPPORTED_METHODS
                ))
            }
        }

        // ── V003: Path is valid ──────────────────────────────────────────────
        (
            ProofTerm::PathSegmentsValid { path: term_path, segments },
            Prop::PathIsValid { path: prop_path },
        ) => {
            if term_path != prop_path {
                return CheckResult::Invalid(format!(
                    "proof term path '{}' does not match proposition path '{}'",
                    term_path, prop_path
                ));
            }
            if !term_path.starts_with('/') {
                return CheckResult::Invalid(format!(
                    "path '{}' does not start with '/'", term_path
                ));
            }
            // Validate each segment and verify the segments reconstruct term_path exactly.
            // Without reconstruction, an untrusted discharger could pass an empty segment
            // list for a malformed path such as "//users" or "/users/{bad-name}".
            let mut reconstructed = if segments.is_empty() {
                "/".to_string()
            } else {
                String::with_capacity(term_path.len())
            };
            for seg in segments {
                match &seg.kind {
                    SegmentKind::Literal => {
                        if seg.raw.is_empty() {
                            return CheckResult::Invalid(format!(
                                "path '{}' contains an empty segment (consecutive or trailing '/')",
                                term_path
                            ));
                        }
                        if !seg.raw.chars().all(|c| {
                            c.is_alphanumeric() || c == '-' || c == '_' || c == '.'
                        }) {
                            return CheckResult::Invalid(format!(
                                "literal segment '{}' in path '{}' contains invalid characters; \
                                 use only letters, digits, '-', '_', or '.'",
                                seg.raw, term_path
                            ));
                        }
                    }
                    SegmentKind::Parameter { name } => {
                        if name.is_empty() {
                            return CheckResult::Invalid(format!(
                                "path '{}' contains an empty parameter '{{}}'; \
                                 give the parameter a valid identifier name like '{{id}}'",
                                term_path
                            ));
                        }
                        let mut chars = name.chars();
                        let valid_start = chars
                            .next()
                            .map(|c| c.is_ascii_alphabetic() || c == '_')
                            .unwrap_or(false);
                        let valid_rest = chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
                        if !valid_start || !valid_rest {
                            return CheckResult::Invalid(format!(
                                "parameter name '{}' in path '{}' is not a valid identifier; \
                                 use letters, digits, and '_' starting with a letter or '_'",
                                name, term_path
                            ));
                        }
                        let expected_raw = format!("{{{}}}", name);
                        if seg.raw != expected_raw {
                            return CheckResult::Invalid(format!(
                                "segment raw '{}' does not match expected '{}'",
                                seg.raw, expected_raw
                            ));
                        }
                    }
                }
                if !segments.is_empty() {
                    reconstructed.push('/');
                    reconstructed.push_str(&seg.raw);
                }
            }
            if reconstructed != *term_path {
                return CheckResult::Invalid(format!(
                    "path '{}' is invalid: segments reconstruct '{}' instead of '{}'. \
                     Check for consecutive slashes ('//'), trailing slashes, or malformed '{{name}}' syntax.",
                    term_path, reconstructed, term_path
                ));
            }
            CheckResult::Valid
        }

        // ── V001: Route is unique ────────────────────────────────────────────
        (
            ProofTerm::AllIdentitiesDistinct { identities },
            Prop::RouteIsUnique { method, path, all_identities },
        ) => {
            // The proof term must carry exactly the same identity list as the proposition.
            if identities != all_identities {
                return CheckResult::Invalid(
                    "proof term identity list does not match proposition's all_identities"
                        .to_string()
                );
            }
            // Check that no two entries in the list are equal.
            for i in 0..identities.len() {
                for j in (i + 1)..identities.len() {
                    if identities[i] == identities[j] {
                        return CheckResult::Invalid(format!(
                            "duplicate route identity: ({}, {})",
                            identities[i].0, identities[i].1
                        ));
                    }
                }
            }
            // The route's own identity must be present in the list.
            let norm_method = method.to_uppercase();
            let this_identity = (
                norm_method.clone(),
                crate::ir::route::normalize_path(path),
            );
            if !identities.contains(&this_identity) {
                return CheckResult::Invalid(format!(
                    "this route's identity ({}, {}) is not present in the identity list",
                    norm_method, path
                ));
            }
            CheckResult::Valid
        }

        // ── V004: Path params ⊆ handler params ──────────────────────────────
        (
            ProofTerm::SetIsSubset { subset, superset },
            Prop::PathParamsSubsetOfHandler { path_params, handler_params, .. },
        ) => {
            if subset != path_params || superset != handler_params {
                return CheckResult::Invalid(
                    "proof term sets do not match proposition's path_params/handler_params"
                        .to_string()
                );
            }
            let missing: Vec<&String> = subset
                .iter()
                .filter(|p| !superset.contains(p))
                .collect();
            if missing.is_empty() {
                CheckResult::Valid
            } else {
                CheckResult::Invalid(format!(
                    "path parameter(s) {:?} are not present in the handler signature",
                    missing
                ))
            }
        }

        // ── V005: Handler params ⊆ path params (WARNING severity) ───────────
        (
            ProofTerm::SetIsSubset { subset, superset },
            Prop::HandlerParamsSubsetOfPathParams { handler_params, path_params, .. },
        ) => {
            if subset != handler_params || superset != path_params {
                return CheckResult::Invalid(
                    "proof term sets do not match proposition's handler_params/path_params"
                        .to_string()
                );
            }
            let extra: Vec<&String> = subset
                .iter()
                .filter(|p| !superset.contains(p))
                .collect();
            if extra.is_empty() {
                CheckResult::Valid
            } else {
                // Returning Invalid with Warning severity lets verified_build remain true
                // while surfacing the extra parameter(s) and incrementing summary.warnings.
                CheckResult::Invalid(format!(
                    "handler parameter(s) {:?} are not declared in the path pattern; \
                     confirm they are intended as query parameters or add them to the route path",
                    extra
                ))
            }
        }

        // ── V006: Handler is callable — always assumed ───────────────────────
        (
            ProofTerm::TrustMetadata { reason },
            Prop::HandlerIsCallable { .. },
        ) => {
            CheckResult::Assumed(reason.clone())
        }

        // ── V008: Middleware implements interface ────────────────────────────
        (
            ProofTerm::InterfacePresent { middleware_id: term_id, attribute },
            Prop::MiddlewareImplementsInterface { middleware_id: prop_id, has_call },
        ) => {
            if term_id != prop_id {
                return CheckResult::Invalid(format!(
                    "proof term middleware_id '{}' does not match proposition '{}'",
                    term_id, prop_id
                ));
            }
            if attribute != "__call__" {
                return CheckResult::Invalid(format!(
                    "expected attribute '__call__', got '{}'", attribute
                ));
            }
            if *has_call {
                CheckResult::Valid
            } else {
                CheckResult::Invalid(format!(
                    "middleware '{}' does not implement a callable __call__(request, call_next) method",
                    prop_id
                ))
            }
        }

        // ── V009: Dependency is registered ──────────────────────────────────
        (
            ProofTerm::MemberOf { item, collection },
            Prop::DependencyIsRegistered { dependency, registered_ids, .. },
        ) => {
            if item != dependency {
                return CheckResult::Invalid(format!(
                    "proof term item '{}' does not match proposition dependency '{}'",
                    item, dependency
                ));
            }
            if collection != registered_ids {
                return CheckResult::Invalid(
                    "proof term collection does not match proposition's registered_ids"
                        .to_string()
                );
            }
            if collection.contains(item) {
                CheckResult::Valid
            } else {
                CheckResult::Invalid(format!(
                    "dependency '{}' is not in the registered middleware list {:?}",
                    item, collection
                ))
            }
        }

        // ── V010: Ordering respects dependency ───────────────────────────────
        (
            ProofTerm::PositionPrecedes { item_a, item_b, in_list },
            Prop::OrderingRespectsDependency { before_id, after_id, ordering },
        ) => {
            if item_a != before_id || item_b != after_id {
                return CheckResult::Invalid(format!(
                    "proof term items ({}, {}) do not match proposition ({}, {})",
                    item_a, item_b, before_id, after_id
                ));
            }
            if in_list != ordering {
                return CheckResult::Invalid(
                    "proof term list does not match proposition's ordering".to_string()
                );
            }
            let pos_a = in_list.iter().position(|x| x == item_a);
            let pos_b = in_list.iter().position(|x| x == item_b);
            match (pos_a, pos_b) {
                (Some(a), Some(b)) if a < b => CheckResult::Valid,
                (Some(a), Some(b)) => CheckResult::Invalid(format!(
                    "'{}' is at position {} but '{}' is at position {}; \
                     '{}' must come first",
                    item_a, a, item_b, b, item_a
                )),
                (None, _) => CheckResult::Invalid(format!(
                    "'{}' not found in middleware ordering", item_a
                )),
                (_, None) => CheckResult::Invalid(format!(
                    "'{}' not found in middleware ordering", item_b
                )),
            }
        }

        // ── Combinators ──────────────────────────────────────────────────────
        (ProofTerm::AndIntro(t1, t2), Prop::And(p1, p2)) => {
            let r1 = check(t1, p1);
            let r2 = check(t2, p2);
            match (r1, r2) {
                (CheckResult::Valid, CheckResult::Valid) => CheckResult::Valid,
                (CheckResult::Invalid(e), _) =>
                    CheckResult::Invalid(format!("left conjunct failed: {}", e)),
                (_, CheckResult::Invalid(e)) =>
                    CheckResult::Invalid(format!("right conjunct failed: {}", e)),
                (CheckResult::Assumed(r), _) | (_, CheckResult::Assumed(r)) =>
                    CheckResult::Assumed(r),
            }
        }

        (ProofTerm::AllIntro(terms), Prop::All(props)) => {
            if terms.len() != props.len() {
                return CheckResult::Invalid(format!(
                    "AllIntro has {} terms but All has {} propositions",
                    terms.len(), props.len()
                ));
            }
            for (t, p) in terms.iter().zip(props.iter()) {
                match check(t, p) {
                    CheckResult::Valid => {}
                    CheckResult::Assumed(r) => return CheckResult::Assumed(r),
                    CheckResult::Invalid(e) => return CheckResult::Invalid(e),
                }
            }
            CheckResult::Valid
        }

        // ── Catch-all: any (term, prop) mismatch is a hard rejection ─────────
        (term, prop) => CheckResult::Invalid(format!(
            "proof term shape '{:?}' does not match proposition shape '{}'",
            std::mem::discriminant(term),
            prop.describe()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::proof_terms::{SegmentCheck};

    fn supported_methods_vec() -> Vec<String> {
        SUPPORTED_METHODS.iter().map(|s| s.to_string()).collect()
    }

    // ── V002 tests ────────────────────────────────────────────────────────────

    #[test]
    fn v002_valid_get() {
        let term = ProofTerm::MethodInAllowedSet {
            method: "GET".to_string(),
            checked_against: supported_methods_vec(),
        };
        let prop = Prop::MethodIsSupported { method: "GET".to_string() };
        assert!(check(&term, &prop).is_valid());
    }

    #[test]
    fn v002_valid_all_methods() {
        for m in &["GET", "POST", "PUT", "PATCH", "DELETE"] {
            let term = ProofTerm::MethodInAllowedSet {
                method: m.to_string(),
                checked_against: supported_methods_vec(),
            };
            let prop = Prop::MethodIsSupported { method: m.to_string() };
            assert!(check(&term, &prop).is_valid(), "Failed for method {}", m);
        }
    }

    #[test]
    fn v002_invalid_method() {
        let term = ProofTerm::MethodInAllowedSet {
            method: "CONNECT".to_string(),
            checked_against: supported_methods_vec(),
        };
        let prop = Prop::MethodIsSupported { method: "CONNECT".to_string() };
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn v002_rejects_tampered_checked_against() {
        let term = ProofTerm::MethodInAllowedSet {
            method: "HACK".to_string(),
            checked_against: vec!["HACK".to_string()],
        };
        let prop = Prop::MethodIsSupported { method: "HACK".to_string() };
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn v002_rejects_method_mismatch() {
        let term = ProofTerm::MethodInAllowedSet {
            method: "GET".to_string(),
            checked_against: supported_methods_vec(),
        };
        let prop = Prop::MethodIsSupported { method: "POST".to_string() };
        assert!(check(&term, &prop).is_invalid());
    }

    // ── V003 tests ────────────────────────────────────────────────────────────

    #[test]
    fn v003_valid_root() {
        let term = ProofTerm::PathSegmentsValid {
            path: "/".to_string(),
            segments: vec![],
        };
        let prop = Prop::PathIsValid { path: "/".to_string() };
        assert!(check(&term, &prop).is_valid());
    }

    #[test]
    fn v003_valid_with_params() {
        let term = ProofTerm::PathSegmentsValid {
            path: "/users/{id}".to_string(),
            segments: vec![
                SegmentCheck::literal("users"),
                SegmentCheck::parameter("{id}", "id"),
            ],
        };
        let prop = Prop::PathIsValid { path: "/users/{id}".to_string() };
        assert!(check(&term, &prop).is_valid());
    }

    #[test]
    fn v003_rejects_no_leading_slash() {
        let term = ProofTerm::PathSegmentsValid {
            path: "users".to_string(),
            segments: vec![SegmentCheck::literal("users")],
        };
        let prop = Prop::PathIsValid { path: "users".to_string() };
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn v003_rejects_path_mismatch() {
        let term = ProofTerm::PathSegmentsValid {
            path: "/a".to_string(),
            segments: vec![],
        };
        let prop = Prop::PathIsValid { path: "/b".to_string() };
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn v003_rejects_invalid_param_name_chars() {
        let term = ProofTerm::PathSegmentsValid {
            path: "/{id-bad}".to_string(),
            segments: vec![SegmentCheck::parameter("{id-bad}", "id-bad")],
        };
        let prop = Prop::PathIsValid { path: "/{id-bad}".to_string() };
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn v003_rejects_empty_segments_for_non_root_path() {
        // Soundness check: untrusted discharger must not spoof V003 with empty segments.
        let term = ProofTerm::PathSegmentsValid {
            path: "//users".to_string(),
            segments: vec![],
        };
        let prop = Prop::PathIsValid { path: "//users".to_string() };
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn v003_rejects_partial_segments_for_bad_path() {
        let term = ProofTerm::PathSegmentsValid {
            path: "/users/{bad-name}".to_string(),
            segments: vec![SegmentCheck::literal("users")],
        };
        let prop = Prop::PathIsValid { path: "/users/{bad-name}".to_string() };
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn v003_rejects_param_starting_with_digit() {
        let term = ProofTerm::PathSegmentsValid {
            path: "/{123id}".to_string(),
            segments: vec![SegmentCheck::parameter("{123id}", "123id")],
        };
        let prop = Prop::PathIsValid { path: "/{123id}".to_string() };
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn v005_reports_extra_handler_params() {
        let term = ProofTerm::SetIsSubset {
            subset: vec!["page".to_string()],
            superset: vec![],
        };
        let prop = Prop::HandlerParamsSubsetOfPathParams {
            route: "GET /items".to_string(),
            handler_params: vec!["page".to_string()],
            path_params: vec![],
        };
        let res = check(&term, &prop);
        assert!(res.is_invalid());
        if let CheckResult::Invalid(msg) = res {
            assert!(msg.contains("page"));
        }
    }

    // ── V001 tests ────────────────────────────────────────────────────────────

    #[test]
    fn v001_valid_unique_routes() {
        let identities = vec![
            ("GET".to_string(), "/users".to_string()),
            ("POST".to_string(), "/users".to_string()),
        ];
        let term = ProofTerm::AllIdentitiesDistinct { identities: identities.clone() };
        let prop = Prop::RouteIsUnique {
            method: "GET".to_string(),
            path: "/users".to_string(),
            all_identities: identities,
        };
        assert!(check(&term, &prop).is_valid());
    }

    #[test]
    fn v001_invalid_duplicate_routes() {
        let identities = vec![
            ("GET".to_string(), "/users".to_string()),
            ("GET".to_string(), "/users".to_string()),
        ];
        let term = ProofTerm::AllIdentitiesDistinct { identities: identities.clone() };
        let prop = Prop::RouteIsUnique {
            method: "GET".to_string(),
            path: "/users".to_string(),
            all_identities: identities,
        };
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn v001_rejects_term_list_mismatch() {
        let term_ids = vec![("GET".to_string(), "/a".to_string())];
        let prop_ids = vec![("GET".to_string(), "/b".to_string())];
        let term = ProofTerm::AllIdentitiesDistinct { identities: term_ids };
        let prop = Prop::RouteIsUnique {
            method: "GET".to_string(),
            path: "/b".to_string(),
            all_identities: prop_ids,
        };
        assert!(check(&term, &prop).is_invalid());
    }

    // ── V004 tests ────────────────────────────────────────────────────────────

    #[test]
    fn v004_valid_params_match() {
        let term = ProofTerm::SetIsSubset {
            subset: vec!["id".to_string()],
            superset: vec!["id".to_string(), "request".to_string()],
        };
        let prop = Prop::PathParamsSubsetOfHandler {
            route: "GET /users/{id}".to_string(),
            path_params: vec!["id".to_string()],
            handler_params: vec!["id".to_string(), "request".to_string()],
        };
        assert!(check(&term, &prop).is_valid());
    }

    #[test]
    fn v004_invalid_missing_path_param() {
        let term = ProofTerm::SetIsSubset {
            subset: vec!["id".to_string(), "slug".to_string()],
            superset: vec!["id".to_string()],
        };
        let prop = Prop::PathParamsSubsetOfHandler {
            route: "GET /posts/{id}/{slug}".to_string(),
            path_params: vec!["id".to_string(), "slug".to_string()],
            handler_params: vec!["id".to_string()],
        };
        assert!(check(&term, &prop).is_invalid());
    }

    // ── V006 tests ────────────────────────────────────────────────────────────

    #[test]
    fn v006_always_assumed() {
        let term = ProofTerm::TrustMetadata {
            reason: "Python inspect confirms callable".to_string(),
        };
        let prop = Prop::HandlerIsCallable { handler_name: "my_handler".to_string() };
        let result = check(&term, &prop);
        assert!(result.is_assumed());
        // Critically: TrustMetadata is never Valid
        assert!(!result.is_valid());
    }

    // ── V008 tests ────────────────────────────────────────────────────────────

    #[test]
    fn v008_valid_has_call() {
        let term = ProofTerm::InterfacePresent {
            middleware_id: "auth".to_string(),
            attribute: "__call__".to_string(),
        };
        let prop = Prop::MiddlewareImplementsInterface {
            middleware_id: "auth".to_string(),
            has_call: true,
        };
        assert!(check(&term, &prop).is_valid());
    }

    #[test]
    fn v008_invalid_missing_call() {
        let term = ProofTerm::InterfacePresent {
            middleware_id: "auth".to_string(),
            attribute: "__call__".to_string(),
        };
        let prop = Prop::MiddlewareImplementsInterface {
            middleware_id: "auth".to_string(),
            has_call: false,
        };
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn v008_rejects_wrong_attribute() {
        let term = ProofTerm::InterfacePresent {
            middleware_id: "auth".to_string(),
            attribute: "process".to_string(),
        };
        let prop = Prop::MiddlewareImplementsInterface {
            middleware_id: "auth".to_string(),
            has_call: true,
        };
        assert!(check(&term, &prop).is_invalid());
    }

    // ── V009 tests ────────────────────────────────────────────────────────────

    #[test]
    fn v009_valid_dependency_registered() {
        let registered = vec!["session".to_string(), "auth".to_string()];
        let term = ProofTerm::MemberOf {
            item: "session".to_string(),
            collection: registered.clone(),
        };
        let prop = Prop::DependencyIsRegistered {
            dependent: "auth".to_string(),
            dependency: "session".to_string(),
            registered_ids: registered,
        };
        assert!(check(&term, &prop).is_valid());
    }

    #[test]
    fn v009_invalid_unregistered_dependency() {
        let registered = vec!["auth".to_string()];
        let term = ProofTerm::MemberOf {
            item: "session".to_string(),
            collection: registered.clone(),
        };
        let prop = Prop::DependencyIsRegistered {
            dependent: "auth".to_string(),
            dependency: "session".to_string(),
            registered_ids: registered,
        };
        assert!(check(&term, &prop).is_invalid());
    }

    // ── V010 tests ────────────────────────────────────────────────────────────

    #[test]
    fn v010_valid_correct_order() {
        let ordering = vec!["session".to_string(), "auth".to_string()];
        let term = ProofTerm::PositionPrecedes {
            item_a: "session".to_string(),
            item_b: "auth".to_string(),
            in_list: ordering.clone(),
        };
        let prop = Prop::OrderingRespectsDependency {
            before_id: "session".to_string(),
            after_id: "auth".to_string(),
            ordering,
        };
        assert!(check(&term, &prop).is_valid());
    }

    #[test]
    fn v010_invalid_wrong_order() {
        let ordering = vec!["auth".to_string(), "session".to_string()];
        let term = ProofTerm::PositionPrecedes {
            item_a: "session".to_string(),
            item_b: "auth".to_string(),
            in_list: ordering.clone(),
        };
        let prop = Prop::OrderingRespectsDependency {
            before_id: "session".to_string(),
            after_id: "auth".to_string(),
            ordering,
        };
        assert!(check(&term, &prop).is_invalid());
    }

    // ── Mismatch / catch-all tests ────────────────────────────────────────────

    #[test]
    fn mismatched_term_and_prop_is_invalid() {
        let term = ProofTerm::MethodInAllowedSet {
            method: "GET".to_string(),
            checked_against: supported_methods_vec(),
        };
        let prop = Prop::PathIsValid { path: "/".to_string() };
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn trust_metadata_on_non_callable_prop_is_invalid() {
        // TrustMetadata only matches HandlerIsCallable — anything else is invalid
        let term = ProofTerm::TrustMetadata { reason: "test".to_string() };
        let prop = Prop::MethodIsSupported { method: "GET".to_string() };
        assert!(check(&term, &prop).is_invalid());
    }

    // ── Combinator tests ──────────────────────────────────────────────────────

    #[test]
    fn and_intro_both_valid() {
        let t1 = ProofTerm::MethodInAllowedSet {
            method: "GET".to_string(),
            checked_against: supported_methods_vec(),
        };
        let p1 = Prop::MethodIsSupported { method: "GET".to_string() };
        let t2 = ProofTerm::PathSegmentsValid {
            path: "/".to_string(),
            segments: vec![],
        };
        let p2 = Prop::PathIsValid { path: "/".to_string() };
        let term = ProofTerm::AndIntro(Box::new(t1), Box::new(t2));
        let prop = Prop::And(Box::new(p1), Box::new(p2));
        assert!(check(&term, &prop).is_valid());
    }

    #[test]
    fn and_intro_left_fails() {
        let t1 = ProofTerm::MethodInAllowedSet {
            method: "HACK".to_string(),
            checked_against: supported_methods_vec(),
        };
        let p1 = Prop::MethodIsSupported { method: "HACK".to_string() };
        let t2 = ProofTerm::PathSegmentsValid { path: "/".to_string(), segments: vec![] };
        let p2 = Prop::PathIsValid { path: "/".to_string() };
        let term = ProofTerm::AndIntro(Box::new(t1), Box::new(t2));
        let prop = Prop::And(Box::new(p1), Box::new(p2));
        assert!(check(&term, &prop).is_invalid());
    }

    #[test]
    fn all_intro_empty_is_valid() {
        let term = ProofTerm::AllIntro(vec![]);
        let prop = Prop::All(vec![]);
        assert!(check(&term, &prop).is_valid());
    }

    #[test]
    fn all_intro_length_mismatch_is_invalid() {
        let term = ProofTerm::AllIntro(vec![]);
        let prop = Prop::All(vec![Prop::PathIsValid { path: "/".to_string() }]);
        assert!(check(&term, &prop).is_invalid());
    }
}
