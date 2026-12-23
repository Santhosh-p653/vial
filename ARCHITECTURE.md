# Vial — Architecture

This document is the authoritative technical reference for Vial's internal design.
It covers every major component, the data that flows between them, the verification pipeline,
and the precise boundaries of the trusted computing base.

---

## Table of Contents

1. [Design Philosophy](#1-design-philosophy)
2. [Technology Stack](#2-technology-stack)
3. [Repository Layout](#3-repository-layout)
4. [Component Map](#4-component-map)
5. [Data Model](#5-data-model)
6. [Verification Pipeline](#6-verification-pipeline)
7. [The Restricted Contract Language](#7-the-restricted-contract-language)
8. [Proof Terms and the Kernel](#8-proof-terms-and-the-kernel)
9. [Obligation Generation](#9-obligation-generation)
10. [Auto-Discharger](#10-auto-discharger)
11. [Python–Rust Interface](#11-python-rust-interface)
12. [ASGI Execution Engine](#12-asgi-execution-engine)
13. [Middleware Pipeline](#13-middleware-pipeline)
14. [CLI](#14-cli)
15. [Trusted Computing Base](#15-trusted-computing-base)
16. [Verification Status Taxonomy](#16-verification-status-taxonomy)
17. [Implementation Phases](#17-implementation-phases)
18. [Explicitly Out of Scope](#18-explicitly-out-of-scope)

---

## 1. Design Philosophy

Vial has one central invariant:

> **A Vial application either has a machine-checked certificate that its configuration
> is structurally valid, or it does not start.**

Every other decision follows from this. The framework is split along a hard boundary:

- **Python** owns the developer-facing API, request/response handling, and ASGI execution.
- **Rust** owns verification. It receives a serialized description of the application,
  runs a proof-obligation pipeline, checks every proof term through a small trusted kernel,
  and returns a structured result. It never executes Python code.

This split means the verification result cannot be influenced by Python-layer logic errors.
The Rust kernel is the only component that decides whether a build is verified.

### What "verified" means in Vial

Vial verifies **structural and configuration properties** of the application before it starts.
It does not verify handler correctness, runtime behavior, or external system interactions.
Properties that require executing handler code are explicitly labelled as *assumed*, not proven.
The document in §16 lists every property and its precise status.

---

## 2. Technology Stack

| Concern | Technology | Rationale |
|---|---|---|
| Public API, decorators, ASGI, CLI | Python 3.11+ | Developer ergonomics, ecosystem |
| Verification IR, kernel, obligations, discharge | Rust (stable) | Memory safety, determinism, speed, no GC pauses during verification |
| Python↔Rust binding | PyO3 | Mature, well-maintained, zero-copy string passing |
| Build and packaging | Maturin | First-class PyO3 packaging, works with pip |
| Serialization across the boundary | JSON (serde_json + Python json) | Simple, debuggable, language-agnostic |
| Testing (Python) | pytest | Standard |
| Testing (Rust) | cargo test | Standard |
| ASGI server | Uvicorn (external dependency) | Reference ASGI implementation |

**Minimum versions:** Python 3.11, Rust stable (1.75+), PyO3 0.21+, Maturin 1.4+.

---

## 3. Repository Layout

```
vial/
├── vial/                              # Python package
│   ├── __init__.py                    # Public re-exports
│   ├── core/
│   │   ├── application.py             # Vial class, build(), route decorators
│   │   ├── routing.py                 # RouteRecord, RouteRegistry
│   │   ├── request.py                 # Request abstraction over ASGI scope/receive
│   │   └── response.py                # Response, JSONResponse, TextResponse
│   ├── verification/
│   │   ├── __init__.py
│   │   ├── bridge.py                  # Serialize Python metadata → ApplicationIR JSON
│   │   └── report.py                  # Deserialize Rust JSON → Python Diagnostic list
│   ├── interfaces/
│   │   └── asgi.py                    # ASGI callable, route dispatch, sync bridge
│   └── cli/
│       └── commands.py                # vial run / vial check
│
├── vial_verify/                       # Rust crate (compiled to Python extension via PyO3)
│   ├── Cargo.toml
│   └── src/
│       ├── lib.rs                     # PyO3 entry point: verify(json) -> json
│       ├── ir/
│       │   ├── mod.rs
│       │   ├── route.rs               # RouteIR, MethodIR, PathIR
│       │   ├── handler.rs             # HandlerIR
│       │   └── middleware.rs          # MiddlewareIR, dependency edges
│       ├── contracts/
│       │   ├── mod.rs
│       │   ├── propositions.rs        # Prop enum — the full logic
│       │   ├── obligations.rs         # Obligation, ObligationSet
│       │   └── extractor.rs           # ApplicationIR → ObligationSet
│       ├── kernel/
│       │   ├── mod.rs
│       │   ├── checker.rs             # Trusted proof-checking kernel
│       │   └── proof_terms.rs         # ProofTerm enum
│       ├── discharge/
│       │   ├── mod.rs
│       │   └── auto.rs                # Auto-discharger: build + check proof terms
│       └── diagnostics.rs             # VerificationResult, output JSON schema
│
├── tests/
│   ├── test_routing.py
│   ├── test_verification.py
│   ├── test_asgi.py
│   ├── test_request_response.py
│   └── test_cli.py
│
├── pyproject.toml                     # Maturin build config
├── Cargo.toml                         # Workspace root
├── README.md
├── ARCHITECTURE.md                    # This file
└── DESIGN_RATIONALE.md
```

---

## 4. Component Map

```
┌─────────────────────────────────────────────────────────┐
│                      Python Layer                       │
│                                                         │
│  Vial app          RouteRegistry    Middleware stack    │
│  (application.py)  (routing.py)     (application.py)   │
│       │                  │                  │           │
│       └──────────────────┴──────────────────┘           │
│                          │                              │
│                    bridge.py                            │
│                (serialize to JSON)                      │
└──────────────────────────┬──────────────────────────────┘
                           │  ApplicationIR JSON
              ─────────────▼─────────────
              │       PyO3 boundary      │
              ───────────────────────────
                           │
┌──────────────────────────▼──────────────────────────────┐
│                      Rust Layer                         │
│                                                         │
│  ir/            contracts/          kernel/             │
│  Deserialize    Extract             Check proof         │
│  JSON → IR  →   obligations    →    terms               │
│                                         │               │
│                 discharge/              │               │
│                 Build proof terms ──────┘               │
│                                         │               │
│                 diagnostics.rs          │               │
│                 Collect results ◄───────┘               │
└──────────────────────────┬──────────────────────────────┘
                           │  VerificationResult JSON
              ─────────────▼─────────────
              │       PyO3 boundary      │
              ───────────────────────────
                           │
┌──────────────────────────▼──────────────────────────────┐
│                      Python Layer                       │
│                                                         │
│  report.py: deserialize → list[Diagnostic]              │
│                                                         │
│  application.py: if any FAILED mandatory obligation     │
│                  → raise VerificationError              │
│                  else → allow ASGI server to start      │
└─────────────────────────────────────────────────────────┘
```

---

## 5. Data Model

### Python side

```python
@dataclass
class RouteRecord:
    method: str                      # Uppercase: GET, POST, PUT, PATCH, DELETE
    path: str                        # Raw path: /users/{id}
    handler: Callable
    path_param_names: list[str]      # Extracted: ["id"]
    handler_param_names: list[str]   # From inspect: ["id", "request"]
    is_async: bool
    handler_name: str                # For diagnostics

@dataclass
class MiddlewareRecord:
    middleware_id: str
    callable: Any
    dependencies: list[str]          # IDs of middleware this one depends on

@dataclass
class Diagnostic:
    severity: Severity               # ERROR | WARNING
    rule_id: str                     # "V001" … "V010"
    obligation_id: str               # "OBL-route-unique-GET-/users/{id}"
    route: str | None                # "GET /users/{id}" or None
    description: str
    suggestion: str | None
    proof_status: ProofStatus        # Proven | Assumed | Failed

class Severity(Enum):
    ERROR = "ERROR"
    WARNING = "WARNING"

class ProofStatus(Enum):
    PROVEN = "Proven"
    ASSUMED = "AssumedByMetadata"
    FAILED = "Failed"
```

### Rust side (IR)

```rust
// Deserialized from Python JSON
pub struct ApplicationIR {
    pub routes: Vec<RouteIR>,
    pub middleware: Vec<MiddlewareIR>,
}

pub struct RouteIR {
    pub method: String,
    pub path: String,
    pub path_params: Vec<String>,
    pub handler_params: Vec<String>,
    pub handler_name: String,
    pub is_async: bool,
}

pub struct MiddlewareIR {
    pub id: String,
    pub dependencies: Vec<String>,
    pub has_call: bool,
}
```

### Route identity

Route uniqueness is defined as:

```
RouteIdentity = (uppercase(method), normalize(path))
```

Path normalization: lowercase, strip trailing slash (except root `/`), collapse consecutive slashes.

Two routes conflict if and only if their `RouteIdentity` is equal.

---

## 6. Verification Pipeline

```
app.build() called
       │
       ▼
1. bridge.py
   Collect all RouteRecord + MiddlewareRecord from registry
   Serialize to ApplicationIR JSON
       │
       ▼
2. vial_verify.verify(json_str)   [PyO3 call]
       │
       ├─ 2a. ir/: serde_json::from_str → ApplicationIR
       │
       ├─ 2b. contracts/extractor: ApplicationIR → ObligationSet
       │        One Obligation per contract (see §9)
       │
       ├─ 2c. discharge/auto: for each Obligation
       │        attempt to construct ProofTerm
       │        call kernel::checker::check(term, prop)
       │        record CheckResult → update ObligationStatus
       │
       └─ 2d. diagnostics: collect all results → VerificationResult JSON
       │
       ▼
3. report.py
   serde JSON → list[Diagnostic]
       │
       ▼
4. application.py
   if any Diagnostic with severity=ERROR and proof_status=Failed:
       raise VerificationError(diagnostics)
   else:
       self._verified = True
       return self   # server may now start
```

`VerificationError` carries the full diagnostic list. The ASGI callable checks `self._verified`
on first invocation and raises if `build()` was not called or failed.

---

## 7. The Restricted Contract Language

Vial's logic is intentionally minimal. Every proposition is decidable by inspection of
finite metadata. There is no quantification over infinite domains, no higher-order reasoning,
and no path semantics.

```rust
pub enum Prop {
    // Atomic — route level
    MethodIsSupported(String),
    PathIsValid(String),
    RouteIsUnique {
        method: String,
        path: String,
        all_routes: Vec<(String, String)>,
    },
    PathParamsSubsetOfHandler {
        path_params: Vec<String>,
        handler_params: Vec<String>,
    },
    HandlerParamsSubsetOfPathParams {
        handler_params: Vec<String>,
        path_params: Vec<String>,
    },
    HandlerIsCallable {
        handler_name: String,
    },

    // Atomic — middleware level
    MiddlewareImplementsInterface {
        middleware_id: String,
        has_call: bool,
    },
    DependencyIsRegistered {
        dependent: String,
        dependency: String,
        registered_ids: Vec<String>,
    },
    OrderingRespectsDependency {
        before: String,
        after: String,
        ordering: Vec<String>,
    },

    // Compound
    And(Box<Prop>, Box<Prop>),
    All(Vec<Prop>),
}
```

The supported HTTP methods are a **compile-time constant** in the Rust crate:

```rust
const SUPPORTED_METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE"];
```

This constant is part of the trusted computing base. Changing it requires a Rust recompile.

---

## 8. Proof Terms and the Kernel

### Proof terms

```rust
pub enum ProofTerm {
    // Primitives
    MethodInAllowedSet {
        method: String,
        checked_against: Vec<String>,
    },
    PathSegmentsValid {
        path: String,
        segments: Vec<SegmentCheck>,
    },
    SetIsSubset {
        subset: Vec<String>,
        superset: Vec<String>,
    },
    AllIdentitiesDistinct {
        identities: Vec<(String, String)>,
    },
    PositionPrecedes {
        item_a: String,
        item_b: String,
        in_list: Vec<String>,
    },
    MemberOf {
        item: String,
        collection: Vec<String>,
    },
    InterfacePresent {
        middleware_id: String,
        attribute: String,
    },

    // Combinators
    AndIntro(Box<ProofTerm>, Box<ProofTerm>),
    AllIntro(Vec<ProofTerm>),

    // Explicit assumption — NEVER produces CheckResult::Valid
    TrustMetadata {
        reason: String,
    },
}

pub struct SegmentCheck {
    pub segment: String,
    pub kind: SegmentKind,
}

pub enum SegmentKind {
    Literal,                   // "/users"
    Parameter { name: String }, // "/{id}"
}
```

### The kernel

The kernel is `kernel/checker.rs`. It is the only component that must be correct for the
verification guarantee to hold.

**Design constraints on the kernel:**
- No external crate dependencies beyond `serde` (for the IR types it receives).
- No heap allocation in the checking path beyond what the proof terms themselves contain.
- Every match arm must either return `Valid`, `Invalid`, or `Assumed`. No arm may return `Valid` for a `TrustMetadata` term.
- Mismatched `(ProofTerm, Prop)` pairs always return `Invalid`.

```rust
pub enum CheckResult {
    Valid,
    Assumed(String),          // labelled, explicit — not Valid
    Invalid(String),          // reason
}

/// Trusted computing base entry point.
pub fn check(term: &ProofTerm, prop: &Prop) -> CheckResult {
    match (term, prop) {

        (ProofTerm::MethodInAllowedSet { method, checked_against },
         Prop::MethodIsSupported(m)) => {
            if checked_against == SUPPORTED_METHODS
                && method.to_uppercase() == *m
                && SUPPORTED_METHODS.contains(&m.as_str())
            {
                CheckResult::Valid
            } else {
                CheckResult::Invalid(format!("'{}' is not a supported HTTP method", m))
            }
        }

        (ProofTerm::PathSegmentsValid { path, segments },
         Prop::PathIsValid(p)) => {
            // path must start with /, segments must be valid literals or {name}
            check_path_segments(path, segments, p)
        }

        (ProofTerm::AllIdentitiesDistinct { identities },
         Prop::RouteIsUnique { method, path, all_routes }) => {
            check_route_uniqueness(identities, method, path, all_routes)
        }

        (ProofTerm::SetIsSubset { subset, superset },
         Prop::PathParamsSubsetOfHandler { path_params, handler_params }) => {
            if subset == path_params && superset == handler_params
                && subset.iter().all(|p| superset.contains(p))
            {
                CheckResult::Valid
            } else {
                let missing: Vec<_> = subset.iter()
                    .filter(|p| !superset.contains(p))
                    .collect();
                CheckResult::Invalid(format!("path params not in handler: {:?}", missing))
            }
        }

        (ProofTerm::TrustMetadata { reason }, _) =>
            CheckResult::Assumed(reason.clone()),

        _ => CheckResult::Invalid("proof term shape does not match proposition".into()),
    }
}
```

The kernel is approximately 150 lines. It has no internal state and is pure functional.
The same input always produces the same output.

---

## 9. Obligation Generation

The extractor (`contracts/extractor.rs`) walks `ApplicationIR` and emits one `Obligation`
per verification contract. The mapping is fixed and deterministic.

```rust
pub struct Obligation {
    pub id: String,
    pub rule_id: String,
    pub proposition: Prop,
    pub source: String,
    pub severity: Severity,
    pub status: ObligationStatus,
}

pub enum ObligationStatus {
    Pending,
    Discharged(ProofTerm, CheckResult),
    Failed(String),
}
```

### Rule → Obligation mapping

| Rule | Obligation ID pattern | Proposition | Severity |
|------|-----------------------|-------------|----------|
| V001 | `route-unique-{METHOD}-{path}` | `RouteIsUnique` | ERROR |
| V002 | `method-supported-{METHOD}-{path}` | `MethodIsSupported` | ERROR |
| V003 | `path-valid-{METHOD}-{path}` | `PathIsValid` | ERROR |
| V004 | `path-params-in-handler-{METHOD}-{path}` | `PathParamsSubsetOfHandler` | ERROR |
| V005 | `handler-params-known-{METHOD}-{path}` | `HandlerParamsSubsetOfPathParams` | WARNING |
| V006 | `handler-callable-{METHOD}-{path}` | `HandlerIsCallable` | ERROR |
| V007 | `handler-sig-covered-{METHOD}-{path}` | Deferred past V1 (covered by V005 warning) | — |
| V008 | `mw-interface-{id}` | `MiddlewareImplementsInterface` | ERROR |
| V009 | `dep-registered-{id}-{dep}` | `DependencyIsRegistered` | ERROR |
| V010 | `dep-order-{before}-{after}` | `OrderingRespectsDependency` | ERROR |

V001 (`RouteIsUnique`) is generated **once per route** but checked against all routes.
The proof term carries all registered identities. If any two are identical, the kernel rejects.

V006 (`HandlerIsCallable`) is always discharged as `TrustMetadata`, because callability
requires executing Python. The result is always `Assumed`, never `Valid`.
A `vial check` command reports this honestly: the handler's callability is assumed, not proven.

---

## 10. Auto-Discharger

`discharge/auto.rs` attempts to construct a valid `ProofTerm` for every `Obligation`.
It calls the kernel to validate the term it constructs. If the kernel returns `Invalid`,
the obligation status is set to `Failed`.

The discharger is **not** part of the trusted computing base. It may contain bugs.
If it constructs an incorrect proof term, the kernel rejects it.
The discharger cannot make the kernel accept a false proposition.

```rust
pub fn discharge_all(obligations: &mut ObligationSet, ir: &ApplicationIR) {
    for obligation in obligations.iter_mut() {
        let term = build_proof_term(&obligation.proposition, ir);
        let result = kernel::checker::check(&term, &obligation.proposition);
        obligation.status = match result {
            CheckResult::Valid    => ObligationStatus::Discharged(term, result),
            CheckResult::Assumed(r) => ObligationStatus::Discharged(term,
                                        CheckResult::Assumed(r)),
            CheckResult::Invalid(r) => ObligationStatus::Failed(r),
        };
    }
}
```

---

## 11. Python–Rust Interface

The interface is a single PyO3 function:

```rust
#[pyfunction]
pub fn verify(app_ir_json: &str) -> PyResult<String> {
    let ir: ApplicationIR = serde_json::from_str(app_ir_json)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let result = run_verification(ir);
    Ok(serde_json::to_string(&result).unwrap())
}
```

```python
# bridge.py
import json
from vial_verify import verify   # compiled Rust extension

def run_verification(routes: list[RouteRecord],
                     middleware: list[MiddlewareRecord]) -> list[Diagnostic]:
    payload = {
        "routes": [_serialize_route(r) for r in routes],
        "middleware": [_serialize_middleware(m) for m in middleware],
    }
    result_json = verify(json.dumps(payload))
    return _parse_result(json.loads(result_json))
```

**Interface stability contract:**
- The JSON schema for `ApplicationIR` input and `VerificationResult` output is versioned.
- The schema version is included in both payloads.
- Mismatched versions produce a `VerificationError` with a clear message.

### ApplicationIR JSON schema

```json
{
  "schema_version": "1",
  "routes": [
    {
      "method": "GET",
      "path": "/users/{id}",
      "path_params": ["id"],
      "handler_params": ["id"],
      "handler_name": "get_user",
      "is_async": true
    }
  ],
  "middleware": [
    {
      "id": "auth",
      "dependencies": [],
      "has_call": true
    }
  ]
}
```

### VerificationResult JSON schema

```json
{
  "schema_version": "1",
  "verified_build": false,
  "diagnostics": [
    {
      "id": "route-unique-GET-/users/{id}",
      "rule_id": "V001",
      "source": "GET /users/{id}",
      "severity": "ERROR",
      "proof_status": "Failed",
      "description": "Route identity (GET, /users/{id}) must be unique across the registry.",
      "suggestion": "Remove or rename one of the conflicting route handlers.",
      "detail": "duplicate route identity: (GET, /users/{id})"
    }
  ],
  "summary": {
    "total": 12,
    "proven": 10,
    "assumed": 1,
    "failed": 1,
    "warnings": 0
  }
}
```

---

## 12. ASGI Execution Engine

Vial implements the standard ASGI HTTP interface. No WSGI adapter exists.

```python
# interfaces/asgi.py

class ASGIApp:
    def __init__(self, app: "Vial") -> None:
        self._app = app

    async def __call__(
        self,
        scope: Scope,
        receive: Receive,
        send: Send,
    ) -> None:
        if scope["type"] != "http":
            return  # ignore lifespan and websocket scopes in V1

        if not self._app._verified:
            raise RuntimeError(
                "app.build() must be called before the ASGI server starts"
            )

        request = Request(scope, receive)
        response = await self._dispatch(request)
        await response.send(send)

    async def _dispatch(self, request: Request) -> Response:
        route, path_params = self._app.registry.match(
            request.method, request.path
        )
        if route is None:
            return Response(status=404, body=b"Not Found")

        request._path_params = path_params

        # Build the middleware chain around the handler
        handler = self._make_handler(route)
        pipeline = self._build_pipeline(handler)
        return await pipeline(request)

    def _make_handler(self, route: RouteRecord) -> Callable:
        async def call_handler(request: Request) -> Response:
            kwargs = {**request.path_params}
            if route.is_async:
                result = await route.handler(**kwargs)
            else:
                loop = asyncio.get_event_loop()
                result = await loop.run_in_executor(
                    None,
                    lambda: route.handler(**kwargs)
                )
            if isinstance(result, Response):
                return result
            raise TypeError(
                f"Handler '{route.handler_name}' must return a Response instance"
            )
        return call_handler
```

### Synchronous handler dispatch

Synchronous handlers are dispatched via `loop.run_in_executor(None, ...)`, which submits
them to the default `ThreadPoolExecutor`. The event loop is never blocked.

Async handlers are `await`ed directly.

The distinction is determined at registration time and stored in `RouteRecord.is_async`.

---

## 13. Middleware Pipeline

Middleware is registered as a stack. The pipeline is built inside-out:
the last registered middleware is the outermost wrapper.

```python
# Middleware interface (duck-typed, verified structurally by V008)
class Middleware:
    async def __call__(
        self,
        request: Request,
        call_next: Callable[[Request], Awaitable[Response]],
    ) -> Response:
        ...
```

```python
def _build_pipeline(self, handler: Callable) -> Callable:
    pipeline = handler
    for mw in reversed(self._app.middleware_stack):
        pipeline = _wrap(mw, pipeline)
    return pipeline

def _wrap(middleware: Any, next_handler: Callable) -> Callable:
    async def wrapped(request: Request) -> Response:
        return await middleware(request, next_handler)
    return wrapped
```

Middleware execution order: `mw[0]` → `mw[1]` → ... → `mw[n]` → handler.

Dependency ordering is enforced by the verification engine (V009, V010) before the server starts.
The pipeline itself does not re-check ordering at runtime.

---

## 14. CLI

Vial provides two commands, implemented with `argparse`. No third-party CLI framework.

### `vial run <file>`

1. Import the Python module at `<file>`.
2. Locate the `Vial` instance (by scanning module globals for `isinstance(obj, Vial)`).
3. Call `app.build()`. If verification fails, print diagnostics and exit 1.
4. Call `uvicorn.run(app, host=host, port=port)`.

### `vial check <file>`

1. Import the Python module at `<file>`.
2. Locate the `Vial` instance.
3. Call `app.build()`.
4. Print the full diagnostic report (all obligations, proof status, suggestions).
5. Exit 0 if no ERRORs. Exit 1 if any ERRORs.

The `check` command never starts a server. It is safe to run in CI.

```
$ vial check app.py

Vial Configuration Check
━━━━━━━━━━━━━━━━━━━━━━━

✓ OBL-V002  method-supported-GET-/              Proven
✓ OBL-V003  path-valid-GET-/                    Proven
✓ OBL-V001  route-unique-GET-/                  Proven
✓ OBL-V004  path-params-in-handler-GET-/        Proven
~ OBL-V006  handler-callable-GET-/              Assumed (callability trusted from metadata)
✗ OBL-V001  route-unique-GET-/users/{id}        FAILED

  Rule:        V001 — Duplicate route identity
  Source:      GET /users/{id}
  Description: Duplicate route registration for GET /users/{id}.
  Suggestion:  Remove or rename one of the conflicting route handlers.

Summary: 11 obligations — 9 proven, 1 assumed, 1 FAILED
Build: NOT VERIFIED
```

---

## 15. Trusted Computing Base

The TCB is the set of components that must be correct for Vial's verification guarantee to hold.

| Component | Lines (approx.) | What it is trusted for |
|---|---|---|
| `kernel/checker.rs` | ~150 | Correct proof-term/proposition matching |
| `kernel/proof_terms.rs` | ~60 | Correct definition of the `ProofTerm` type |
| `contracts/propositions.rs` | ~50 | Correct definition of the `Prop` type |
| `SUPPORTED_METHODS` constant | 1 | Correct enumeration of valid HTTP methods |
| Rust standard library + serde_json | external | Correct JSON deserialization |
| PyO3 | external | Correct string passing across the Python/Rust boundary |
| Python `inspect` module | external | Correctly reporting function parameter names |
| `bridge.py` | ~80 | Correctly serializing Python metadata to IR JSON |

Everything not on this list is verified *by* the kernel, not trusted.

The discharger, the extractor, the IR structs, and the Python application layer
are all outside the TCB. Bugs in them can cause obligations to fail (generating
correct diagnostics), but cannot cause the kernel to accept a false proof.

---

## 16. Verification Status Taxonomy

| Property | Status | Mechanism | Note |
|---|---|---|---|
| Route uniqueness | **Proven** | Kernel checks `AllIdentitiesDistinct` | Deterministic |
| HTTP method validity | **Proven** | Kernel checks `MethodInAllowedSet` | Against compile-time constant |
| Path pattern validity | **Proven** | Kernel checks `PathSegmentsValid` | Segment-by-segment |
| Path params ⊆ handler params | **Proven** | Kernel checks `SetIsSubset` | |
| Handler params ⊆ path params | **Proven** | Kernel checks `SetIsSubset` | WARNING severity |
| Middleware ordering | **Proven** | Kernel checks `PositionPrecedes` | |
| Middleware dependency registered | **Proven** | Kernel checks `MemberOf` | |
| Handler is callable | **Assumed** | `TrustMetadata` — Python metadata | Never `Valid` |
| Handler executes correctly | **Not in scope** | V1 does not execute handlers | |
| Middleware correctness | **Not in scope** | V1 checks interface + ordering only | |
| Runtime request validity | **Not in scope** | Handled at request time | |
| Response schema validity | **Not in scope** | | |

Properties marked **Proven** have a machine-checked proof term accepted by the kernel.
Properties marked **Assumed** have an explicit `TrustMetadata` term — no proof exists.
Properties marked **Not in scope** are not addressed by the verification engine.

---

## 17. Implementation Phases

Each phase must have zero failing tests before the next begins.

| Phase | Deliverable | Test scope |
|---|---|---|
| 1 | Rust IR structs + serde JSON round-trip. Python bridge serializer. | Rust: IR JSON round-trip. Python: bridge output shape. |
| 2 | Rust `Prop` + `Obligation` + extractor. | Rust: correct obligation count and types for sample IR. |
| 3 | Rust `ProofTerm` + kernel checker. | Rust: valid terms → Valid, invalid → Invalid, TrustMetadata → Assumed. |
| 4 | Rust auto-discharger. Full Rust pipeline: IR → obligations → discharge → result. | Rust: all 10 rules, valid and invalid cases. |
| 5 | Python `RouteRecord`, `RouteRegistry`, `Vial` app + `build()`. | Python: registration, deduplication, path param extraction. |
| 6 | Python bridge + report. Full Python↔Rust call. | Python: bad config produces correct Diagnostics. |
| 7 | `Request` / `Response` abstractions. | Python: header parsing, query params, JSON body, response encoding. |
| 8 | ASGI dispatch + sync/async handler bridge. | Python: live ASGI requests via httpx AsyncClient. |
| 9 | Middleware pipeline. | Python: ordering, pipeline execution, V008–V010 enforcement. |
| 10 | CLI (`vial run`, `vial check`). | Python: exit codes, output format, file import. |
| 11 | Integration tests + documentation pass. | End-to-end: valid app starts, invalid app refuses with diagnostics. |

---

## 18. Explicitly Out of Scope

The following will not be implemented in V1 and must not be added speculatively:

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
- General-purpose theorem proving
- Full dependent type theory
- Arbitrary Python program verification
- Formal verification of external libraries
- C or Rust extensions for the application layer
- Custom event loop
