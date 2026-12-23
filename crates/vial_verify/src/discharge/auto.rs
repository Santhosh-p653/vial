//! # Auto-discharger
//!
//! Attempts to construct a valid `ProofTerm` for every `Obligation` and
//! then passes each term to the kernel checker for independent validation.
//!
//! ## Trust model
//!
//! The auto-discharger is NOT part of the trusted computing base.
//! It may contain bugs. If it constructs an incorrect proof term, the kernel
//! will reject it and the obligation is marked `Failed`. The discharger
//! cannot make the kernel accept a false proposition.

use crate::contracts::obligations::{ObligationSet, ObligationStatus};
use crate::contracts::propositions::Prop;
use crate::kernel::checker::{check, CheckResult};
use crate::kernel::proof_terms::{parse_path_segments, ProofTerm, SegmentCheck};

/// Compile-time mirror of SUPPORTED_METHODS in checker.rs.
/// Must stay in sync. Used by the discharger to build MethodInAllowedSet terms.
const SUPPORTED_METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE"];

/// Attempt to discharge every pending obligation in `set`.
/// For each obligation, build a proof term and call the kernel.
/// Update the obligation status based on the kernel's result.
pub fn discharge_all(set: &mut ObligationSet) {
    for obligation in set.iter_mut() {
        if !matches!(obligation.status, ObligationStatus::Pending) {
            continue;
        }
        let term = build_proof_term(&obligation.proposition);
        let result = check(&term, &obligation.proposition);
        obligation.status = match result {
            CheckResult::Valid => ObligationStatus::Proven,
            CheckResult::Assumed(reason) => ObligationStatus::Assumed(reason),
            CheckResult::Invalid(reason) => ObligationStatus::Failed(reason),
        };
    }
}

