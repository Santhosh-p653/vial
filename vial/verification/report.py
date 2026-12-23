"""
Rust JSON → Python Diagnostic deserialization.

Converts the VerificationResult JSON (output of the Rust kernel) into
typed Python dataclasses for use by the application layer and CLI.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum
from typing import Any


class Severity(str, Enum):
    ERROR = "ERROR"
    WARNING = "WARNING"


class ProofStatus(str, Enum):
    PROVEN = "Proven"
    ASSUMED = "AssumedByMetadata"
    FAILED = "Failed"
    PENDING = "Pending"


@dataclass
class Diagnostic:
    """
    A single verification diagnostic from the Rust kernel.

    Fields:
        id:           Unique obligation ID, e.g. "route-unique-GET-/users/{id}"
        rule_id:      Rule that generated this, e.g. "V001"
        source:       Human-readable source, e.g. "GET /users/{id}"
        severity:     ERROR or WARNING
        proof_status: Proven, AssumedByMetadata, Failed, or Pending
        description:  What was checked
        suggestion:   How to fix it (may be empty)
        detail:       Kernel's reason string (present for Assumed and Failed)
    """

    id: str
    rule_id: str
    source: str
    severity: str
    proof_status: str
    description: str
    suggestion: str
    detail: str | None = None


@dataclass
class VerificationSummary:
    total: int
    proven: int
    assumed: int
    failed: int
    warnings: int


@dataclass
class VerificationReport:
    """
    The complete verification result for one application.
    """

    schema_version: str
    verified_build: bool
    diagnostics: list[Diagnostic]
    summary: VerificationSummary


EXPECTED_SCHEMA_VERSION = "1"


def _validate_schema_version(data: dict[str, Any]) -> None:
    """Ensure the VerificationResult schema version matches what Python expects."""
    if "schema_version" not in data:
        return
    actual = data["schema_version"]
    if str(actual) != EXPECTED_SCHEMA_VERSION:
        from vial.core.exceptions import SchemaVersionError

        raise SchemaVersionError(actual=actual, expected=EXPECTED_SCHEMA_VERSION)


def parse_verification_result(data: dict[str, Any]) -> list[Diagnostic]:
    """
    Parse the top-level VerificationResult dict from the Rust kernel
    and return a flat list of Diagnostic objects.

    The list ordering is deterministic: same input always produces same output.
    Raises SchemaVersionError if ``schema_version`` is present and does not match.
    """
    _validate_schema_version(data)
    raw_diagnostics = data.get("diagnostics", [])
    return [_parse_diagnostic(d) for d in raw_diagnostics]


def parse_full_report(data: dict[str, Any]) -> VerificationReport:
    """
    Parse the complete VerificationResult into a VerificationReport dataclass.
    Used by the CLI for detailed output.
    Raises SchemaVersionError if ``schema_version`` is present and does not match.
    """
    _validate_schema_version(data)
    summary_data = data.get("summary", {})
    return VerificationReport(
        schema_version=data.get("schema_version", EXPECTED_SCHEMA_VERSION),
        verified_build=data.get("verified_build", False),
        diagnostics=[_parse_diagnostic(d) for d in data.get("diagnostics", [])],
        summary=VerificationSummary(
            total=summary_data.get("total", 0),
            proven=summary_data.get("proven", 0),
            assumed=summary_data.get("assumed", 0),
            failed=summary_data.get("failed", 0),
            warnings=summary_data.get("warnings", 0),
        ),
    )


def _parse_diagnostic(d: dict[str, Any]) -> Diagnostic:
    return Diagnostic(
        id=d.get("id", ""),
        rule_id=d.get("rule_id", ""),
        source=d.get("source", ""),
        severity=d.get("severity", "ERROR"),
        proof_status=d.get("proof_status", "Pending"),
        description=d.get("description", ""),
        suggestion=d.get("suggestion", ""),
        detail=d.get("detail"),
    )
