"""
Core Vial application class.

The Vial class is the developer's entry point. It:
  - Accepts route registrations via decorators.
  - Accepts middleware via add_middleware().
  - On build(), triggers the full verification pipeline.
  - Exposes the ASGI callable once verified.
"""

from __future__ import annotations

import inspect
from functools import wraps
from typing import Any, Callable

from vial.core.routing import RouteRecord, RouteRegistry, make_route_record
from vial.core.response import Response


class VerificationError(Exception):
    """
    Raised by app.build() when the Rust verification kernel reports
    one or more ERROR-severity failed obligations.

    Carries the full list of Diagnostic objects from the verification report.
    """

    def __init__(self, diagnostics: list[Any]) -> None:
        self.diagnostics = diagnostics
        failed = [d for d in diagnostics if d.proof_status == "Failed" and d.severity == "ERROR"]
        lines = [f"  [{d.rule_id}] {d.source}: {d.description}" for d in failed]
        super().__init__(
            f"Vial verification failed with {len(failed)} error(s):\n" + "\n".join(lines)
        )


class MiddlewareRecord:
    """
    Metadata for a registered middleware component.
    """

    def __init__(
        self,
        middleware_id: str,
        instance: Any,
        dependencies: list[str] | None = None,
    ) -> None:
        self.middleware_id = middleware_id
        self.instance = instance
        self.dependencies: list[str] = dependencies or []
        # Check for declared depends_on on the class/instance
        if not self.dependencies and hasattr(instance, "depends_on"):
            self.dependencies = list(instance.depends_on)

    def __repr__(self) -> str:
        return f"MiddlewareRecord(id={self.middleware_id!r})"


class Vial:
    """
    The core Vial application.

    Usage::

        app = Vial()

        @app.get("/")
        def index():
            return JSONResponse({"hello": "world"})

        app.build()   # runs verification; raises VerificationError on failure
    """

    def __init__(self) -> None:
        self._registry = RouteRegistry()
        self._middleware_stack: list[MiddlewareRecord] = []
        self._verified: bool = False
        self._diagnostics: list[Any] = []
        self._asgi_app: Any | None = None

    # ── Route registration decorators ─────────────────────────────────────────

    def route(self, path: str, methods: list[str]) -> Callable:
        """
        Low-level decorator. Registers the handler for each method in `methods`.
        Prefer the specific decorators (get, post, …) over this one.
        """
        def decorator(handler: Callable) -> Callable:
            for method in methods:
                record = make_route_record(method.upper(), path, handler)
                self._registry.register(record)
            return handler
        return decorator

    def get(self, path: str) -> Callable:
        """Register a GET handler."""
        return self.route(path, ["GET"])

    def post(self, path: str) -> Callable:
        """Register a POST handler."""
        return self.route(path, ["POST"])

    def put(self, path: str) -> Callable:
        """Register a PUT handler."""
        return self.route(path, ["PUT"])

    def patch(self, path: str) -> Callable:
        """Register a PATCH handler."""
        return self.route(path, ["PATCH"])

    def delete(self, path: str) -> Callable:
        """Register a DELETE handler."""
        return self.route(path, ["DELETE"])

    # ── Middleware ────────────────────────────────────────────────────────────

    def add_middleware(
        self,
        middleware: Any,
        middleware_id: str | None = None,
        dependencies: list[str] | None = None,
    ) -> None:
        """
        Register a middleware component.

        Args:
            middleware:     Middleware instance with __call__(request, call_next).
            middleware_id:  Unique string ID for this middleware. Defaults to the
                            class name lowercased.
            dependencies:   List of middleware IDs this one depends on. Can also be
                            declared on the class as `depends_on = [...]`.
        """
        if middleware_id is None:
            middleware_id = type(middleware).__name__.lower()
        record = MiddlewareRecord(
            middleware_id=middleware_id,
            instance=middleware,
            dependencies=dependencies,
        )
        self._middleware_stack.append(record)

    # ── Build / verification ──────────────────────────────────────────────────

    def build(self) -> "Vial":
        """
        Run the verification pipeline.

        1. Serialize application metadata to ApplicationIR JSON.
        2. Call the Rust kernel via vial_verify.verify().
        3. Parse the VerificationResult JSON.
        4. If any ERROR-severity obligation failed → raise VerificationError.
        5. Otherwise → mark the app as verified and prepare the ASGI callable.

        Returns self for chaining.
        Raises VerificationError if verification fails.
        Raises RuntimeError if the vial_verify extension is not installed.
        """
        from vial.verification.bridge import run_verification
        from vial.interfaces.asgi import ASGIApp

        self._diagnostics = run_verification(
            routes=self._registry.all_routes(),
            middleware=self._middleware_stack,
        )

        failed_errors = [
            d for d in self._diagnostics
            if d.proof_status == "Failed" and d.severity == "ERROR"
        ]
        if failed_errors:
            raise VerificationError(self._diagnostics)

        self._verified = True
        self._asgi_app = ASGIApp(self)
        return self

    # ── ASGI interface ────────────────────────────────────────────────────────

    async def __call__(self, scope: dict, receive: Any, send: Any) -> None:
        """
        ASGI entry point. Delegates to the internal ASGIApp after build().
        Raises RuntimeError if build() has not been called.
        """
        if not self._verified or self._asgi_app is None:
            raise RuntimeError(
                "app.build() must be called before the ASGI server starts. "
                "Run `vial run app.py` or call app.build() explicitly."
            )
        await self._asgi_app(scope, receive, send)

    # ── Accessors ─────────────────────────────────────────────────────────────

    @property
    def registry(self) -> RouteRegistry:
        return self._registry

    @property
    def middleware_stack(self) -> list[MiddlewareRecord]:
        return self._middleware_stack

    @property
    def diagnostics(self) -> list[Any]:
        """All diagnostics from the last build(), empty before build()."""
        return self._diagnostics

    @property
    def verified(self) -> bool:
        """True after a successful build()."""
        return self._verified

    def __repr__(self) -> str:
        status = "verified" if self._verified else "unverified"
        return f"Vial({status}, {len(self._registry)} routes)"
