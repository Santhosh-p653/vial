use serde::{Deserialize, Serialize};

/// Serialized representation of a single registered route.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RouteIR {
    /// HTTP method, uppercase: GET, POST, PUT, PATCH, DELETE
    pub method: String,
    /// Raw registered path: /users/{id}
    pub path: String,
    /// Parameter names extracted from the path pattern: ["id"]
    pub path_params: Vec<String>,
    /// Parameter names from the handler's Python signature
    pub handler_params: Vec<String>,
    /// Handler function name, used in diagnostics
    pub handler_name: String,
    /// Whether the handler is a coroutine function
    pub is_async: bool,
}

impl RouteIR {
    /// Normalized route identity used for uniqueness checks.
    /// (uppercase method, normalized path)
    pub fn identity(&self) -> (String, String) {
        (self.method.to_uppercase(), normalize_path(&self.path))
    }
}

/// Normalizes a path for identity comparison.
/// - Lowercases the path
/// - Strips trailing slash unless it is the root "/"
/// - Collapses consecutive slashes
pub fn normalize_path(path: &str) -> String {
    // Collapse consecutive slashes
    let mut normalized = String::with_capacity(path.len());
    let mut last_was_slash = false;
    for ch in path.chars() {
        if ch == '/' {
            if !last_was_slash {
                normalized.push(ch);
            }
            last_was_slash = true;
        } else {
            normalized.push(ch.to_ascii_lowercase());
            last_was_slash = false;
        }
    }
    // Strip trailing slash unless root
    if normalized.len() > 1 && normalized.ends_with('/') {
        normalized.pop();
    }
    if normalized.is_empty() {
        "/".to_string()
    } else {
        normalized
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_root() {
        assert_eq!(normalize_path("/"), "/");
    }

    #[test]
    fn normalize_strips_trailing_slash() {
        assert_eq!(normalize_path("/users/"), "/users");
    }

    #[test]
    fn normalize_collapses_slashes() {
        assert_eq!(normalize_path("//users//posts//"), "/users/posts");
    }

    #[test]
    fn normalize_lowercases() {
        assert_eq!(normalize_path("/Users/Posts"), "/users/posts");
    }

    #[test]
    fn identity_uses_uppercase_method() {
        let route = RouteIR {
            method: "get".to_string(),
            path: "/users".to_string(),
            path_params: vec![],
            handler_params: vec![],
            handler_name: "get_users".to_string(),
            is_async: false,
        };
        let (method, _) = route.identity();
        assert_eq!(method, "GET");
    }

    #[test]
    fn identity_normalizes_path() {
        let route = RouteIR {
            method: "GET".to_string(),
            path: "/users/".to_string(),
            path_params: vec![],
            handler_params: vec![],
            handler_name: "get_users".to_string(),
            is_async: false,
        };
        let (_, path) = route.identity();
        assert_eq!(path, "/users");
    }
}
