"""
Python → Rust serialization bridge.

Converts Python RouteRecord + MiddlewareRecord metadata into the ApplicationIR
JSON format expected by the Rust vial_verify crate, calls verify(), and
returns a list of Diagnostic objects.

This module is NOT part of the trusted computing base. Bugs here produce
failed obligations (correct diagnostics), not false verifications.
"""

from __future__ import annotations

import inspect
import json
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from vial.core.routing import RouteRecord
    from vial.core.application import MiddlewareRecord

SCHEMA_VERSION = "1"


def _has_middleware_call(instance: Any) -> bool:
    """
    Check whether a middleware instance exposes a callable ``__call__``
    compatible with ``(request, call_next)``.

    This metadata is forwarded to the Rust kernel for rule V008.
    """
    call_attr = getattr(instance, "__call__", None)
    if not callable(call_attr):
        return False
    # Plain objects inherit object.__call__? No, instances without __call__
    # don't have it at all; classes/types are callable too, so verify signature.
    try:
        sig = inspect.signature(call_attr)
        sig.bind(object(), object())
    except (TypeError, ValueError):
        return False
    return True


def _serialize_route(route: "RouteRecord") -> dict[str, Any]:
    """Convert a RouteRecord to its ApplicationIR JSON representation."""
    return {
        "method": route.method.upper(),
        "path": route.path,
        "path_params": route.path_param_names,
        "handler_params": route.handler_param_names,
        "handler_name": route.handler_name,
        "is_async": route.is_async,
    }


def _serialize_middleware(mw: "MiddlewareRecord") -> dict[str, Any]:
    """Convert a MiddlewareRecord to its ApplicationIR JSON representation."""
    return {
        "id": mw.middleware_id,
        "dependencies": mw.dependencies,
        "has_call": _has_middleware_call(mw.instance),
    }


def build_application_ir(
    routes: list["RouteRecord"],
    middleware: list["MiddlewareRecord"],
) -> str:
    """
    Serialize application metadata to ApplicationIR JSON.
    Returns a JSON string ready for the Rust verify() function.
    """
    payload = {
        "schema_version": SCHEMA_VERSION,
        "routes": [_serialize_route(r) for r in routes],
        "middleware": [_serialize_middleware(m) for m in middleware],
    }
    return json.dumps(payload)


def run_verification(
    routes: list["RouteRecord"],
    middleware: list["MiddlewareRecord"],
) -> list[Any]:
    """
    Serialize the application metadata, call the Rust verification kernel,
    and return a list of Diagnostic objects.

    Raises KernelUnavailableError (a RuntimeError subclass) if the
    vial_verify extension is not installed.
    Raises SchemaVersionError if the kernel rejects or returns a mismatched
    schema version.
    """
    from vial.core.exceptions import KernelUnavailableError, SchemaVersionError

    try:
        import vial_verify  # type: ignore[import]

        if not hasattr(vial_verify, "verify"):
            raise ImportError("vial_verify has no 'verify' (not the compiled extension)")
    except ImportError as exc:
        raise KernelUnavailableError(str(exc) or None) from exc

    app_ir_json = build_application_ir(routes, middleware)
    try:
        result_json = vial_verify.verify(app_ir_json)
    except ValueError as exc:
        msg = str(exc)
        if "schema_version" in msg:
            raise SchemaVersionError(actual="mismatch", expected=SCHEMA_VERSION, payload="ApplicationIR") from exc
        raise
    return _parse_result(json.loads(result_json))


def _parse_result(data: dict[str, Any]) -> list[Any]:
    """
    Parse the VerificationResult JSON into a list of Diagnostic objects.
    Delegates to report.py for the actual dataclass construction.
    """
    from vial.verification.report import parse_verification_result
    return parse_verification_result(data)
