use crate::contracts::obligations::{ObligationSet, ObligationStatus, Severity};
use serde::{Deserialize, Serialize};

/// A single verification diagnostic — the final, serializable result for one obligation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticEntry {
    pub id: String,
    pub rule_id: String,
    pub source: String,
    pub severity: String,
    pub proof_status: String,
    pub description: String,
    pub suggestion: String,
    /// Detail from the kernel's CheckResult, if any.
    pub detail: Option<String>,
}

/// The complete verification result for one application.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationResult {
    pub schema_version: String,
    /// True only when every mandatory obligation is Proven or Assumed
    /// and no ERROR-severity obligation is Failed.
    pub verified_build: bool,
    pub diagnostics: Vec<DiagnosticEntry>,
    pub summary: Summary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub total: usize,
    pub proven: usize,
    pub assumed: usize,
    pub failed: usize,
    pub warnings: usize,
}

/// Convert a discharged `ObligationSet` into a `VerificationResult`.
pub fn build_result(set: &ObligationSet) -> VerificationResult {
    let mut diagnostics = Vec::new();
    let mut proven = 0usize;
    let mut assumed = 0usize;
    let mut failed = 0usize;
    let mut warnings = 0usize;

    for obl in set.iter() {
        let (proof_status, detail) = match &obl.status {
            ObligationStatus::Proven => {
                proven += 1;
                ("Proven".to_string(), None)
            }
            ObligationStatus::Assumed(reason) => {
                assumed += 1;
                ("AssumedByMetadata".to_string(), Some(reason.clone()))
            }
            ObligationStatus::Failed(reason) => {
                failed += 1;
                if obl.severity == Severity::Warning {
                    warnings += 1;
                }
                ("Failed".to_string(), Some(reason.clone()))
            }
            ObligationStatus::Pending => {
                // Should not happen after discharge_all, but handle gracefully.
                ("Pending".to_string(), Some("obligation was not discharged".to_string()))
            }
        };

        diagnostics.push(DiagnosticEntry {
            id: obl.id.clone(),
            rule_id: obl.rule_id.clone(),
            source: obl.source.clone(),
            severity: obl.severity.as_str().to_string(),
            proof_status,
            description: obl.description.clone(),
            suggestion: obl.suggestion.clone(),
            detail,
        });
    }

    let total = set.len();
    let verified_build = !set.has_errors();

    VerificationResult {
        schema_version: "1".to_string(),
        verified_build,
        diagnostics,
        summary: Summary { total, proven, assumed, failed, warnings },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::extractor::extract_obligations;
    use crate::discharge::discharge_all;
    use crate::ir::{ApplicationIR, RouteIR, MiddlewareIR};

    fn valid_ir() -> ApplicationIR {
        ApplicationIR {
            schema_version: "1".to_string(),
            routes: vec![RouteIR {
                method: "GET".to_string(),
                path: "/".to_string(),
                path_params: vec![],
                handler_params: vec![],
                handler_name: "index".to_string(),
                is_async: false,
            }],
            middleware: vec![],
        }
    }

    fn duplicate_route_ir() -> ApplicationIR {
        ApplicationIR {
            schema_version: "1".to_string(),
            routes: vec![
                RouteIR {
                    method: "GET".to_string(),
                    path: "/users".to_string(),
                    path_params: vec![],
                    handler_params: vec![],
                    handler_name: "get_users".to_string(),
                    is_async: false,
                },
                RouteIR {
                    method: "GET".to_string(),
                    path: "/users".to_string(),
                    path_params: vec![],
                    handler_params: vec![],
                    handler_name: "list_users".to_string(),
                    is_async: false,
                },
            ],
            middleware: vec![],
        }
    }

    #[test]
    fn valid_app_produces_verified_build() {
        let ir = valid_ir();
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);
        let result = build_result(&set);
        assert!(result.verified_build, "Valid app should produce verified_build = true");
    }

    #[test]
    fn duplicate_routes_produce_unverified_build() {
        let ir = duplicate_route_ir();
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);
        let result = build_result(&set);
        assert!(!result.verified_build, "Duplicate routes should produce verified_build = false");
    }

    #[test]
    fn summary_counts_are_correct() {
        let ir = valid_ir();
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);
        let result = build_result(&set);
        assert_eq!(
            result.summary.proven + result.summary.assumed + result.summary.failed,
            result.summary.total,
            "Summary counts must add up to total"
        );
    }

    #[test]
    fn v006_appears_as_assumed_in_diagnostics() {
        let ir = valid_ir();
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);
        let result = build_result(&set);
        let v006 = result.diagnostics.iter().find(|d| d.rule_id == "V006").unwrap();
        assert_eq!(v006.proof_status, "AssumedByMetadata");
    }

    #[test]
    fn failed_diagnostic_has_detail() {
        let ir = duplicate_route_ir();
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);
        let result = build_result(&set);
        let failed: Vec<_> = result.diagnostics.iter()
            .filter(|d| d.proof_status == "Failed")
            .collect();
        assert!(!failed.is_empty());
        for f in &failed {
            assert!(
                f.detail.is_some(),
                "Failed diagnostic '{}' should have detail", f.id
            );
        }
    }

    #[test]
    fn result_serializes_to_valid_json() {
        let ir = valid_ir();
        let mut set = extract_obligations(&ir);
        discharge_all(&mut set);
        let result = build_result(&set);
        let json = serde_json::to_string(&result).expect("Should serialize to JSON");
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("Should parse as JSON");
        assert_eq!(parsed["schema_version"], "1");
        assert!(parsed["verified_build"].is_boolean());
        assert!(parsed["diagnostics"].is_array());
        assert!(parsed["summary"].is_object());
    }
}