/// Construct a proof term for a given proposition.
/// The term is then independently validated by the kernel.
fn build_proof_term(prop: &Prop) -> ProofTerm {
    match prop {
        // ── V002 ─────────────────────────────────────────────────────────────
        Prop::MethodIsSupported { method } => {
            ProofTerm::MethodInAllowedSet {
                method: method.clone(),
                checked_against: SUPPORTED_METHODS.iter().map(|s| s.to_string()).collect(),
            }
        }

        // ── V003 ─────────────────────────────────────────────────────────────
        Prop::PathIsValid { path } => {
            match parse_path_segments(path) {
                Some(segments) => ProofTerm::PathSegmentsValid {
                    path: path.clone(),
                    segments,
                },
                None => {
                    // Path is not parseable — build a deliberately invalid term
                    // so the kernel returns Invalid with a clear message.
                    ProofTerm::PathSegmentsValid {
                        path: path.clone(),
                        segments: vec![SegmentCheck {
                            raw: "__invalid__".to_string(),
                            kind: crate::kernel::proof_terms::SegmentKind::Literal,
                        }],
                    }
                }
            }
        }

        // ── V001 ─────────────────────────────────────────────────────────────
        Prop::RouteIsUnique { all_identities, .. } => {
            ProofTerm::AllIdentitiesDistinct {
                identities: all_identities.clone(),
            }
        }

        // ── V004 ─────────────────────────────────────────────────────────────
        Prop::PathParamsSubsetOfHandler { path_params, handler_params, .. } => {
            ProofTerm::SetIsSubset {
                subset: path_params.clone(),
                superset: handler_params.clone(),
            }
        }

        // ── V005/V007 ─────────────────────────────────────────────────────────
        Prop::HandlerParamsSubsetOfPathParams { handler_params, path_params, .. } => {
            ProofTerm::SetIsSubset {
                subset: handler_params.clone(),
                superset: path_params.clone(),
            }
        }

        // ── V006 — always TrustMetadata ───────────────────────────────────────
        Prop::HandlerIsCallable { handler_name } => {
            ProofTerm::TrustMetadata {
                reason: format!(
                    "Python inspect module reports '{}' is callable; \
                     callability cannot be verified without executing Python",
                    handler_name
                ),
            }
        }

        // ── V008 ─────────────────────────────────────────────────────────────
        Prop::MiddlewareImplementsInterface { middleware_id, .. } => {
            ProofTerm::InterfacePresent {
                middleware_id: middleware_id.clone(),
                attribute: "__call__".to_string(),
            }
        }

        // ── V009 ─────────────────────────────────────────────────────────────
        Prop::DependencyIsRegistered { dependency, registered_ids, .. } => {
            ProofTerm::MemberOf {
                item: dependency.clone(),
                collection: registered_ids.clone(),
            }
        }

        // ── V010 ─────────────────────────────────────────────────────────────
        Prop::OrderingRespectsDependency { before_id, after_id, ordering } => {
            ProofTerm::PositionPrecedes {
                item_a: before_id.clone(),
                item_b: after_id.clone(),
                in_list: ordering.clone(),
            }
        }

        // ── Compounds — recurse ───────────────────────────────────────────────
        Prop::And(p1, p2) => {
            ProofTerm::AndIntro(
                Box::new(build_proof_term(p1)),
                Box::new(build_proof_term(p2)),
            )
        }

        Prop::All(props) => {
            ProofTerm::AllIntro(props.iter().map(build_proof_term).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::extractor::extract_obligations;
    use crate::ir::{ApplicationIR, MiddlewareIR, RouteIR};

    fn app(routes: Vec<RouteIR>, middleware: Vec<MiddlewareIR>) -> ApplicationIR {
        ApplicationIR { schema_version: "1".to_string(), routes, middleware }
    }

    fn route(method: &str, path: &str, path_params: &[&str], handler_params: &[&str]) -> RouteIR {
        RouteIR {
            method: method.to_string(),
            path: path.to_string(),
            path_params: path_params.iter().map(|s| s.to_string()).collect(),
            handler_params: handler_params.iter().map(|s| s.to_string()).collect(),
            handler_name: "handler".to_string(),
            is_async: false,
        }
    }

    fn mw(id: &str, deps: &[&str]) -> MiddlewareIR {
        MiddlewareIR {
            id: id.to_string(),
            dependencies: deps.iter().map(|s| s.to_string()).collect(),
            has_call: true,
        }
    }

    #[test]
    fn valid_app_all_proven_or_assumed() {
        let ir = app(
            vec![route("GET", "/", &[], &[])],
            vec![],
        );
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        for obl in set.iter() {
            match &obl.status {
                ObligationStatus::Pending => panic!("Obligation '{}' was not discharged", obl.id),
                ObligationStatus::Failed(reason) => panic!(
                    "Obligation '{}' failed: {}", obl.id, reason
                ),
                ObligationStatus::Proven | ObligationStatus::Assumed(_) => {}
            }
        }
    }

    #[test]
    fn v006_always_assumed() {
        let ir = app(vec![route("GET", "/", &[], &[])], vec![]);
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        let v006 = set.iter().find(|o| o.rule_id == "V006").unwrap();
        assert!(
            matches!(v006.status, ObligationStatus::Assumed(_)),
            "V006 must be Assumed, got {:?}", v006.status
        );
    }

    #[test]
    fn duplicate_route_fails_v001() {
        let ir = app(
            vec![
                route("GET", "/users", &[], &[]),
                route("GET", "/users", &[], &[]),
            ],
            vec![],
        );
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        let v001s: Vec<_> = set.iter()
            .filter(|o| o.rule_id == "V001")
            .collect();
        assert!(
            v001s.iter().any(|o| matches!(o.status, ObligationStatus::Failed(_))),
            "Expected at least one V001 to fail for duplicate routes"
        );
    }

    #[test]
    fn unsupported_method_fails_v002() {
        let ir = app(vec![route("CONNECT", "/", &[], &[])], vec![]);
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        let v002 = set.iter().find(|o| o.rule_id == "V002").unwrap();
        assert!(
            matches!(v002.status, ObligationStatus::Failed(_)),
            "V002 should fail for CONNECT"
        );
    }

    #[test]
    fn invalid_path_fails_v003() {
        let ir = app(vec![route("GET", "no-leading-slash", &[], &[])], vec![]);
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        let v003 = set.iter().find(|o| o.rule_id == "V003").unwrap();
        assert!(
            matches!(v003.status, ObligationStatus::Failed(_)),
            "V003 should fail for path without leading slash"
        );
    }

    #[test]
    fn missing_path_param_in_handler_fails_v004() {
        // Path declares {id} but handler has no such param
        let ir = app(
            vec![route("GET", "/users/{id}", &["id"], &["user"])],
            vec![],
        );
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        let v004 = set.iter().find(|o| o.rule_id == "V004").unwrap();
        assert!(
            matches!(v004.status, ObligationStatus::Failed(_)),
            "V004 should fail when path param is missing from handler"
        );
    }

    #[test]
    fn path_params_match_handler_passes_v004() {
        let ir = app(
            vec![route("GET", "/users/{id}", &["id"], &["id"])],
            vec![],
        );
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        let v004 = set.iter().find(|o| o.rule_id == "V004").unwrap();
        assert!(
            matches!(v004.status, ObligationStatus::Proven),
            "V004 should pass when path param matches handler"
        );
    }

    #[test]
    fn unregistered_middleware_dep_fails_v009() {
        // auth depends on session, but session is not registered
        let ir = app(
            vec![],
            vec![mw("auth", &["session"])],
        );
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        let v009 = set.iter().find(|o| o.rule_id == "V009").unwrap();
        assert!(
            matches!(v009.status, ObligationStatus::Failed(_)),
            "V009 should fail when dependency is not registered"
        );
    }

    #[test]
    fn middleware_dep_registered_passes_v009() {
        let ir = app(
            vec![],
            vec![mw("session", &[]), mw("auth", &["session"])],
        );
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        let v009 = set.iter().find(|o| o.rule_id == "V009").unwrap();
        assert!(
            matches!(v009.status, ObligationStatus::Proven),
            "V009 should pass when dependency is registered"
        );
    }

    #[test]
    fn wrong_middleware_order_fails_v010() {
        // auth registered before session, but auth depends on session
        let ir = app(
            vec![],
            vec![mw("auth", &["session"]), mw("session", &[])],
        );
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        let v010 = set.iter().find(|o| o.rule_id == "V010").unwrap();
        assert!(
            matches!(v010.status, ObligationStatus::Failed(_)),
            "V010 should fail when dependency comes after dependent"
        );
    }

    #[test]
    fn correct_middleware_order_passes_v010() {
        let ir = app(
            vec![],
            vec![mw("session", &[]), mw("auth", &["session"])],
        );
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        let v010 = set.iter().find(|o| o.rule_id == "V010").unwrap();
        assert!(
            matches!(v010.status, ObligationStatus::Proven),
            "V010 should pass when dependency comes before dependent"
        );
    }

    #[test]
    fn middleware_missing_call_fails_v008() {
        let ir = app(
            vec![],
            vec![MiddlewareIR { id: "broken".to_string(), dependencies: vec![], has_call: false }],
        );
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        let v008 = set.iter().find(|o| o.rule_id == "V008").unwrap();
        assert!(
            matches!(v008.status, ObligationStatus::Failed(_)),
            "V008 should fail when middleware lacks __call__"
        );
    }

    #[test]
    fn no_obligation_remains_pending_after_discharge() {
        let ir = app(
            vec![route("POST", "/items/{id}", &["id"], &["id"])],
            vec![mw("logger", &[])],
        );
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);

        for obl in set.iter() {
            assert!(
                !matches!(obl.status, ObligationStatus::Pending),
                "Obligation '{}' was not discharged", obl.id
            );
        }
    }
}
