//! STUB — classify query text as read / write / destructive. Owned by the SQL drivers agent.
use crate::model::{DbKind, SafetyReport};

/// Pure function, no I/O. Must handle multiple statements, comments and string literals.
pub fn analyze(kind: DbKind, query: &str) -> SafetyReport {
    let _ = (kind, query);
    SafetyReport::default()
}
