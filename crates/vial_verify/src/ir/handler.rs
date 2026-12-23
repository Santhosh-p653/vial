use serde::{Deserialize, Serialize};

/// Handler metadata extracted from Python's inspect module.
/// Stored separately for future extension.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HandlerIR {
    pub name: String,
    pub params: Vec<String>,
    pub is_async: bool,
}
