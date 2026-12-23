"""
Response abstractions.

All handlers must return a Response (or subclass).
The ASGI layer calls response.send(send) to write bytes to the client.
"""

from __future__ import annotations

import json
from typing import Any

# ASGI send callable type alias
from typing import Awaitable, Callable

Send = Callable[[dict[str, Any]], Awaitable[None]]


class Response:
    """
    Base HTTP response.

    Attributes:
        status:  HTTP status code (default 200).
        headers: List of [name, value] byte pairs.
        body:    Raw response body bytes.
    """

    def __init__(
        self,
        body: bytes | str = b"",
        status: int = 200,
        headers: dict[str, str] | None = None,
        content_type: str = "text/plain; charset=utf-8",
    ) -> None:
        self.status = status
        self.content_type = content_type

        if isinstance(body, str):
            self.body = body.encode("utf-8")
        else:
            self.body = body

        # Build the raw header list
        base_headers: dict[str, str] = {
            "content-type": content_type,
            "content-length": str(len(self.body)),
        }
        if headers:
            # User-supplied headers override defaults
            base_headers.update({k.lower(): v for k, v in headers.items()})

        self._headers: list[tuple[bytes, bytes]] = [
            (k.encode("latin-1"), v.encode("latin-1"))
            for k, v in base_headers.items()
        ]

    async def send(self, send: Send) -> None:
        """Write the response to the ASGI send channel."""
        await send({
            "type": "http.response.start",
            "status": self.status,
            "headers": self._headers,
        })
        await send({
            "type": "http.response.body",
            "body": self.body,
            "more_body": False,
        })

    def __repr__(self) -> str:
        return f"Response(status={self.status}, body={self.body[:40]!r})"


class JSONResponse(Response):
    """
    HTTP response with a JSON body.

    Serializes the given data with json.dumps and sets the Content-Type
    to application/json.
    """

    def __init__(
        self,
        data: Any,
        status: int = 200,
        headers: dict[str, str] | None = None,
    ) -> None:
        body = json.dumps(data, ensure_ascii=False).encode("utf-8")
        super().__init__(
            body=body,
            status=status,
            headers=headers,
            content_type="application/json",
        )
        self.data = data


class TextResponse(Response):
    """
    HTTP response with a plain-text body.
    """

    def __init__(
        self,
        text: str,
        status: int = 200,
        headers: dict[str, str] | None = None,
    ) -> None:
        super().__init__(
            body=text,
            status=status,
            headers=headers,
            content_type="text/plain; charset=utf-8",
        )
