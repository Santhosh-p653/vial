"""Shared test helpers."""

from __future__ import annotations

import importlib.util

import pytest

from vial import Vial
from vial.interfaces.asgi import ASGIApp

def _has_kernel() -> bool:
    try:
        import vial_verify
    except ImportError:
        return False
    return hasattr(vial_verify, "verify")


HAS_KERNEL = _has_kernel()

requires_kernel = pytest.mark.skipif(
    not HAS_KERNEL,
    reason="vial_verify Rust extension not built (run `maturin develop`)",
)


@pytest.fixture
def anyio_backend():
    return "asyncio"


def mark_built_without_kernel(app: Vial) -> Vial:
    """
    Prepare an app for ASGI-layer tests WITHOUT invoking the Rust kernel.

    This only exercises the execution engine. It does not test verification,
    and must not be used in tests that make claims about verification.
    """
    app._verified = True
    app._asgi_app = ASGIApp(app)
    return app
