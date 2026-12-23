"""
Verification tests.

Serialization tests run anywhere. Tests marked `requires_kernel` need the
compiled Rust extension and are skipped (not faked) when it is absent.
"""

import json

import pytest

from vial import Vial
from vial.core.application import VerificationError
from vial.core.response import TextResponse
from vial.verification.bridge import build_application_ir
from vial.verification.report import parse_verification_result
from tests.conftest import requires_kernel


def ok():
    return TextResponse("ok")


# ── Bridge serialization (no kernel needed) ───────────────────────────────────

def test_ir_shape():
    app = Vial()

    @app.get("/u/{id}")
    async def u(id):
        ...

    class Mw:
        depends_on = ["session"]

        async def __call__(self, request, call_next):
            ...

    app.add_middleware(Mw(), middleware_id="auth")
    ir = json.loads(build_application_ir(app.registry.all_routes(), app.middleware_stack))
    assert ir["schema_version"] == "1"
    assert ir["routes"] == [{
        "method": "GET",
        "path": "/u/{id}",
        "path_params": ["id"],
        "handler_params": ["id"],
        "handler_name": u.__qualname__,
        "is_async": True,
    }]
    assert ir["middleware"] == [{"id": "auth", "dependencies": ["session"]}]


def test_report_parsing():
    diags = parse_verification_result({
        "diagnostics": [{
            "id": "x", "rule_id": "V001", "source": "GET /",
            "severity": "ERROR", "proof_status": "Failed",
            "description": "d", "suggestion": "s", "detail": "why",
        }]
    })
    assert diags[0].rule_id == "V001"
    assert diags[0].detail == "why"


def test_build_without_extension_gives_clear_error(monkeypatch):
    import builtins
    real = builtins.__import__

    def fake(name, *a, **k):
        if name == "vial_verify":
            raise ImportError
        return real(name, *a, **k)

    monkeypatch.setattr(builtins, "__import__", fake)
    app = Vial()
    app.get("/")(ok)
    with pytest.raises(RuntimeError, match="maturin"):
        app.build()
    assert app.verified is False


# ── End-to-end through the Rust kernel ────────────────────────────────────────

@requires_kernel
def test_valid_app_builds():
    app = Vial()
    app.get("/")(ok)
    app.get("/u/{id}")(lambda id: ok())
    app.build()
    assert app.verified


@requires_kernel
def test_callability_is_assumed_never_proven():
    app = Vial()
    app.get("/")(ok)
    app.build()
    v006 = [d for d in app.diagnostics if d.rule_id == "V006"]
    assert v006 and all(d.proof_status == "AssumedByMetadata" for d in v006)


@requires_kernel
def test_duplicate_route_rejected():
    app = Vial()
    app.get("/a")(ok)
    app.get("/a/")(ok)  # same normalized identity
    with pytest.raises(VerificationError) as e:
        app.build()
    assert any(d.rule_id == "V001" for d in e.value.diagnostics)
    assert not app.verified


@requires_kernel
def test_same_path_different_method_ok():
    app = Vial()
    app.get("/a")(ok)
    app.post("/a")(ok)
    app.build()


@requires_kernel
def test_unsupported_method_rejected():
    app = Vial()
    app.route("/a", ["CONNECT"])(ok)
    with pytest.raises(VerificationError) as e:
        app.build()
    assert any(d.rule_id == "V002" for d in e.value.diagnostics)


@requires_kernel
@pytest.mark.parametrize("path", ["noslash", "/a/{}", "/a/{id", "//a", "/a/{bad-name}"])
def test_invalid_paths_rejected(path):
    app = Vial()
    app.get(path)(ok)
    with pytest.raises(VerificationError) as e:
        app.build()
    assert any(d.rule_id == "V003" for d in e.value.diagnostics)


@requires_kernel
def test_path_param_missing_from_handler_rejected():
    app = Vial()

    @app.get("/u/{id}")
    def u(user):
        ...

    with pytest.raises(VerificationError) as e:
        app.build()
    assert any(d.rule_id == "V004" for d in e.value.diagnostics)


@requires_kernel
def test_extra_handler_param_is_warning_not_error():
    app = Vial()

    @app.get("/a")
    def a(page):
        return ok()

    app.build()  # must not raise


class _Mw:
    async def __call__(self, request, call_next):
        return await call_next(request)


@requires_kernel
def test_middleware_missing_dependency_rejected():
    app = Vial()
    app.add_middleware(_Mw(), middleware_id="auth", dependencies=["session"])
    with pytest.raises(VerificationError) as e:
        app.build()
    assert any(d.rule_id == "V009" for d in e.value.diagnostics)


@requires_kernel
def test_middleware_wrong_order_rejected_and_right_order_ok():
    bad = Vial()
    bad.add_middleware(_Mw(), middleware_id="auth", dependencies=["session"])
    bad.add_middleware(_Mw(), middleware_id="session")
    with pytest.raises(VerificationError) as e:
        bad.build()
    assert any(d.rule_id == "V010" for d in e.value.diagnostics)

    good = Vial()
    good.add_middleware(_Mw(), middleware_id="session")
    good.add_middleware(_Mw(), middleware_id="auth", dependencies=["session"])
    good.build()


@requires_kernel
def test_verification_is_deterministic():
    def make():
        app = Vial()
        app.get("/a")(ok)
        app.post("/b/{id}")(lambda id: ok())
        app.add_middleware(_Mw(), middleware_id="m")
        try:
            app.build()
        except VerificationError:
            pass
        return [(d.id, d.proof_status) for d in app.diagnostics]

    assert make() == make()
