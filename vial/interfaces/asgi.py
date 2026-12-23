"""
ASGI execution engine.

Responsibilities:
  - Accept ASGI (scope, receive, send) calls.
  - Match the request to a registered route.
  - Build the middleware pipeline.
  - Dispatch the handler (async directly; sync via run_in_executor).
  - Return 404 for unmatched routes, 405 for wrong method on a known path,
    500 for unhandled exceptions.

This module has no dependency on the verification engine.
It operates only on already-verified application state.
"""

from __future__ import annotations

import asyncio
import inspect
from typing import TYPE_CHECKING, Any, Awaitable, Callable

from vial.core.request import Request
from vial.core.response import Response, TextResponse

if TYPE_CHECKING:
    from vial.core.application import Vial
    from vial.core.routing import RouteRecord

# ASGI type aliases
Scope = dict[str, Any]
Receive = Callable[[], Awaitable[dict[str, Any]]]
Send = Callable[[dict[str, Any]], Awaitable[None]]
Handler = Callable[[Request], Awaitable[Response]]


class ASGIApp:
    """
    The ASGI callable that wraps a verified Vial application.

    Created by Vial.build() after a successful verification.
    """

    def __init__(self, app: "Vial") -> None:
        self._app = app

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        if scope["type"] == "lifespan":
            await _handle_lifespan(receive, send)
            return

        if scope["type"] != "http":
            # Ignore other scope types (e.g. websocket) in V1
            return

        request = Request(scope, receive)
        response = await self._dispatch(request)
        await response.send(send)

    async def _dispatch(self, request: Request) -> Response:
        route, path_params = self._app.registry.match(request.method, request.path)

        if route is None:
            # Check if any route matches the path with a different method (405 vs 404)
            _, any_params = self._find_any_method_match(request.path)
            if any_params is not None:
                return TextResponse("Method Not Allowed", status=405)
            return TextResponse("Not Found", status=404)

        # Inject path params into the request
        request._path_params = path_params

        # Build the endpoint callable
        endpoint = _make_endpoint(route)

        # Wrap in middleware pipeline
        pipeline = _build_pipeline(endpoint, self._app.middleware_stack)

        try:
            return await pipeline(request)
        except Exception as exc:  # noqa: BLE001
            return TextResponse(f"Internal Server Error: {exc}", status=500)

    def _find_any_method_match(self, path: str) -> tuple[Any, dict | None]:
        """
        Check if any registered route matches `path` regardless of method.
        Used to distinguish 404 from 405.
        """
        for method in ("GET", "POST", "PUT", "PATCH", "DELETE"):
            route, params = self._app.registry.match(method, path)
            if route is not None:
                return route, params
        return None, None


def _make_endpoint(route: "RouteRecord") -> Handler:
    """
    Wrap a RouteRecord's handler as an async endpoint callable.

    Sync handlers are dispatched via run_in_executor so the event loop
    is never blocked.
    """
    wants_request = "request" in inspect.signature(route.handler).parameters

    async def endpoint(request: Request) -> Response:
        kwargs: dict[str, Any] = dict(request.path_params)
        if wants_request:
            kwargs["request"] = request

        if route.is_async:
            result = await route.handler(**kwargs)
        else:
            loop = asyncio.get_event_loop()
            result = await loop.run_in_executor(
                None,
                lambda: route.handler(**kwargs),
            )

        if not isinstance(result, Response):
            raise TypeError(
                f"Handler '{route.handler_name}' returned {type(result).__name__!r}; "
                f"expected a Response instance. "
                f"Use JSONResponse(...) or TextResponse(...)."
            )
        return result

    return endpoint


def _build_pipeline(endpoint: Handler, middleware_stack: list[Any]) -> Handler:
    """
    Wrap the endpoint in the middleware stack.

    Execution order: middleware_stack[0] → [1] → … → [n] → endpoint.
    The stack is wrapped inside-out so the first registered middleware
    is the outermost layer.
    """
    pipeline: Handler = endpoint
    for mw_record in reversed(middleware_stack):
        pipeline = _wrap_middleware(mw_record.instance, pipeline)
    return pipeline


def _wrap_middleware(middleware: Any, next_handler: Handler) -> Handler:
    """Wrap a single middleware around the next handler in the chain."""
    async def wrapped(request: Request) -> Response:
        return await middleware(request, next_handler)
    return wrapped


async def _handle_lifespan(receive: Receive, send: Send) -> None:
    """
    Minimal lifespan handler.
    Uvicorn sends lifespan.startup / lifespan.shutdown events.
    We acknowledge them without doing anything special in V1.
    """
    while True:
        message = await receive()
        if message["type"] == "lifespan.startup":
            await send({"type": "lifespan.startup.complete"})
        elif message["type"] == "lifespan.shutdown":
            await send({"type": "lifespan.shutdown.complete"})
            return
