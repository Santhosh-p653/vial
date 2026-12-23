/// The complete set of proof term constructors available in Vial's restricted logic.
///
/// A proof term is evidence for a proposition. The kernel's `check` function
/// validates that a given proof term is acceptable evidence for a given proposition.
///
/// Every constructor except `TrustMetadata` can produce `CheckResult::Valid`.
/// `TrustMetadata` always produces `CheckResult::Assumed` — it is an explicit
/// assumption, never a proof.
#[derive(Debug, Clone, PartialEq)]
pub enum ProofTerm {
    // ── Primitive evidence constructors ──────────────────────────────────────

    /// Evidence that an HTTP method string is in the allowed set.
    /// The `checked_against` field must equal the kernel's compile-time constant.
    MethodInAllowedSet {
        method: String,
        checked_against: Vec<String>,
    },

    /// Evidence that a path string is syntactically valid.
    /// `segments` is the parsed breakdown of the path.
    PathSegmentsValid {
        path: String,
        segments: Vec<SegmentCheck>,
    },

    /// Evidence that one string set is a subset of another.
    /// Used for V004 (path params ⊆ handler params) and V005/V007 (handler params ⊆ path params).
    SetIsSubset {
        /// The claimed subset.
        subset: Vec<String>,
        /// The claimed superset.
        superset: Vec<String>,
    },

    /// Evidence that all (method, path) identity pairs in a list are distinct.
    /// Used for V001 (route uniqueness).
    AllIdentitiesDistinct {
        /// All registered (method, normalized_path) pairs.
        identities: Vec<(String, String)>,
    },

    /// Evidence that `item_a` appears before `item_b` in `in_list`.
    /// Used for V010 (middleware ordering).
    PositionPrecedes {
        item_a: String,
        item_b: String,
        in_list: Vec<String>,
    },

    /// Evidence that `item` is a member of `collection`.
    /// Used for V009 (dependency registered).
    MemberOf {
        item: String,
        collection: Vec<String>,
    },

    /// Evidence that a middleware object has the required interface attribute.
    /// Used for V008.
    InterfacePresent {
        middleware_id: String,
        /// The attribute name that was found (should be "__call__").
        attribute: String,
    },

    // ── Structural combinators ────────────────────────────────────────────────

    /// Proof of `And(A, B)` from proofs of A and B.
    AndIntro(Box<ProofTerm>, Box<ProofTerm>),

    /// Proof of `All([P1, P2, ...])` from proofs of each Pi.
    AllIntro(Vec<ProofTerm>),

    // ── Explicit assumption — NEVER produces CheckResult::Valid ───────────────

    /// Used when a property cannot be verified without executing Python code.
    /// The kernel always returns `CheckResult::Assumed` for this term.
    /// It can never be used to satisfy a mandatory proof obligation.
    TrustMetadata {
        reason: String,
    },
}

/// A single parsed segment of a route path.
#[derive(Debug, Clone, PartialEq)]
pub struct SegmentCheck {
    pub raw: String,
    pub kind: SegmentKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SegmentKind {
    /// A literal path segment like "users" or "posts".
    Literal,
    /// A path parameter like "{id}" — name is the inner identifier.
    Parameter { name: String },
}

impl SegmentCheck {
    pub fn literal(raw: impl Into<String>) -> Self {
        Self { raw: raw.into(), kind: SegmentKind::Literal }
    }

    pub fn parameter(raw: impl Into<String>, name: impl Into<String>) -> Self {
        Self { raw: raw.into(), kind: SegmentKind::Parameter { name: name.into() } }
    }
}

/// Parse a path string into segment checks.
/// Returns `None` if the path is not parseable (used by the discharger, not the kernel).
pub fn parse_path_segments(path: &str) -> Option<Vec<SegmentCheck>> {
    if !path.starts_with('/') {
        return None;
    }

    if path == "/" {
        return Some(Vec::new());
    }

    let mut segments = Vec::new();

    // Split on '/' and process each part (skip the leading empty from first '/')
    for part in path.split('/').skip(1) {
        if part.is_empty() {
            // Consecutive slashes — invalid
            return None;
        }
        if part.starts_with('{') {
            if !part.ends_with('}') {
                return None;
            }
            let name = &part[1..part.len() - 1];
            let mut chars = name.chars();
            let valid_start = chars
                .next()
                .map(|c| c.is_ascii_alphabetic() || c == '_')
                .unwrap_or(false);
            if !valid_start || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return None;
            }
            segments.push(SegmentCheck::parameter(part, name));
        } else {
            // Literal: allow alphanumeric, hyphens, underscores, dots
            if !part.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_' || c == '.') {
                return None;
            }
            segments.push(SegmentCheck::literal(part));
        }
    }

    Some(segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_root_path() {
        // "/" has no segments after the leading slash
        let segs = parse_path_segments("/").unwrap();
        assert!(segs.is_empty());
    }

    #[test]
    fn parse_literal_segments() {
        let segs = parse_path_segments("/users/posts").unwrap();
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].kind, SegmentKind::Literal);
        assert_eq!(segs[1].kind, SegmentKind::Literal);
    }

    #[test]
    fn parse_parameter_segment() {
        let segs = parse_path_segments("/users/{id}").unwrap();
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].kind, SegmentKind::Literal);
        assert_eq!(segs[1].kind, SegmentKind::Parameter { name: "id".to_string() });
    }

    #[test]
    fn parse_rejects_no_leading_slash() {
        assert!(parse_path_segments("users").is_none());
    }

    #[test]
    fn parse_rejects_empty_param_name() {
        assert!(parse_path_segments("/users/{}").is_none());
    }

    #[test]
    fn parse_rejects_unclosed_brace() {
        assert!(parse_path_segments("/users/{id").is_none());
    }

    #[test]
    fn parse_rejects_consecutive_slashes() {
        assert!(parse_path_segments("//users").is_none());
    }

    #[test]
    fn parse_param_with_underscore() {
        let segs = parse_path_segments("/orders/{order_id}").unwrap();
        assert_eq!(segs[1].kind, SegmentKind::Parameter { name: "order_id".to_string() });
    }
}
