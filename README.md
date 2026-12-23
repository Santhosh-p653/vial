# Vial

A lightweight, verification-oriented Python web microframework with a Rust-based proof kernel.

Vial's central invariant:

> **A Vial application either has a machine-checked certificate that its configuration
> is structurally valid, or it does not start.**

Route conflicts, path/handler parameter mismatches, and middleware ordering violations
are detected before the server accepts a single request — not discovered during one.

---

## Why Vial

Python web frameworks share a common failure mode: configuration errors surface at
request time, not at startup. A duplicate route silently shadows the original. A handler
parameter name that does not match the path parameter raises a `TypeError` on the first
relevant request. Middleware registered in the wrong order breaks authentication on paths
that happen to exercise the broken sequence.

These are structural errors. They are fully characterizable from the route registry and
middleware stack alone. No request is needed to detect them.

Vial treats startup verification as a formal build step. The application metadata is
serialized and passed to a Rust verification kernel. The kernel generates proof obligations,
attempts to discharge each one, and either produces a verification certificate or refuses
to start. The result is explicit: every obligation is labeled **Proven**, **Assumed**,
or **Failed**.

For a detailed comparison with Flask, FastAPI, Starlette, and Bottle — including what
Vial borrows and what is genuinely new — see [DESIGN_RATIONALE.md](DESIGN_RATIONALE.md).

---

## Quickstart

```python
# app.py
from vial import Vial
from vial.core.response import JSONResponse

app = Vial()

@app.get("/")
def index():
    return JSONResponse({"message": "hello from Vial"})

@app.get("/users/{id}")
async def get_user(id: str):
    return JSONResponse({"user_id": id})

app.build()   # verification runs here — raises VerificationError if any check fails
```

Start the server:

```bash
vial run app.py
```

Verify configuration without starting the server:

```bash
vial check app.py
```

---

## `vial check` output

```
Vial Configuration Check
━━━━━━━━━━━━━━━━━━━━━━━

✓ OBL-V002  method-supported-GET-/users/{id}         Proven
✓ OBL-V003  path-valid-GET-/users/{id}               Proven
✓ OBL-V001  route-unique-GET-/users/{id}             Proven
✓ OBL-V004  path-params-in-handler-GET-/users/{id}   Proven
~ OBL-V006  handler-callable-GET-/users/{id}         Assumed (callability trusted from metadata)
✗ OBL-V001  route-unique-GET-/orders/{id}            FAILED

  Rule:        V001 — Duplicate route identity
  Source:      GET /orders/{id}
  Description: Duplicate route registration for GET /orders/{id}.
  Suggestion:  Remove or rename one of the conflicting route handlers.

Summary: 11 obligations — 9 proven, 1 assumed, 1 FAILED
Build: NOT VERIFIED
```

---

## Verification Rules

| ID | Scope | Severity | What is checked |
|----|-------|----------|-----------------|
| V001 | Route | ERROR | Duplicate route identity (method + normalized path) |
| V002 | Route | ERROR | Unsupported HTTP method |
| V003 | Route | ERROR | Invalid path pattern (malformed parameter syntax, consecutive/trailing slashes) |
| V004 | Route | ERROR | Path parameter declared in path but absent in handler |
| V005 | Route | WARNING | Handler parameter present but not declared as a path param (surfaces warning, build still passes) |
| V006 | Handler | ERROR | Handler is not callable (always assumed from Python metadata) |
| V007 | Handler | — | Deferred past V1 (covered by V005 warning; no query-param declaration syntax in V1) |
| V008 | Middleware | ERROR | Middleware does not implement callable `__call__(request, call_next)` |
| V009 | Middleware | ERROR | Middleware dependency declared but not registered |
| V010 | Middleware | ERROR | Middleware ordering violates declared dependency |

Each rule generates a named proof obligation. The Rust kernel independently validates
the proof term for each obligation. The application refuses to start if any mandatory
obligation fails.

---

## Verification Status

| Status | Meaning |
|--------|---------|
| **Proven** | Kernel accepted a valid proof term |
| **Assumed** | Property trusted from Python metadata — explicitly not proven |
| **Failed** | Kernel rejected the proof term — application will not start |

Properties that require executing Python code (e.g. handler callability) are always
**Assumed**, never **Proven**. This distinction is surfaced in every verification report
and documented in the architecture.

---

## Technology Stack

| Concern | Technology |
|---------|-----------|
| Public API, decorators, ASGI, CLI | Python 3.11+ |
| Verification IR, proof kernel, obligations | Rust (stable) |
| Python↔Rust binding | PyO3 |
| Build and packaging | Maturin |
| Serialization across the boundary | JSON |
| Testing | pytest (Python) + cargo test (Rust) |
| ASGI server | Uvicorn (external) |

The Rust kernel receives a JSON description of the application, runs the full
obligation pipeline, and returns structured JSON results. It has no access to
Python objects and cannot execute application code.

---

## Middleware Dependencies

Vial allows middleware to declare dependencies on other middleware:

```python
class AuthMiddleware:
    depends_on = ["session"]

    async def __call__(self, request, call_next):
        session = request.state.session  # populated by SessionMiddleware
        ...

class SessionMiddleware:
    depends_on = []

    async def __call__(self, request, call_next):
        ...

app.add_middleware(SessionMiddleware(), middleware_id="session")
app.add_middleware(AuthMiddleware(), middleware_id="auth")
```

