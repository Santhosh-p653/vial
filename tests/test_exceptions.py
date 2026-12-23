"""Tests for Vial's global exception, warning, and message formatting module."""

from __future__ import annotations

import pytest

from vial import (
    ConfigurationError,
    HandlerReturnError,
    KernelUnavailableError,
    SchemaVersionError,
    VerificationError,
    VerificationWarning,
    VialError,
    VialWarning,
)
from vial.core.exceptions import (
    emit_verification_warnings,
    format_exception_response,
    format_warning_message,
)
from vial.verification.report import Diagnostic


def _diag(rule_id: str, severity: str, status: str, detail: str | None = None) -> Diagnostic:
    return Diagnostic(
        id=f"obl-{rule_id}",
        rule_id=rule_id,
        source="GET /test",
        severity=severity,
        proof_status=status,
        description="something happened",
        suggestion="fix it",
        detail=detail,
    )


def test_vial_error_formatting():
    err = VialError("bad config", code="VIAL-TEST", suggestion="try again")
    text = str(err)
    assert "[VIAL-TEST] bad config" in text
    assert "Suggestion: try again" in text


def test_verification_error_includes_errors_and_warnings():
    diags = [
        _diag("V001", "ERROR", "Failed", "duplicate route"),
        _diag("V005", "WARNING", "Failed", "extra param 'page'"),
    ]
    err = VerificationError(diags)
    assert len(err.errors) == 1
    assert len(err.warnings) == 1
    text = str(err)
    assert "V001" in text
    assert "duplicate route" in text
    assert "fix it" in text
    assert "V005" in text
    assert "1 warning(s)" in text


def test_kernel_unavailable_is_runtime_error():
    err = KernelUnavailableError("not built")
    assert isinstance(err, RuntimeError)
    assert isinstance(err, VialError)
    assert "maturin develop" in str(err)


def test_schema_version_error_is_verification_error():
    err = SchemaVersionError(actual="2", expected="1")
    assert isinstance(err, VerificationError)
    assert "'2'" in str(err)
    assert "'1'" in str(err)


def test_configuration_and_handler_return_errors():
    cfg = ConfigurationError("not built", suggestion="call app.build()")
    assert isinstance(cfg, RuntimeError)
    assert "call app.build()" in str(cfg)

    ret = HandlerReturnError("index", "dict")
    assert isinstance(ret, TypeError)
    assert "Response" in str(ret)


def test_emit_verification_warnings_filters_only_warnings():
    diags = [
        _diag("V001", "ERROR", "Failed", "dup"),
        _diag("V005", "WARNING", "Failed", "extra param 'q'"),
        _diag("V002", "ERROR", "Proven"),
    ]
    with pytest.warns(VerificationWarning, match="V005"):
        emitted = emit_verification_warnings(diags)
    assert len(emitted) == 1


def test_format_exception_response():
    r1 = format_exception_response(HandlerReturnError("fn", "int"))
    assert r1.status == 500
    assert b"Response" in r1.body

    r2 = format_exception_response(ValueError("boom"))
    assert r2.status == 500
    assert b"ValueError" in r2.body


def test_format_warning_message_for_vial_warning():
    formatted = format_warning_message(
        VialWarning("heads up"), VialWarning, "app.py", 1
    )
    assert "Warning (VialWarning): heads up" in formatted
