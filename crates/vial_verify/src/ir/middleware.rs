use serde::{Deserialize, Serialize};

/// Serialized representation of a registered middleware component.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MiddlewareIR {
    /// Unique identifier for this middleware (e.g. "session", "auth")
    pub id: String,
    /// IDs of middleware that must precede this one in the stack
    pub dependencies: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mw = MiddlewareIR {
            id: "auth".to_string(),
            dependencies: vec!["session".to_string()],
        };
        let json = serde_json::to_string(&mw).unwrap();
        let restored: MiddlewareIR = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, mw);
    }
}
