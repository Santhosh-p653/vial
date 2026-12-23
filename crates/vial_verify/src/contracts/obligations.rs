use crate::contracts::propositions::Prop;
use serde::{Deserialize, Serialize};

/// Severity of a verification obligation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Error => "ERROR",
            Severity::Warning => "WARNING",
        }
    }
}

/// The discharge status of a single obligation after the kernel has run.
#[derive(Debug, Clone, PartialEq)]
pub enum ObligationStatus {
    /// Not yet processed.
    Pending,
    /// The kernel accepted the proof term — property is proven.
    Proven,
    /// Discharged but as an explicit assumption (TrustMetadata).
    /// The property is not proven; it is assumed from metadata.
    Assumed(String),
    /// The kernel rejected the proof term.
    Failed(String),
}

impl ObligationStatus {
    pub fn proof_status_str(&self) -> &'static str {
        match self {
            ObligationStatus::Proven => "Proven",
            ObligationStatus::Assumed(_) => "AssumedByMetadata",
            ObligationStatus::Failed(_) => "Failed",
            ObligationStatus::Pending => "Pending",
        }
    }

    pub fn is_error(&self) -> bool {
        matches!(self, ObligationStatus::Failed(_))
    }
}

/// A single verification obligation: one thing that must be true for the
/// application configuration to be considered structurally valid.
#[derive(Debug, Clone)]
pub struct Obligation {
    /// Unique identifier, e.g. "route-unique-GET-/users/{id}"
    pub id: String,
    /// The rule that generated this obligation, e.g. "V001"
    pub rule_id: String,
    /// Human-readable source description, e.g. "GET /users/{id}"
    pub source: String,
    /// The proposition this obligation asserts
    pub proposition: Prop,
    /// Severity if this obligation fails
    pub severity: Severity,
    /// Current discharge status
    pub status: ObligationStatus,
    /// Human-readable description of what is being checked
    pub description: String,
    /// Suggested correction when the obligation fails
    pub suggestion: String,
}

impl Obligation {
    pub fn new(
        id: impl Into<String>,
        rule_id: impl Into<String>,
        source: impl Into<String>,
        proposition: Prop,
        severity: Severity,
        description: impl Into<String>,
        suggestion: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            rule_id: rule_id.into(),
            source: source.into(),
            proposition,
            severity,
            status: ObligationStatus::Pending,
            description: description.into(),
            suggestion: suggestion.into(),
        }
    }
}

/// An ordered collection of verification obligations for one application.
#[derive(Debug, Default)]
pub struct ObligationSet {
    obligations: Vec<Obligation>,
}

impl ObligationSet {
    pub fn new() -> Self {
        Self { obligations: Vec::new() }
    }

    pub fn push(&mut self, obligation: Obligation) {
        self.obligations.push(obligation);
    }

    pub fn iter(&self) -> impl Iterator<Item = &Obligation> {
        self.obligations.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Obligation> {
        self.obligations.iter_mut()
    }

    pub fn len(&self) -> usize {
        self.obligations.len()
    }

    pub fn is_empty(&self) -> bool {
        self.obligations.is_empty()
    }

    /// True if any mandatory (Error severity) obligation failed.
    pub fn has_errors(&self) -> bool {
        self.obligations.iter().any(|o| {
            o.severity == Severity::Error && o.status.is_error()
        })
    }

    /// Count of obligations by final status.
    pub fn summary(&self) -> ObligationSummary {
        let mut proven = 0usize;
        let mut assumed = 0usize;
        let mut failed = 0usize;
        let mut pending = 0usize;
        for o in &self.obligations {
            match &o.status {
                ObligationStatus::Proven => proven += 1,
                ObligationStatus::Assumed(_) => assumed += 1,
                ObligationStatus::Failed(_) => failed += 1,
                ObligationStatus::Pending => pending += 1,
            }
        }
        ObligationSummary { total: self.obligations.len(), proven, assumed, failed, pending }
    }
}

#[derive(Debug, Clone)]
pub struct ObligationSummary {
    pub total: usize,
    pub proven: usize,
    pub assumed: usize,
    pub failed: usize,
    pub pending: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_obligation(id: &str, severity: Severity) -> Obligation {
        Obligation::new(
            id,
            "V001",
            "GET /",
            Prop::MethodIsSupported { method: "GET".to_string() },
            severity,
            "test",
            "test suggestion",
        )
    }

    #[test]
    fn empty_set_has_no_errors() {
        let set = ObligationSet::new();
        assert!(!set.has_errors());
    }

    #[test]
    fn failed_error_obligation_triggers_has_errors() {
        let mut set = ObligationSet::new();
        let mut obl = dummy_obligation("obl-1", Severity::Error);
        obl.status = ObligationStatus::Failed("bad".to_string());
        set.push(obl);
        assert!(set.has_errors());
    }

    #[test]
    fn failed_warning_obligation_does_not_trigger_has_errors() {
        let mut set = ObligationSet::new();
        let mut obl = dummy_obligation("obl-1", Severity::Warning);
        obl.status = ObligationStatus::Failed("bad".to_string());
        set.push(obl);
        assert!(!set.has_errors());
    }

    #[test]
    fn summary_counts_correctly() {
        let mut set = ObligationSet::new();

        let mut o1 = dummy_obligation("o1", Severity::Error);
        o1.status = ObligationStatus::Proven;

        let mut o2 = dummy_obligation("o2", Severity::Error);
        o2.status = ObligationStatus::Assumed("reason".to_string());

        let mut o3 = dummy_obligation("o3", Severity::Error);
        o3.status = ObligationStatus::Failed("fail".to_string());

        set.push(o1);
        set.push(o2);
        set.push(o3);

        let s = set.summary();
        assert_eq!(s.total, 3);
        assert_eq!(s.proven, 1);
        assert_eq!(s.assumed, 1);
        assert_eq!(s.failed, 1);
        assert_eq!(s.pending, 0);
    }

    #[test]
    fn assumed_is_not_proven() {
        let status = ObligationStatus::Assumed("because".to_string());
        assert_eq!(status.proof_status_str(), "AssumedByMetadata");
        assert!(!status.is_error());
    }
}