The verification engine (V009, V010) checks that every declared dependency is
registered and that the middleware stack ordering respects the dependency graph.
This is proven at startup, not discovered at runtime.

---

## Project Structure

```
vial/
├── .github/ISSUE_TEMPLATE/     # Commercial license & bug report templates
├── vial/                       # Python package
│   ├── core/
│   │   ├── application.py      # Vial app class, build(), route decorators
│   │   ├── exceptions.py       # VialError/VialWarning hierarchy & global formatting
│   │   ├── routing.py          # RouteRecord, RouteRegistry
│   │   ├── request.py          # Request abstraction
│   │   └── response.py         # Response, JSONResponse, TextResponse
│   ├── verification/
│   │   ├── bridge.py           # Serialize Python metadata → ApplicationIR JSON
│   │   └── report.py           # Deserialize Rust JSON → Python Diagnostic list
│   ├── interfaces/
│   │   └── asgi.py             # ASGI callable, dispatch, sync bridge
│   └── cli/
│       └── commands.py         # vial run / vial check
│
├── crates/
│   └── vial_verify/            # Rust crate — verification kernel
│       └── src/
│           ├── ir/             # ApplicationIR, RouteIR, MiddlewareIR
│           ├── contracts/      # Prop, Obligation, extractor
│           ├── kernel/         # Trusted proof-checking kernel
│           ├── discharge/      # Auto-discharger (not trusted)
│           └── diagnostics.rs  # VerificationResult output
│
└── tests/                      # pytest suite (routing, verification, ASGI, CLI, exceptions)
```

---

## Documentation

| Document | Description |
|----------|-------------|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Full technical architecture: data model, verification pipeline, proof terms, kernel design, TCB, interface schemas, implementation phases |
| [DESIGN_RATIONALE.md](DESIGN_RATIONALE.md) | The problem Vial solves, comparison with Flask/FastAPI/Starlette/Bottle, what Vial borrows, what is unique, honest limitations |

---

## Requirements

- Python 3.11+
- Rust stable (1.75+) — for building the extension
- [Uvicorn](https://www.uvicorn.org/) — ASGI server

---

## Development & Packaging

```bash
# Build the Rust extension and install in editable mode
pip install maturin
maturin develop

# Run Python tests (including kernel-backed tests)
pytest

# Run Rust tests
cargo test -p vial_verify

# Check an app without starting the server
vial check app.py

# Build release wheel + source distribution for PyPI
maturin sdist --out dist
maturin build --release --out dist
```

---

## Project Status

Vial V1 is implemented, built, and passing both Rust and Python test suites:

- **Rust verification kernel (`vial_verify`):** `104 passed` via `cargo test -p vial_verify`.
- **Python framework, CLI, exceptions, ASGI, and kernel integration:** `72 passed, 0 skipped` via `pytest`.
- **Packaging:** `pyproject.toml` is configured for mixed Python/Rust PyPI builds via `maturin` (`python-packages = ["vial"]`, `module-name = "vial_verify"`).
- Note: V007 is deferred past V1 (extra handler parameters are reported via V005 as `WARNING` without failing the build).

---

## Explicitly Out of Scope (V1)

Vial V1 does not include and will not add:

- ORM or database integration
- Authentication or authorization
- Template engine
- WebSocket support
- Background task system
- Caching layer
- OpenAPI / automatic documentation
- Plugin or extension system
- GraphQL
- WSGI adapter

---

## Trusted Computing Base

The verification guarantee rests on a small, documented set of components:

| Component | Trusted for |
|-----------|------------|
| `kernel/checker.rs` | Correct proof-term/proposition matching |
| `SUPPORTED_METHODS` constant | Correct enumeration of valid HTTP methods |
| Rust standard library + serde_json | Correct JSON deserialization |
| PyO3 | Correct string passing across the Python/Rust boundary |
| Python `inspect` module | Correctly reporting function parameter names |
| `bridge.py` (~80 lines) | Correctly serializing Python metadata to IR JSON |

The auto-discharger, extractor, and application layer are outside the TCB.
Bugs in them produce failed obligations (correct diagnostics), not false verifications.

Full details: [ARCHITECTURE.md §15](ARCHITECTURE.md#15-trusted-computing-base).

---

## License

Vial is released under the **Vial Source-Available License v1.0**. It is
source-available, not an OSI-approved open-source license. The full terms are in
[LICENSE](LICENSE). In summary:

| Use | Allowed | Condition |
|-----|---------|-----------|
| Viewing and studying the source code and documentation | Free | Attribution |
| Educational use by students, teachers, and institutions | Free | Attribution |
| Academic and independent research | Free | Attribution and citation |
| Non-commercial open-source development and derivative works | Free | Attribution; derivatives stay under this license |
| Industrial migration, production deployment, or any other commercial use | Paid | Requires a signed Commercial License |

Every use, free or paid, must keep the copyright notice and include this
acknowledgement:

```
This product includes Vial, developed by Santhosh-p653.
Original source: https://github.com/Santhosh-p653/vial
```

Commercial use without a Commercial License, or any use without attribution,
is copyright infringement. The copyright holder reserves the right to take
legal action against the individual or organization responsible.

To request a Commercial License, open a request using the
[Commercial License Request issue template](https://github.com/Santhosh-p653/vial/issues/new?template=commercial-license.yml).
