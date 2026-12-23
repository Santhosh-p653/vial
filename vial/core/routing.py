"""
Route registry — stores RouteRecord metadata and enforces structural invariants
at registration time (duplicate detection, path param extraction).

The registry does NOT perform verification. Verification is delegated to the
Rust kernel via the bridge. The registry only manages the Python-side data.
"""

from __future__ import annotations

import inspect
import re
from dataclasses import dataclass, field
from typing import Any, Callable

# Regex for a valid path parameter: {name} where name is [a-zA-Z_][a-zA-Z0-9_]*
_PARAM_RE = re.compile(r"\{([a-zA-Z_][a-zA-Z0-9_]*)\}")

# Parameters that are framework-injected and should not be treated as path params
_FRAMEWORK_PARAMS = frozenset({"request", "self", "cls"})


@dataclass
class RouteRecord:
    """
    Immutable metadata for a single registered route.
    Created at decoration time; never mutated after creation.
    """

    method: str
    """Uppercase HTTP method: GET, POST, PUT, PATCH, DELETE."""

    path: str
    """Raw registered path string: /users/{id}"""

    handler: Callable[..., Any]
    """The original handler callable."""

    path_param_names: list[str]
    """Parameter names extracted from the path pattern: ["id"]"""

    handler_param_names: list[str]
    """
    Parameter names from the handler's Python signature,
    excluding framework-injected params (request, self, cls).
    """

    is_async: bool
    """True if the handler is a coroutine function."""

    handler_name: str
    """Qualified name of the handler, used in diagnostics."""

    @property
    def identity(self) -> tuple[str, str]:
        """
        Route identity used for uniqueness checks.
        (uppercase method, normalized path)
        """
        return (self.method.upper(), _normalize_path(self.path))

    def __repr__(self) -> str:
        return f"RouteRecord({self.method} {self.path} -> {self.handler_name})"


def _normalize_path(path: str) -> str:
    """
    Normalize a path for identity comparison.
    - Strips trailing slash unless root.
    - Collapses consecutive slashes.
    - Lowercases.
    """
    # Collapse consecutive slashes
    normalized = re.sub(r"/+", "/", path.lower())
    # Strip trailing slash unless root
    if len(normalized) > 1 and normalized.endswith("/"):
        normalized = normalized[:-1]
    return normalized or "/"


def _extract_path_params(path: str) -> list[str]:
    """Extract parameter names from a path pattern like /users/{id}/posts/{slug}."""
    return _PARAM_RE.findall(path)


def _extract_handler_params(handler: Callable[..., Any]) -> list[str]:
    """
    Extract the handler's parameter names via inspect.signature,
    excluding framework-injected parameters.
    """
    try:
        sig = inspect.signature(handler)
    except (ValueError, TypeError):
        return []
    return [
        name
        for name, param in sig.parameters.items()
        if name not in _FRAMEWORK_PARAMS
        and param.kind not in (
            inspect.Parameter.VAR_POSITIONAL,
            inspect.Parameter.VAR_KEYWORD,
        )
    ]


def make_route_record(method: str, path: str, handler: Callable[..., Any]) -> RouteRecord:
    """
    Build a RouteRecord from a method, path, and handler.
    Does not perform verification — that happens in the Rust kernel.
    """
    return RouteRecord(
        method=method.upper(),
        path=path,
        handler=handler,
        path_param_names=_extract_path_params(path),
        handler_param_names=_extract_handler_params(handler),
        is_async=inspect.iscoroutinefunction(handler),
        handler_name=getattr(handler, "__qualname__", getattr(handler, "__name__", repr(handler))),
    )


class RouteRegistry:
    """
    Stores all registered RouteRecords.
    Tracks route identities to allow the verification engine to check uniqueness.
    Does NOT raise on duplicates at registration time — that is the kernel's job.
    """

    def __init__(self) -> None:
        self._routes: list[RouteRecord] = []

    def register(self, record: RouteRecord) -> None:
        """Add a route record to the registry."""
        self._routes.append(record)

    def all_routes(self) -> list[RouteRecord]:
        """Return all registered routes in registration order."""
        return list(self._routes)

    def match(self, method: str, path: str) -> tuple[RouteRecord | None, dict[str, str]]:
        """
        Find the first matching route for the given method and path.
        Returns (RouteRecord, path_params_dict) or (None, {}) if no match.

        Path matching uses simple segment-by-segment comparison.
        """
        method_upper = method.upper()
        for record in self._routes:
            if record.method != method_upper:
                continue
            params = _match_path(record.path, path)
            if params is not None:
                return record, params
        return None, {}

    def __len__(self) -> int:
        return len(self._routes)

    def __repr__(self) -> str:
        return f"RouteRegistry({len(self._routes)} routes)"


def _match_path(pattern: str, actual: str) -> dict[str, str] | None:
    """
    Match `actual` against `pattern`.
    Returns a dict of path params if matched, or None if not matched.

    Pattern segments:
    - Literal: must equal the actual segment exactly.
    - {name}: matches any non-empty segment; captured as name.
    """
    pattern_parts = pattern.strip("/").split("/") if pattern != "/" else []
    actual_parts = actual.strip("/").split("/") if actual != "/" else []

    # Handle root path
    if pattern == "/" and actual in ("/", ""):
        return {}

    if len(pattern_parts) != len(actual_parts):
        return None

    params: dict[str, str] = {}
    for p_seg, a_seg in zip(pattern_parts, actual_parts):
        m = _PARAM_RE.fullmatch(p_seg)
        if m:
            param_name = m.group(1)
            if not a_seg:
                return None
            params[param_name] = a_seg
        else:
            if p_seg != a_seg:
                return None

    return params
