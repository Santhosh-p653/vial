pub mod ir;
pub mod contracts;
pub mod kernel;
pub mod discharge;
pub mod diagnostics;

use pyo3::prelude::*;
use pyo3::exceptions::PyValueError;

use ir::ApplicationIR;
use contracts::extractor::extract_obligations;
use discharge::discharge_all;
use diagnostics::build_result;

/// Run the full verification pipeline on the given ApplicationIR JSON.
///
/// Input:  JSON string conforming to the ApplicationIR schema (schema_version "1").
/// Output: JSON string conforming to the VerificationResult schema.
///
/// This function is the single PyO3 entry point. It:
///   1. Deserializes the input JSON into an ApplicationIR.
///   2. Extracts all verification obligations.
///   3. Runs the auto-discharger to build and check proof terms.
///   4. Calls the trusted kernel for each term.
///   5. Collects results into a VerificationResult.
///   6. Serializes and returns the result as JSON.
///
/// Raises `ValueError` if the input JSON is malformed.
#[pyfunction]
pub fn verify(app_ir_json: &str) -> PyResult<String> {
    // Step 1: Deserialize & check schema version
    let ir: ApplicationIR = ApplicationIR::from_json(app_ir_json)
        .map_err(|e| PyValueError::new_err(format!(
            "Invalid ApplicationIR JSON: {}", e
        )))?;
    ir.validate_schema()
        .map_err(PyValueError::new_err)?;

    // Steps 2–5: Pipeline
    let result = run_verification(ir);

    // Step 6: Serialize
    serde_json::to_string(&result)
        .map_err(|e| PyValueError::new_err(format!(
            "Failed to serialize VerificationResult: {}", e
        )))
}

/// Run the verification pipeline on a deserialized ApplicationIR.
/// Separated from the PyO3 entry point for testability.
pub fn run_verification(ir: ApplicationIR) -> diagnostics::VerificationResult {
    let mut set = extract_obligations(&ir);
    discharge_all(&mut set);
    build_result(&set)
}

