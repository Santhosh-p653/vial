/// The complete set of propositions that Vial's verification engine can reason about.
///
/// Every proposition in this enum is decidable by inspection of finite metadata.
/// There is no quantification over infinite domains and no higher-order reasoning.
/// Each variant maps directly to one or more verification rules (V001–V010).
#[derive(Debug, Clone, PartialEq)]
pub enum Prop {
    // ── Route-level atomic propositions ─────────────────────────────────────

    /// V002: The given HTTP method string is in the supported set.
    MethodIsSupported { method: String },

    /// V003: The given path string is syntactically valid.
    /// Valid means: starts with '/', each segment is either a literal word
    /// or a {name} parameter with a non-empty name containing only word chars.
    PathIsValid { path: String },

    /// V001: The (method, normalized-path) identity of this route is distinct
    /// from every other registered route identity.
    RouteIsUnique {
        method: String,
        path: String,
        /// All (method, normalized_path) identities in the registry,
        /// including this route's own identity.
        all_identities: Vec<(String, String)>,
    },

    /// V004: Every name in `path_params` appears in `handler_params`.
    PathParamsSubsetOfHandler {
        route: String,
        path_params: Vec<String>,
        handler_params: Vec<String>,
    },

    /// V005 / V007: Every non-special name in `handler_params` that is not
    /// covered by `path_params` is treated as a warning (V005) or error (V007).
    HandlerParamsSubsetOfPathParams {
        route: String,
        handler_params: Vec<String>,
        path_params: Vec<String>,
    },

    /// V006: The handler is callable. Because this requires executing Python,
    /// it can only be assumed, never proven.
    HandlerIsCallable { handler_name: String },

    // ── Middleware-level atomic propositions ─────────────────────────────────

    /// V008: The middleware has the required __call__ attribute.
    MiddlewareImplementsInterface {
        middleware_id: String,
        /// True if Python metadata reports __call__ present.
        has_call: bool,
    },

    /// V009: The dependency `dependency` is present in the registered middleware list.
    DependencyIsRegistered {
        dependent: String,
        dependency: String,
        registered_ids: Vec<String>,
    },

    /// V010: `before_id` appears earlier in `ordering` than `after_id`.
    OrderingRespectsDependency {
        before_id: String,
        after_id: String,
        ordering: Vec<String>,
    },

    // ── Compound propositions ────────────────────────────────────────────────

    /// Conjunction of two propositions.
    And(Box<Prop>, Box<Prop>),

    /// Conjunction of a homogeneous list of propositions.
    All(Vec<Prop>),
}

impl Prop {
    /// Human-readable description of this proposition, used in diagnostics.
    pub fn describe(&self) -> String {
        match self {
            Prop::MethodIsSupported { method } =>
                format!("HTTP method '{}' is in the supported set", method),
            Prop::PathIsValid { path } =>
                format!("Path '{}' is syntactically valid", path),
            Prop::RouteIsUnique { method, path, .. } =>
                format!("Route identity ({}, {}) is unique in the registry", method, path),
            Prop::PathParamsSubsetOfHandler { route, path_params, handler_params } =>
                format!(
                    "Route {}: path params {:?} are all present in handler params {:?}",
                    route, path_params, handler_params
                ),
            Prop::HandlerParamsSubsetOfPathParams { route, handler_params, path_params } =>
                format!(
                    "Route {}: handler params {:?} are all covered by path params {:?}",
                    route, handler_params, path_params
                ),
            Prop::HandlerIsCallable { handler_name } =>
                format!("Handler '{}' is callable", handler_name),
            Prop::MiddlewareImplementsInterface { middleware_id, .. } =>
                format!("Middleware '{}' implements the required interface", middleware_id),
            Prop::DependencyIsRegistered { dependent, dependency, .. } =>
                format!(
                    "Dependency '{}' required by '{}' is registered",
                    dependency, dependent
                ),
            Prop::OrderingRespectsDependency { before_id, after_id, .. } =>
                format!(
                    "'{}' appears before '{}' in the middleware stack",
                    before_id, after_id
                ),
            Prop::And(a, b) =>
                format!("({}) AND ({})", a.describe(), b.describe()),
            Prop::All(props) =>
                format!("ALL of {} propositions hold", props.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_method_is_supported() {
        let p = Prop::MethodIsSupported { method: "GET".to_string() };
        assert!(p.describe().contains("GET"));
    }

    #[test]
    fn describe_route_is_unique() {
        let p = Prop::RouteIsUnique {
            method: "POST".to_string(),
            path: "/items".to_string(),
            all_identities: vec![],
        };
        assert!(p.describe().contains("POST"));
        assert!(p.describe().contains("/items"));
    }

    #[test]
    fn describe_compound_and() {
        let p = Prop::And(
            Box::new(Prop::MethodIsSupported { method: "GET".to_string() }),
            Box::new(Prop::PathIsValid { path: "/".to_string() }),
        );
        assert!(p.describe().contains("AND"));
    }
}
