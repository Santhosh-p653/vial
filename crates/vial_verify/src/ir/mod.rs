pub mod route;
pub mod handler;
pub mod middleware;

use serde::{Deserialize, Serialize};

pub use route::RouteIR;
pub use handler::HandlerIR;
pub use middleware::MiddlewareIR;

/// Expected ApplicationIR / VerificationResult schema version.
pub const SCHEMA_VERSION: &str = "1";

/// The complete serialized description of a Vial application.
/// Received from Python as JSON, never modified during verification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplicationIR {
    pub schema_version: String,
    pub routes: Vec<RouteIR>,
    pub middleware: Vec<MiddlewareIR>,
}

impl ApplicationIR {
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// Reject unsupported schema versions before running verification.
    pub fn validate_schema(&self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "Unsupported ApplicationIR schema_version '{}'; expected '{}'. \
                 Rebuild the vial_verify Rust extension with `maturin develop` so Python and Rust versions match.",
                self.schema_version, SCHEMA_VERSION
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_empty_application() {
        let app = ApplicationIR {
            schema_version: "1".to_string(),
            routes: vec![],
            middleware: vec![],
        };
        let json = serde_json::to_string(&app).unwrap();
        let restored: ApplicationIR = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.schema_version, "1");
        assert!(restored.routes.is_empty());
        assert!(restored.middleware.is_empty());
    }

    #[test]
    fn round_trip_with_route() {
        let app = ApplicationIR {
            schema_version: "1".to_string(),
            routes: vec![RouteIR {
                method: "GET".to_string(),
                path: "/users/{id}".to_string(),
                path_params: vec!["id".to_string()],
                handler_params: vec!["id".to_string()],
                handler_name: "get_user".to_string(),
                is_async: true,
            }],
            middleware: vec![],
        };
        let json = serde_json::to_string(&app).unwrap();
        let restored: ApplicationIR = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.routes.len(), 1);
        assert_eq!(restored.routes[0].method, "GET");
        assert_eq!(restored.routes[0].path_params, vec!["id"]);
    }

    #[test]
    fn from_json_valid() {
        let json = r#"{
            "schema_version": "1",
            "routes": [],
            "middleware": []
        }"#;
        let app = ApplicationIR::from_json(json).unwrap();
        assert_eq!(app.schema_version, "1");
    }

    #[test]
    fn from_json_invalid_returns_error() {
        let result = ApplicationIR::from_json("not json");
        assert!(result.is_err());
    }
}
