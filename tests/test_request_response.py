import json

import pytest

from vial.core.request import Request
from vial.core.response import JSONResponse, Response, TextResponse

pytestmark = pytest.mark.anyio


def make_request(body=b"", query=b"", headers=None, method="POST", path="/x"):
    scope = {
        "type": "http",
        "method": method,
        "path": path,
        "query_string": query,
        "headers": headers or [],
    }
    sent = False

    async def receive():
        nonlocal sent
        if sent:
            return {"type": "http.disconnect"}
        sent = True
        return {"type": "http.request", "body": body, "more_body": False}

    return Request(scope, receive)


def test_query_params():
    r = make_request(query=b"a=1&a=2&b=x")
    assert r.query_params == {"a": ["1", "2"], "b": ["x"]}
    assert r.query_param("a") == "1"
    assert r.query_param("missing", "d") == "d"


def test_headers_case_insensitive_and_joined():
    r = make_request(headers=[(b"X-A", b"1"), (b"x-a", b"2")])
    assert r.get_header("X-a") == "1, 2"


async def test_json_body():
    r = make_request(body=b'{"k": 1}')
    assert await r.json() == {"k": 1}


async def test_body_chunks_and_cache():
    chunks = [
        {"body": b"ab", "more_body": True},
        {"body": b"cd", "more_body": False},
    ]

    async def receive():
        return chunks.pop(0)

    r = Request({"type": "http", "method": "POST", "path": "/"}, receive)
    assert await r.body() == b"abcd"
    assert await r.body() == b"abcd"  # cached, receive not called again


async def test_invalid_json_raises():
    r = make_request(body=b"nope")
    with pytest.raises(json.JSONDecodeError):
        await r.json()


def test_request_rejects_non_http_scope():
    with pytest.raises(AssertionError):
        Request({"type": "websocket"}, None)


def test_json_response():
    r = JSONResponse({"a": 1}, status=201, headers={"X-T": "y"})
    assert r.status == 201
    assert json.loads(r.body) == {"a": 1}
    hdrs = dict(r._headers)
    assert hdrs[b"content-type"] == b"application/json"
    assert hdrs[b"x-t"] == b"y"
    assert hdrs[b"content-length"] == str(len(r.body)).encode()


def test_text_response_unicode_length():
    r = TextResponse("héllo")
    assert dict(r._headers)[b"content-length"] == b"6"


async def test_response_send_sequence():
    msgs = []

    async def send(m):
        msgs.append(m)

    await Response(b"hi", status=204).send(send)
    assert msgs[0]["type"] == "http.response.start"
    assert msgs[0]["status"] == 204
    assert msgs[1] == {"type": "http.response.body", "body": b"hi", "more_body": False}
