"""
Request abstraction over the ASGI scope/receive interface.
"""

from __future__ import annotations

import json
from typing import Any
from urllib.parse import parse_qs, urlparse

# ASGI type aliases
from typing import Awaitable, Callable

Scope = dict[str, Any]
Receive = Callable[[], Awaitable[dict[str, Any]]]


class Request:
    """
    Wraps an ASGI HTTP scope and receive callable.

    Path parameters are injected by the router after matching.
    Query parameters are parsed lazily from the scope's query string.
    The body is read lazily and cached on first access.
    """

    def __init__(self, scope: Scope, receive: Receive) -> None:
        assert scope["type"] == "http", f"Expected http scope, got {scope['type']!r}"
        self._scope = scope
        self._receive = receive
        self._body: bytes | None = None
        self._path_params: dict[str, str] = {}
        self._query_params: dict[str, list[str]] | None = None

    # ── Basic attributes ──────────────────────────────────────────────────────

    @property
    def method(self) -> str:
        """HTTP method, uppercase."""
        return self._scope["method"].upper()

    @property
    def path(self) -> str:
        """URL path, e.g. /users/42"""
        return self._scope["path"]

    @property
    def raw_path(self) -> bytes:
        return self._scope.get("raw_path", self.path.encode())

    # ── Headers ───────────────────────────────────────────────────────────────

    @property
    def headers(self) -> dict[str, str]:
        """
        Headers as a lowercase-keyed dict.
        When multiple values exist for a key, they are joined with ", ".
        """
        result: dict[str, str] = {}
        for name_b, value_b in self._scope.get("headers", []):
            name = name_b.decode("latin-1").lower()
            value = value_b.decode("latin-1")
            if name in result:
                result[name] = result[name] + ", " + value
            else:
                result[name] = value
        return result

    def get_header(self, name: str, default: str | None = None) -> str | None:
        """Get a single header by name (case-insensitive)."""
        return self.headers.get(name.lower(), default)

    # ── Query parameters ──────────────────────────────────────────────────────

    @property
    def query_string(self) -> str:
        return self._scope.get("query_string", b"").decode("latin-1")

    @property
    def query_params(self) -> dict[str, list[str]]:
        """
        Parsed query parameters. Each key maps to a list of values.
        For single-value params, use query_param(name) instead.
        """
        if self._query_params is None:
            self._query_params = parse_qs(self.query_string, keep_blank_values=True)
        return self._query_params

    def query_param(self, name: str, default: str | None = None) -> str | None:
        """Get the first value for a query parameter."""
        values = self.query_params.get(name)
        if values:
            return values[0]
        return default

    # ── Path parameters ───────────────────────────────────────────────────────

    @property
    def path_params(self) -> dict[str, str]:
        """Path parameters extracted by the router, e.g. {"id": "42"}."""
        return self._path_params

    # ── Body ──────────────────────────────────────────────────────────────────

    async def body(self) -> bytes:
        """Read and cache the full request body."""
        if self._body is None:
            chunks: list[bytes] = []
            while True:
                message = await self._receive()
                chunk = message.get("body", b"")
                if chunk:
                    chunks.append(chunk)
                if not message.get("more_body", False):
                    break
            self._body = b"".join(chunks)
        return self._body

    async def json(self) -> Any:
        """Read the body and parse it as JSON."""
        raw = await self.body()
        return json.loads(raw)

    async def text(self) -> str:
        """Read the body as a UTF-8 string."""
        raw = await self.body()
        return raw.decode("utf-8")

    # ── State (for middleware to attach data) ─────────────────────────────────

    @property
    def state(self) -> _State:
        """
        Arbitrary per-request state storage for middleware.
        Access as request.state.my_key = value.
        """
        if not hasattr(self, "_state"):
            object.__setattr__(self, "_state", _State())
        return self._state  # type: ignore[return-value]

    def __repr__(self) -> str:
        return f"Request({self.method} {self.path})"


class _State:
    """Simple namespace for per-request state."""

    def __setattr__(self, name: str, value: Any) -> None:
        object.__setattr__(self, name, value)

    def __repr__(self) -> str:
        return f"State({self.__dict__!r})"