/// Python module declaration.
#[pymodule]
fn vial_verify(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(verify, m)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_json() -> &'static str {
        r#"{
            "schema_version": "1",
            "routes": [
                {
                    "method": "GET",
                    "path": "/",
                    "path_params": [],
                    "handler_params": [],
                    "handler_name": "index",
                    "is_async": false
                }
            ],
            "middleware": []
        }"#
    }

    fn duplicate_route_json() -> &'static str {
        r#"{
            "schema_version": "1",
            "routes": [
                {
                    "method": "GET",
                    "path": "/users",
                    "path_params": [],
                    "handler_params": [],
                    "handler_name": "get_users",
                    "is_async": false
                },
                {
                    "method": "GET",
                    "path": "/users",
                    "path_params": [],
                    "handler_params": [],
                    "handler_name": "list_users",
                    "is_async": false
                }
            ],
            "middleware": []
        }"#
    }

    fn bad_method_json() -> &'static str {
        r#"{
            "schema_version": "1",
            "routes": [
                {
                    "method": "CONNECT",
                    "path": "/",
                    "path_params": [],
                    "handler_params": [],
                    "handler_name": "handler",
                    "is_async": false
                }
            ],
            "middleware": []
        }"#
    }

    fn missing_path_param_json() -> &'static str {
        r#"{
            "schema_version": "1",
            "routes": [
                {
                    "method": "GET",
                    "path": "/users/{id}",
                    "path_params": ["id"],
                    "handler_params": ["user"],
                    "handler_name": "get_user",
                    "is_async": false
                }
            ],
            "middleware": []
        }"#
    }

    fn middleware_wrong_order_json() -> &'static str {
        r#"{
            "schema_version": "1",
            "routes": [],
            "middleware": [
                { "id": "auth", "dependencies": ["session"], "has_call": true },
                { "id": "session", "dependencies": [], "has_call": true }
            ]
        }"#
    }

    fn middleware_correct_order_json() -> &'static str {
        r#"{
            "schema_version": "1",
            "routes": [],
            "middleware": [
                { "id": "session", "dependencies": [], "has_call": true },
                { "id": "auth", "dependencies": ["session"], "has_call": true }
            ]
        }"#
    }

    fn middleware_missing_call_json() -> &'static str {
        r#"{
            "schema_version": "1",
            "routes": [],
            "middleware": [
                { "id": "broken", "dependencies": [], "has_call": false }
            ]
        }"#
    }

    // ── Integration: run_verification ─────────────────────────────────────────

    #[test]
    fn valid_app_is_verified() {
        let ir = ApplicationIR::from_json(valid_json()).unwrap();
        let result = run_verification(ir);
        assert!(result.verified_build, "Valid app must produce verified_build = true");
    }

    #[test]
    fn duplicate_routes_not_verified() {
        let ir = ApplicationIR::from_json(duplicate_route_json()).unwrap();
        let result = run_verification(ir);
        assert!(!result.verified_build);
        assert!(
            result.diagnostics.iter().any(|d| d.rule_id == "V001" && d.proof_status == "Failed"),
            "Should have a failed V001 diagnostic"
        );
    }

    #[test]
    fn unsupported_method_not_verified() {
        let ir = ApplicationIR::from_json(bad_method_json()).unwrap();
        let result = run_verification(ir);
        assert!(!result.verified_build);
        assert!(
            result.diagnostics.iter().any(|d| d.rule_id == "V002" && d.proof_status == "Failed")
        );
    }

    #[test]
    fn missing_path_param_not_verified() {
        let ir = ApplicationIR::from_json(missing_path_param_json()).unwrap();
        let result = run_verification(ir);
        assert!(!result.verified_build);
        assert!(
            result.diagnostics.iter().any(|d| d.rule_id == "V004" && d.proof_status == "Failed")
        );
    }

    #[test]
    fn wrong_middleware_order_not_verified() {
        let ir = ApplicationIR::from_json(middleware_wrong_order_json()).unwrap();
        let result = run_verification(ir);
        assert!(!result.verified_build);
        assert!(
            result.diagnostics.iter().any(|d| d.rule_id == "V010" && d.proof_status == "Failed")
        );
    }

    #[test]
    fn correct_middleware_order_verified() {
        let ir = ApplicationIR::from_json(middleware_correct_order_json()).unwrap();
        let result = run_verification(ir);
        assert!(result.verified_build);
    }

    #[test]
    fn summary_total_matches_diagnostics_count() {
        let ir = ApplicationIR::from_json(valid_json()).unwrap();
        let result = run_verification(ir);
        assert_eq!(result.summary.total, result.diagnostics.len());
    }

    #[test]
    fn summary_counts_are_consistent() {
        let ir = ApplicationIR::from_json(duplicate_route_json()).unwrap();
        let result = run_verification(ir);
        assert_eq!(
            result.summary.proven + result.summary.assumed + result.summary.failed,
            result.summary.total
        );
    }

    #[test]
    fn v006_always_assumed_not_proven() {
        let ir = ApplicationIR::from_json(valid_json()).unwrap();
        let result = run_verification(ir);
        let v006s: Vec<_> = result.diagnostics.iter()
            .filter(|d| d.rule_id == "V006")
            .collect();
        assert!(!v006s.is_empty(), "Should have V006 diagnostics");
        for d in v006s {
            assert_eq!(
                d.proof_status, "AssumedByMetadata",
                "V006 must always be AssumedByMetadata"
            );
        }
    }

    #[test]
    fn result_json_round_trips() {
        let ir = ApplicationIR::from_json(valid_json()).unwrap();
        let result = run_verification(ir);
        let json = serde_json::to_string(&result).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["schema_version"], "1");
    }

    // ── verify() JSON interface ───────────────────────────────────────────────

    #[test]
    fn verify_fn_returns_json_string() {
        // Call verify() without the Python runtime (it just does JSON in/out).
        // We can't invoke the pyfunction directly in unit tests, so test run_verification
        // which is the same logic.
        let ir = ApplicationIR::from_json(valid_json()).unwrap();
        let result = run_verification(ir);
        let json = serde_json::to_string(&result).unwrap();
        assert!(json.contains("verified_build"));
        assert!(json.contains("diagnostics"));
        assert!(json.contains("summary"));
    }

    #[test]
    fn from_json_error_produces_clear_message() {
        let result = ApplicationIR::from_json("{{bad json}}");
        assert!(result.is_err());
    }

    #[test]
    fn schema_version_mismatch_is_rejected() {
        let json = r#"{"schema_version": "99", "routes": [], "middleware": []}"#;
        let ir = ApplicationIR::from_json(json).unwrap();
        let err = ir.validate_schema().unwrap_err();
        assert!(err.contains("99"));
        assert!(err.contains("expected '1'"));
    }

    #[test]
    fn middleware_missing_call_fails_v008() {
        let ir = ApplicationIR::from_json(middleware_missing_call_json()).unwrap();
        let result = run_verification(ir);
        assert!(!result.verified_build);
        assert!(
            result.diagnostics.iter().any(|d| d.rule_id == "V008" && d.proof_status == "Failed")
        );
    }

    #[test]
    fn extra_handler_param_produces_warning_not_error() {
        let json = r#"{
            "schema_version": "1",
            "routes": [{
                "method": "GET",
                "path": "/items",
                "path_params": [],
                "handler_params": ["page"],
                "handler_name": "list_items",
                "is_async": false
            }],
            "middleware": []
        }"#;
        let ir = ApplicationIR::from_json(json).unwrap();
        let result = run_verification(ir);
        assert!(result.verified_build, "V005 warning must not fail the build");
        assert_eq!(result.summary.warnings, 1);
        let v005 = result.diagnostics.iter().find(|d| d.rule_id == "V005").unwrap();
        assert_eq!(v005.severity, "WARNING");
        assert_eq!(v005.proof_status, "Failed");
        assert!(v005.detail.as_deref().unwrap_or("").contains("page"));
    }
}
