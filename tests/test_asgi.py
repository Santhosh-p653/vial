"""
ASGI execution-engine tests.

These bypass the Rust kernel (see conftest.mark_built_without_kernel) and
therefore say nothing about verification.
"""

import asyncio
import threading
import time

import httpx
import pytest

from vial import Vial
from vial.core.response import JSONResponse, TextResponse
from tests.conftest import mark_built_without_kernel

pytestmark = pytest.mark.anyio


def client(app):
    mark_built_without_kernel(app)
    return httpx.AsyncClient(
        transport=httpx.ASGITransport(app=app), base_url="http://t"
    )


async def test_sync_and_async_handlers():
    app = Vial()

    @app.get("/s")
    def s():
        return TextResponse("sync")

    @app.get("/a")
    async def a():
        return TextResponse("async")

    async with client(app) as c:
        assert (await c.get("/s")).text == "sync"
        assert (await c.get("/a")).text == "async"


async def test_path_params_and_json():
    app = Vial()

    @app.get("/u/{id}")
    async def u(id):
        return JSONResponse({"id": id})

    async with client(app) as c:
        r = await c.get("/u/7")
        assert r.status_code == 200
        assert r.json() == {"id": "7"}
        assert r.headers["content-type"] == "application/json"


async def test_request_injection_and_query():
    app = Vial()

    @app.get("/q")
    def q(request):
        return JSONResponse({"x": request.query_param("x")})

    async with client(app) as c:
        assert (await c.get("/q?x=5")).json() == {"x": "5"}


async def test_post_body():
    app = Vial()

    @app.post("/echo")
    async def echo(request):
        return JSONResponse(await request.json(), status=201)

    async with client(app) as c:
        r = await c.post("/echo", json={"a": [1]})
        assert r.status_code == 201
        assert r.json() == {"a": [1]}


@pytest.mark.parametrize("m", ["put", "patch", "delete"])
async def test_other_methods(m):
    app = Vial()
    getattr(app, m)("/r")(lambda: TextResponse(m))
    async with client(app) as c:
        assert (await c.request(m.upper(), "/r")).text == m


async def test_404_and_405():
    app = Vial()
    app.get("/a")(lambda: TextResponse("a"))
    async with client(app) as c:
        assert (await c.get("/nope")).status_code == 404
        assert (await c.post("/a")).status_code == 405


async def test_handler_exception_is_500_and_server_survives():
    app = Vial()

    @app.get("/boom")
    def boom():
        raise ValueError("x")

    app.get("/ok")(lambda: TextResponse("ok"))
    async with client(app) as c:
        assert (await c.get("/boom")).status_code == 500
        assert (await c.get("/ok")).status_code == 200


async def test_non_response_return_is_500():
    app = Vial()
    app.get("/bad")(lambda: {"not": "a response"})
    async with client(app) as c:
        r = await c.get("/bad")
        assert r.status_code == 500
        assert "Response" in r.text


async def test_sync_handler_does_not_block_event_loop():
    app = Vial()

    @app.get("/slow")
    def slow():
        time.sleep(0.3)
        return TextResponse("slow")

    @app.get("/fast")
    async def fast():
        return TextResponse("fast")

    async with client(app) as c:
        slow_task = asyncio.create_task(c.get("/slow"))
        await asyncio.sleep(0.05)
        start = time.perf_counter()
        r = await c.get("/fast")
        elapsed = time.perf_counter() - start
        assert r.text == "fast"
        assert elapsed < 0.2, "fast request was blocked by the sync handler"
        assert (await slow_task).text == "slow"


async def test_sync_handler_runs_off_loop_thread():
    app = Vial()
    seen = {}

    @app.get("/t")
    def t():
        seen["thread"] = threading.get_ident()
        return TextResponse("")

    async with client(app) as c:
        await c.get("/t")
    assert seen["thread"] != threading.get_ident()


async def test_unbuilt_app_refuses_requests():
    app = Vial()
    with pytest.raises(RuntimeError, match="build"):
        await app({"type": "http"}, None, None)


async def test_lifespan():
    app = Vial()
    mark_built_without_kernel(app)
    inbox = [{"type": "lifespan.startup"}, {"type": "lifespan.shutdown"}]
    out = []

    async def receive():
        return inbox.pop(0)

    async def send(m):
        out.append(m["type"])

    await app({"type": "lifespan"}, receive, send)
    assert out == ["lifespan.startup.complete", "lifespan.shutdown.complete"]


async def test_middleware_order_and_short_circuit():
    app = Vial()
    log = []

    class Mw:
        def __init__(self, name):
            self.name = name

        async def __call__(self, request, call_next):
            log.append(f"{self.name}:in")
            resp = await call_next(request)
            log.append(f"{self.name}:out")
            return resp

    class Block:
        async def __call__(self, request, call_next):
            return TextResponse("blocked", status=403)

    app.add_middleware(Mw("a"), middleware_id="a")
    app.add_middleware(Mw("b"), middleware_id="b")
    app.get("/")(lambda: TextResponse("ok"))

    async with client(app) as c:
        await c.get("/")
    assert log == ["a:in", "b:in", "b:out", "a:out"]

    app2 = Vial()
    app2.add_middleware(Block(), middleware_id="block")
    app2.get("/")(lambda: TextResponse("ok"))
    async with client(app2) as c:
        r = await c.get("/")
        assert (r.status_code, r.text) == (403, "blocked")
