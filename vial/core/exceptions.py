"""
Vial exception and warning hierarchy.

All framework errors inherit from ``VialError`` and carry clear, actionable
messages (and an optional suggestion). All framework warnings inherit from
``VialWarning``.

Keeping this module centralized gives the application layer, ASGI engine,
verification bridge, and CLI a single consistent contract for reporting
errors and warnings.
"""

from __future__ import annotations

import logging
import sys
import warnings
from typing import Any, Iterable

from vial.core.response import TextResponse

logger = logging.getLogger("vial")


# ── Exceptions ────────────────────────────────────────────────────────────────

class VialError(Exception):
    """Base class for all Vial framework errors."""

    def __init__(
        self,
        message: str,
        *,
        code: str | None = None,
        suggestion: str | None = None,
    ) -> None:
        self.message = message
        self.code = code
        self.suggestion = suggestion
        super().__init__(self._format_message())

    def _format_message(self) -> str:
        parts = [f"[{self.code}] {self.message}" if self.code else self.message]
        if self.suggestion:
            parts.append(f"Suggestion: {self.suggestion}")
        return "\n".join(parts)


class VerificationError(VialError):
    """
    Raised by ``app.build()`` when the Rust verification kernel reports one
    or more ERROR-severity failed obligations.

    Carries the full list of ``Diagnostic`` objects from the verification run.
    """

    def __init__(
        self,
        diagnostics: list[Any],
        *,
        message: str | None = None,
    ) -> None:
        self.diagnostics = diagnostics
        self.errors = [
            d for d in diagnostics
            if d.proof_status == "Failed" and d.severity == "ERROR"
        ]
        self.warnings = [
            d for d in diagnostics
            if d.proof_status == "Failed" and d.severity == "WARNING"
        ]
        formatted = message if message is not None else format_verification_failure(
            self.errors, self.warnings
        )
        super().__init__(formatted)


class KernelUnavailableError(VialError, RuntimeError):
    """Raised when the compiled ``vial_verify`` Rust extension is unavailable."""

    def __init__(self, reason: str | None = None) -> None:
        detail = f" ({reason})" if reason else ""
        super().__init__(
            f"The vial_verify Rust verification kernel is not installed{detail}.",
            code="VIAL-KERNEL",
            suggestion="Build and install it with: maturin develop",
        )


class SchemaVersionError(VerificationError):
    """Raised when Python and Rust disagree on the Verification IR schema version."""

    def __init__(self, actual: Any, expected: str, *, payload: str = "VerificationResult") -> None:
        self.actual = actual
        self.expected = expected
        self.payload = payload
        msg = (
            f"[VIAL-SCHEMA] Unsupported {payload} schema_version {actual!r}; "
            f"expected {expected!r}.\n"
            "Suggestion: Rebuild the vial_verify Rust extension with `maturin develop` "
            "so Python and Rust versions match."
        )
        super().__init__([], message=msg)


class ConfigurationError(VialError, RuntimeError):
    """Raised for invalid Vial application lifecycle or configuration usage."""

    def __init__(
        self,
        message: str,
        *,
        code: str = "VIAL-CONFIG",
        suggestion: str | None = None,
    ) -> None:
        super().__init__(message, code=code, suggestion=suggestion)


class HandlerReturnError(VialError, TypeError):
    """Raised when a route handler returns a value that is not a Response."""

    def __init__(self, handler_name: str, returned_type: str) -> None:
        super().__init__(
            f"Handler '{handler_name}' returned {returned_type!r}; "
            "expected a Response instance.",
            code="VIAL-RESPONSE",
            suggestion="Return Response(...), JSONResponse(...), or TextResponse(...).",
        )


# ── Warnings ──────────────────────────────────────────────────────────────────

class VialWarning(UserWarning):
    """Base class for all Vial warnings."""


class VerificationWarning(VialWarning):
    """Emitted when verification succeeds with WARNING-severity findings."""


# ── Formatting & global handlers ──────────────────────────────────────────────

def format_verification_failure(
    errors: Iterable[Any],
    warn_items: Iterable[Any] = (),
) -> str:
    """Render failed ERROR (and optional WARNING) diagnostics as clear text."""
    error_list = list(errors)
    warning_list = list(warn_items)

    lines = [f"Vial verification failed with {len(error_list)} error(s):"]
    for d in error_list:
        detail = f" — {d.detail}" if getattr(d, "detail", None) else ""
        lines.append(f"  ✗ [{d.rule_id}] {d.source}: {d.description}{detail}")
        if getattr(d, "suggestion", ""):
            lines.append(f"      Suggestion: {d.suggestion}")

    if warning_list:
        lines.append(f"Also reported {len(warning_list)} warning(s):")
        for d in warning_list:
            detail = f" — {d.detail}" if getattr(d, "detail", None) else ""
            lines.append(f"  ⚠ [{d.rule_id}] {d.source}: {d.description}{detail}")

    return "\n".join(lines)


def emit_verification_warnings(diagnostics: Iterable[Any]) -> list[Any]:
    """
    Emit a ``VerificationWarning`` for each WARNING-severity failed diagnostic.
    Returns the list of warning diagnostics emitted.
    """
    warn_items = [
        d for d in diagnostics
        if d.proof_status == "Failed" and d.severity == "WARNING"
    ]
    for d in warn_items:
        detail = f" ({d.detail})" if getattr(d, "detail", None) else ""
        suggestion = f" Suggestion: {d.suggestion}" if getattr(d, "suggestion", "") else ""
        warnings.warn(
            f"[{d.rule_id}] {d.source}: {d.description}{detail}.{suggestion}",
            category=VerificationWarning,
            stacklevel=3,
        )
    return warn_items


def format_exception_response(exc: BaseException, *, debug: bool = False) -> TextResponse:
    """
    Convert an unhandled exception during ASGI dispatch into a safe, clear
    HTTP 500 response and log the exception.
    """
    if isinstance(exc, VialError):
        logger.error("Vial error during request handling: %s", exc)
        return TextResponse(f"Internal Server Error: {exc}", status=500)

    logger.exception("Unhandled exception during request handling: %s", exc)
    if debug:
        return TextResponse(
            f"Internal Server Error: {type(exc).__name__}: {exc}",
            status=500,
        )
    return TextResponse(
        f"Internal Server Error: {type(exc).__name__}: {exc}",
        status=500,
    )


def format_warning_message(
    message: Warning | str,
    category: type[Warning],
    filename: str,
    lineno: int,
    line: str | None = None,
) -> str:
    """Human-readable formatter for Vial warnings in CLI output."""
    if issubclass(category, VialWarning):
        return f"Warning ({category.__name__}): {message}\n"
    return warnings._formatwarnmsg_impl(
        warnings.WarningMessage(message, category, filename, lineno, line=line)
    )


def install_cli_error_hooks() -> None:
    """
    Install clean global warning and exception formatting for CLI execution
    so Vial errors and warnings appear clearly without noisy tracebacks.
    """
    warnings.formatwarning = format_warning_message  # type: ignore[assignment]

    previous_hook = sys.excepthook

    def _vial_excepthook(
        exc_type: type[BaseException],
        exc_value: BaseException,
        exc_traceback: Any,
    ) -> None:
        if issubclass(exc_type, VialError):
            print(f"Error: {exc_value}", file=sys.stderr)
            return
        previous_hook(exc_type, exc_value, exc_traceback)

    sys.excepthook = _vial_excepthook
