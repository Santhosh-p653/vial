use crate::contracts::obligations::{Obligation, ObligationSet, Severity};
use crate::contracts::propositions::Prop;
use crate::ir::ApplicationIR;

/// Walk an `ApplicationIR` and emit one `Obligation` per verification contract.
/// The mapping is fixed and deterministic: same input always produces same obligations.
pub fn extract_obligations(ir: &ApplicationIR) -> ObligationSet {
    let mut set = ObligationSet::new();

    // Collect all normalized identities once — used by V001.
    let all_identities: Vec<(String, String)> = ir
        .routes
        .iter()
        .map(|r| r.identity())
        .collect();

    // Collect all middleware IDs once — used by V009.
    let all_middleware_ids: Vec<String> = ir
        .middleware
        .iter()
        .map(|m| m.id.clone())
        .collect();

    for route in &ir.routes {
        let route_label = format!("{} {}", route.method.to_uppercase(), route.path);

        // V002 — method supported
        set.push(Obligation::new(
            format!("method-supported-{}-{}", route.method.to_uppercase(), route.path),
            "V002",
            &route_label,
            Prop::MethodIsSupported { method: route.method.to_uppercase() },
            Severity::Error,
            format!(
                "HTTP method '{}' on route '{}' must be one of GET, POST, PUT, PATCH, DELETE.",
                route.method.to_uppercase(), route.path
            ),
            "Change the method to one of: GET, POST, PUT, PATCH, DELETE.",
        ));

        // V003 — path valid
        set.push(Obligation::new(
            format!("path-valid-{}-{}", route.method.to_uppercase(), route.path),
            "V003",
            &route_label,
            Prop::PathIsValid { path: route.path.clone() },
            Severity::Error,
            format!("Path '{}' must start with '/' and use only valid segments.", route.path),
            "Ensure the path starts with '/' and parameters use the {name} syntax.",
        ));

        // V001 — route unique
        set.push(Obligation::new(
            format!("route-unique-{}-{}", route.method.to_uppercase(), route.path),
            "V001",
            &route_label,
            Prop::RouteIsUnique {
                method: route.method.to_uppercase(),
                path: route.path.clone(),
                all_identities: all_identities.clone(),
            },
            Severity::Error,
            format!(
                "Route identity ({}, {}) must be unique across the registry.",
                route.method.to_uppercase(), route.path
            ),
            "Remove or rename one of the conflicting route handlers.",
        ));

        // V004 — path params ⊆ handler params
        set.push(Obligation::new(
            format!("path-params-in-handler-{}-{}", route.method.to_uppercase(), route.path),
            "V004",
            &route_label,
            Prop::PathParamsSubsetOfHandler {
                route: route_label.clone(),
                path_params: route.path_params.clone(),
                handler_params: route.handler_params.clone(),
            },
            Severity::Error,
            format!(
                "All path parameters {:?} in '{}' must appear in handler '{}' signature {:?}.",
                route.path_params, route.path, route.handler_name, route.handler_params
            ),
            "Add the missing path parameter(s) to the handler's function signature.",
        ));

        // V005 — handler params ⊆ path params (warning)
        set.push(Obligation::new(
            format!("handler-params-known-{}-{}", route.method.to_uppercase(), route.path),
            "V005",
            &route_label,
            Prop::HandlerParamsSubsetOfPathParams {
                route: route_label.clone(),
                handler_params: route.handler_params.clone(),
                path_params: route.path_params.clone(),
            },
            Severity::Warning,
            format!(
                "Handler '{}' has parameters {:?} not declared as path params {:?}. \
                 These may be query parameters or unused.",
                route.handler_name, route.handler_params, route.path_params
            ),
            "Declare the parameter as a path param in the route pattern, or verify \
             it will be provided as a query parameter.",
        ));

        // V006 — handler callable (always assumed)
        set.push(Obligation::new(
            format!("handler-callable-{}-{}", route.method.to_uppercase(), route.path),
            "V006",
            &route_label,
            Prop::HandlerIsCallable { handler_name: route.handler_name.clone() },
            Severity::Error,
            format!("Handler '{}' must be callable.", route.handler_name),
            "Ensure the route handler is a function or callable object.",
        ));
    }

    // Middleware obligations
    let middleware_ordering: Vec<String> = ir.middleware.iter().map(|m| m.id.clone()).collect();

    for mw in &ir.middleware {
        // V008 — middleware interface
        set.push(Obligation::new(
            format!("mw-interface-{}", mw.id),
            "V008",
            &mw.id,
            Prop::MiddlewareImplementsInterface {
                middleware_id: mw.id.clone(),
                has_call: mw.has_call,
            },
            Severity::Error,
            format!(
                "Middleware '{}' must implement a callable __call__(request, call_next) -> Response interface.",
                mw.id
            ),
            format!(
                "Define `async def __call__(self, request, call_next):` on middleware '{}'.",
                mw.id
            ),
        ));

        // V009 + V010 — per declared dependency
        for dep in &mw.dependencies {
            // V009 — dependency registered
            set.push(Obligation::new(
                format!("dep-registered-{}-{}", mw.id, dep),
                "V009",
                &mw.id,
                Prop::DependencyIsRegistered {
                    dependent: mw.id.clone(),
                    dependency: dep.clone(),
                    registered_ids: all_middleware_ids.clone(),
                },
                Severity::Error,
                format!(
                    "Middleware '{}' declares dependency on '{}', which is not registered.",
                    mw.id, dep
                ),
                format!(
                    "Register middleware '{}' with app.add_middleware() before '{}'.",
                    dep, mw.id
                ),
            ));

            // V010 — ordering respects dependency
            set.push(Obligation::new(
                format!("dep-order-{}-{}", dep, mw.id),
                "V010",
                &mw.id,
                Prop::OrderingRespectsDependency {
                    before_id: dep.clone(),
                    after_id: mw.id.clone(),
                    ordering: middleware_ordering.clone(),
                },
                Severity::Error,
                format!(
                    "Middleware '{}' must appear before '{}' in the middleware stack.",
                    dep, mw.id
                ),
                format!(
                    "Register '{}' before '{}' using app.add_middleware().",
                    dep, mw.id
                ),
            ));
        }
    }

    set
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{ApplicationIR, RouteIR, MiddlewareIR};

    fn simple_route(method: &str, path: &str, path_params: Vec<&str>, handler_params: Vec<&str>) -> RouteIR {
        RouteIR {
            method: method.to_string(),
            path: path.to_string(),
            path_params: path_params.iter().map(|s| s.to_string()).collect(),
            handler_params: handler_params.iter().map(|s| s.to_string()).collect(),
            handler_name: "handler".to_string(),
            is_async: false,
        }
    }

    fn empty_app() -> ApplicationIR {
        ApplicationIR {
            schema_version: "1".to_string(),
            routes: vec![],
            middleware: vec![],
        }
    }

    #[test]
    fn empty_app_produces_no_obligations() {
        let set = extract_obligations(&empty_app());
        assert_eq!(set.len(), 0);
    }

    #[test]
    fn one_route_produces_six_obligations() {
        // V002, V003, V001, V004, V005, V006
        let mut app = empty_app();
        app.routes.push(simple_route("GET", "/users", vec![], vec![]));
        let set = extract_obligations(&app);
        assert_eq!(set.len(), 6);
    }

    #[test]
    fn two_routes_produce_twelve_obligations() {
        let mut app = empty_app();
        app.routes.push(simple_route("GET", "/", vec![], vec![]));
        app.routes.push(simple_route("POST", "/items", vec![], vec![]));
        let set = extract_obligations(&app);
        assert_eq!(set.len(), 12);
    }

    #[test]
    fn middleware_no_deps_produces_one_obligation() {
        let mut app = empty_app();
        app.middleware.push(MiddlewareIR { id: "logger".to_string(), dependencies: vec![], has_call: true });
        let set = extract_obligations(&app);
        // V008 only
        assert_eq!(set.len(), 1);
    }

    #[test]
    fn middleware_one_dep_produces_three_obligations() {
        let mut app = empty_app();
        app.middleware.push(MiddlewareIR { id: "session".to_string(), dependencies: vec![], has_call: true });
        app.middleware.push(MiddlewareIR {
            id: "auth".to_string(),
            dependencies: vec!["session".to_string()],
            has_call: true,
        });
        let set = extract_obligations(&app);
        // session: V008 | auth: V008, V009, V010
        assert_eq!(set.len(), 4);
    }

    #[test]
    fn obligation_ids_are_unique() {
        let mut app = empty_app();
        app.routes.push(simple_route("GET", "/a", vec![], vec![]));
        app.routes.push(simple_route("POST", "/b", vec![], vec![]));
        let set = extract_obligations(&app);
        let ids: Vec<&str> = set.iter().map(|o| o.id.as_str()).collect();
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(ids.len(), unique.len(), "Duplicate obligation IDs found");
    }

    #[test]
    fn rule_ids_are_assigned() {
        let mut app = empty_app();
        app.routes.push(simple_route("GET", "/", vec![], vec![]));
        let set = extract_obligations(&app);
        let rule_ids: Vec<&str> = set.iter().map(|o| o.rule_id.as_str()).collect();
        assert!(rule_ids.contains(&"V001"));
        assert!(rule_ids.contains(&"V002"));
        assert!(rule_ids.contains(&"V003"));
        assert!(rule_ids.contains(&"V004"));
        assert!(rule_ids.contains(&"V005"));
        assert!(rule_ids.contains(&"V006"));
    }

    #[test]
    fn v005_is_warning_severity() {
        let mut app = empty_app();
        app.routes.push(simple_route("GET", "/", vec![], vec![]));
        let set = extract_obligations(&app);
        let v005 = set.iter().find(|o| o.rule_id == "V005").unwrap();
        assert_eq!(v005.severity, Severity::Warning);
    }

    #[test]
    fn v001_carries_all_identities() {
        let mut app = empty_app();
        app.routes.push(simple_route("GET", "/a", vec![], vec![]));
        app.routes.push(simple_route("POST", "/b", vec![], vec![]));
        let set = extract_obligations(&app);
        let v001s: Vec<_> = set.iter().filter(|o| o.rule_id == "V001").collect();
        for obl in v001s {
            if let Prop::RouteIsUnique { all_identities, .. } = &obl.proposition {
                assert_eq!(all_identities.len(), 2);
            } else {
                panic!("Expected RouteIsUnique proposition");
            }
        }
    }
}
