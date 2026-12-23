pub mod propositions;
pub mod obligations;
pub mod extractor;

pub use propositions::Prop;
pub use obligations::{Obligation, ObligationSet, ObligationStatus, Severity};
pub use extractor::extract_obligations;
