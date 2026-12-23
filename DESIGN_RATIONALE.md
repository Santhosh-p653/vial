# Vial — Design Rationale

This document answers three questions:

1. What problem does Vial solve that existing frameworks do not?
2. What does Vial borrow from existing work, and from where?
3. What is genuinely new in Vial's design?

It also provides an honest framework comparison so developers can choose the right tool.

---

## Table of Contents

1. [The Problem](#1-the-problem)
2. [What Existing Frameworks Do](#2-what-existing-frameworks-do)
3. [Framework Comparison](#3-framework-comparison)
4. [What Vial Borrows](#4-what-vial-borrows)
5. [What Is Unique to Vial](#5-what-is-unique-to-vial)
6. [What Vial Deliberately Avoids](#6-what-vial-deliberately-avoids)
7. [Honest Limitations](#7-honest-limitations)
8. [When to Use Vial](#8-when-to-use-vial)
9. [When Not to Use Vial](#9-when-not-to-use-vial)

---

## 1. The Problem

Python web frameworks share a common failure mode: **configuration errors are discovered
at request time, not at startup.**

Consider these scenarios:

**Scenario A — Duplicate routes**

```python
@app.get("/users/{id}")
def get_user(id: str): ...

@app.get("/users/{id}")          # registered 6 months later, different file
def fetch_user(profile_id: str): ...
```

Flask silently registers the second route and shadows the first.
FastAPI silently keeps the first and ignores the second.
Neither tells you at startup. The wrong handler serves requests until someone notices.

**Scenario B — Path/handler parameter mismatch**

```python
@app.get("/orders/{order_id}/items/{item_id}")
def get_item(order: str, item: str):  # wrong parameter names
    ...
```

The path declares `order_id` and `item_id`. The handler declares `order` and `item`.
In FastAPI this produces a 422 response on the first request. In Flask it raises
a `TypeError` at runtime. Neither fails at startup.

**Scenario C — Middleware ordering**

```python
app.add_middleware(AuthMiddleware)      # depends on SessionMiddleware
app.add_middleware(SessionMiddleware)   # registered after, runs after
```

The dependency is inverted. `AuthMiddleware` runs before the session is populated.
No framework detects this at startup. The bug surfaces only when a request hits the
code path that reads the session inside the auth check.

**The common thread:** these are all *structural* errors. They are properties of
the application's configuration, not of any particular request. They can be fully
characterized from the route registry and middleware stack alone, before the server
accepts a single connection.

Every framework discovers them at runtime because no framework inspects the full
configuration as a coherent whole before starting.

Vial's premise is that this inspection should happen first, should be exhaustive,
and should produce a machine-checked result — not a heuristic warning, not a lint
pass, but a formal verification step that either certifies the configuration is
structurally valid or refuses to start.

---

## 2. What Existing Frameworks Do

### Flask

Flask registers routes in an ordered dictionary. No uniqueness check is performed
at registration time. The `@app.route` decorator does not inspect handler signatures
against path parameters. Duplicate routes are silently shadowed.
Flask has no concept of a "build" or "verify" phase.

Flask's strength is simplicity and familiarity. It has no opinions about async,
no built-in validation, and no startup verification.

### FastAPI

FastAPI generates an OpenAPI schema at startup by introspecting handler type hints.
Path parameter names are matched against function parameter names, but only at first
request (or at schema generation time, which is lazy). Duplicate routes are silently
kept (first-registered wins) with no diagnostic.

FastAPI's strength is automatic OpenAPI documentation and Pydantic-based input validation.
Its startup "verification" is a schema generation side effect, not a correctness guarantee.

### Starlette

Starlette is a low-level ASGI toolkit. It performs no route validation, no parameter
consistency checks, and no middleware ordering enforcement. It provides the primitives
(routing, middleware stack, request/response) on which FastAPI is built.

Starlette's strength is composability and minimalism. Verification is entirely the
developer's responsibility.

### Bottle

Bottle is a single-file framework with minimal dependencies. It performs no startup
verification. Route parameter names are extracted from path patterns using a regex,
and the resulting dict is passed to the handler — if names don't match, the handler
receives unexpected keyword arguments at runtime.

Bottle's strength is zero-dependency deployment. It has no ASGI support and no
verification layer.

### Django REST Framework

DRF performs some route consistency checks at import time via URL resolver introspection,
but these are type-level checks (is this a view?) rather than semantic checks (do the
path parameters match the handler signature?). Middleware is a list; DRF does not model
dependencies between middleware components.

---

## 3. Framework Comparison

| Feature | Flask | FastAPI | Starlette | Bottle | **Vial** |
|---|---|---|---|---|---|
| Routing | ✓ | ✓ | ✓ | ✓ | ✓ |
| Path parameters | ✓ | ✓ | ✓ | ✓ | ✓ |
| Query parameters | ✓ | ✓ | ✓ | ✓ | ✓ |
| Native ASGI | ✗ | ✓ | ✓ | ✗ | ✓ |
| Sync + async handlers | ✗ | ✓ | ✓ | ✗ | ✓ |
| Duplicate route detection | ✗ | silent | ✗ | silent | **ERROR at startup** |
| Path/handler param check | ✗ | partial | ✗ | ✗ | **Proven at startup** |
| Middleware ordering enforcement | ✗ | ✗ | ✗ | ✗ | **Proven at startup** |
| Verification certificate | ✗ | ✗ | ✗ | ✗ | **✓ (machine-checked)** |
| Rust verification kernel | ✗ | ✗ | ✗ | ✗ | **✓** |
| Explicit proof obligations | ✗ | ✗ | ✗ | ✗ | **✓** |
| Refuse to start on error | ✗ | ✗ | ✗ | ✗ | **✓** |
| OpenAPI generation | ✗ | ✓ | ✗ | ✗ | ✗ (out of scope) |
| ORM integration | ✗ | ✗ | ✗ | ✗ | ✗ (out of scope) |
| Template engine | ✓ | ✗ | ✗ | ✓ | ✗ (out of scope) |
| Pydantic validation | ✗ | ✓ | ✗ | ✗ | ✗ (out of scope) |

The table is accurate for V1. Vial makes no claim to replace Flask or FastAPI
for their feature sets. It addresses a different problem.

---

## 4. What Vial Borrows

Vial is not built on novel ideas in isolation. It inherits from several well-established
traditions and is explicit about what it takes from each.

### From Bottle: single-instance simplicity

Bottle demonstrated that a web framework can be a single class, that route registration
can be decorator-based, and that a framework does not need to be large to be useful.

Vial's `Vial` class, its `@app.get` / `@app.post` decorator pattern, and its preference
for explicit configuration over magic all trace back to Bottle's philosophy.

Vial takes the *simplicity* of Bottle's API and replaces its runtime-only validation
with a startup verification step.

### From Starlette / FastAPI: ASGI as the native interface

Starlette established ASGI as the right abstraction layer for Python async web frameworks.
Vial adopts this directly: the ASGI `(scope, receive, send)` triple is Vial's execution
interface. There is no WSGI layer, no compatibility shim.

The pattern of wrapping sync handlers in `run_in_executor` to avoid blocking the event
loop comes from Starlette's implementation. Vial applies the same technique.

### From FastAPI: handler introspection

FastAPI demonstrated that Python's `inspect` module can be used at startup to extract
handler parameter names and type annotations, enabling framework-level parameter binding
and validation.

Vial uses the same `inspect.signature` approach to extract handler parameter names for
path parameter consistency checking. The difference is that Vial does this verification
*before* the server starts, in a separate verification pass, rather than lazily at
schema-generation or request time.

### From Rattle's engineering philosophy: explicit proof obligations

[Rattle](https://github.com/anthropics/rattle) is a Rust-like language with
end-to-end verification. Its design demonstrates that:

- Functions should declare `requires`/`ensures` contracts.
- Contracts generate explicit, addressable proof obligations.
- A small, trusted kernel should check proof terms independently of the elaborator.
- Verification status should be explicit: proven, assumed, or unresolved.
- The trusted computing base should be documented precisely.

Vial applies these engineering principles to a much smaller domain — Python web
application configuration — without claiming to implement dependent type theory or
general program verification.

The specific ideas borrowed from Rattle:

| Rattle concept | Vial adaptation |
|---|---|
| `requires`/`ensures` contracts | Pre/postconditions on route registration |
| Explicit proof obligations | `Obligation` struct per verification rule |
| Trusted kernel separate from elaborator | `kernel/checker.rs` separate from `discharge/auto.rs` |
| `TrustMetadata` / assumed properties | Explicit `AssumedByMetadata` status, never `Proven` |
| Documented trusted computing base | TCB table in ARCHITECTURE.md §15 |
| Verification certificate vs. failed build | `verified_build: true/false` in result |

### From AnTT: separation of elaboration from checking

AnTT's design separates the *elaborator* (which is complex, may contain bugs, and
constructs proof terms) from the *kernel* (which is small, trusted, and checks terms).

Vial makes the same separation: the auto-discharger (`discharge/auto.rs`) is not trusted.
It can construct wrong proof terms. The kernel (`kernel/checker.rs`) independently
validates every term. A bug in the discharger produces a failed obligation, not a
false verification.

---

## 5. What Is Unique to Vial

The following design decisions have no direct precedent in existing Python web frameworks.

### A. Verification as a first-class build step

No existing Python web framework treats startup verification as a formal step with
explicit pass/fail semantics. Flask and Bottle perform no structural verification.
FastAPI generates documentation as a side effect of startup. Starlette provides no
verification at all.

Vial makes verification a gate: `app.build()` must succeed before the ASGI server
is allowed to start. A failed verification is not a warning — it is a build failure.

### B. A Rust-based proof kernel for a Python framework

No existing Python web framework delegates configuration analysis to a compiled Rust
kernel. The design choice — Python owns the developer API and execution, Rust owns
the verification logic — means the verification result cannot be influenced by Python
interpreter state, GC behavior, or application code.

The Rust kernel receives a serialized description of the application via a JSON
interface. It has no access to Python objects, no ability to call Python code,
and no dependency on the Python runtime. Its output is deterministic given the same input.

### C. Explicit obligation tracking

Vial models each verification requirement as a named `Obligation` with:
- A unique identifier
- A formal proposition (the thing being claimed)
- A proof term (the evidence for the claim)
- A `CheckResult` from the kernel (the independent verification of the evidence)

This is not a list of error messages. It is a structured record of what was claimed,
what evidence was provided, and whether the kernel accepted that evidence.
The final `vial check` report shows all three for every obligation.

### D. Honest labeling of assumptions

V006 (handler callability) cannot be proven without executing Python. Rather than
silently treating "the Python metadata says this is callable" as equivalent to
"this has been proven callable", Vial introduces an explicit `TrustMetadata` proof term.

`TrustMetadata` can never produce `CheckResult::Valid` in the kernel. It always
produces `CheckResult::Assumed`. The verification report labels these properties
as *assumed*, not proven.

This is a small but important distinction: Vial does not claim to verify things
it cannot verify. The boundary between what is proven and what is assumed is
documented (ARCHITECTURE.md §16) and surfaced in every verification report.

### E. Middleware dependency modeling

No existing Python web framework models middleware as having explicit dependencies
on other middleware. Ordering is a convention enforced by the developer.

Vial allows middleware to declare dependencies:

```python
class AuthMiddleware:
    depends_on = ["session"]
```

The verification engine (V009, V010) checks that every declared dependency is
registered and that the ordering in the middleware stack respects the dependency
graph. This is proven, not assumed.

---

## 6. What Vial Deliberately Avoids

These are not omissions. They are decisions.

### No silent degradation

Vial never starts with a configuration it cannot verify. Other frameworks degrade
silently — wrong handler, shadowed route, broken middleware — and let the problem
surface at runtime. Vial refuses to run rather than run incorrectly.

### No speculative features

The scope of V1 is fixed. ORM, auth, templates, WebSockets, OpenAPI, caching,
background tasks, and plugins are all out of scope. Adding them speculatively
would expand the surface area without adding to the verification guarantees —
the core contribution.

### No claim of full program verification

Vial does not verify handler correctness. It does not verify that a route returns
the right status code, that a handler does not throw an exception, or that two
handlers are semantically consistent.

These properties require executing code. Vial does not execute application code
during verification. Claims to the contrary would be false.

The verification guarantee is precisely stated: Vial verifies *structural and
configuration properties* of the application. Everything in scope is listed in
ARCHITECTURE.md §16.

### No magic

Vial does not use metaclasses, import hooks, or frame inspection to register routes.
Routes are registered explicitly by calling decorators. `app.build()` is called
explicitly. There is no implicit "app is ready when the module loads" behavior.

---

## 7. Honest Limitations

| Limitation | Detail |
|---|---|
| Handler callability is assumed, not proven | Python callability requires runtime execution. Vial trusts `inspect` metadata and labels this assumption explicitly. |
| Path parameter checking is syntactic | Vial checks that path parameter names appear in the handler signature. It does not check types, default values, or runtime behavior. |
| Middleware interface check is structural | V008 checks that middleware has the required `__call__` signature shape. It does not verify middleware behavior. |
| No verification of response shapes | Vial does not check that handlers return valid responses. This is a runtime property. |
| Verification is not continuous | Vial verifies at `build()` time. If the application is mutated after `build()` (e.g., routes added dynamically), the new state is not verified. |
| Rust kernel covers Vial's domain only | The kernel implements propositional logic over finite sets. It is not a general proof assistant and cannot be extended to verify arbitrary Python programs. |

---

## 8. When to Use Vial

- You want startup-time guarantees that your route configuration is structurally correct.
- You are building a service where silent misconfiguration (wrong handler served,
  broken middleware order) is unacceptable.
- You want a minimal ASGI framework without the weight of FastAPI's features.
- You want an explicit record of what has been verified and what has been assumed.
- You are building tooling or infrastructure where the framework itself is part of
  a trust chain and must demonstrate its own correctness properties.

---

## 9. When Not to Use Vial

- You need OpenAPI documentation generation. Use FastAPI.
- You need Pydantic-based request validation. Use FastAPI.
- You need template rendering. Use Flask or Django.
- You need WebSocket support in V1. Use Starlette directly.
- You need an ORM, authentication, or admin interface. Use Django.
- You are prototyping quickly and do not need startup verification.
  Use Flask or Bottle.
- You need a production-battle-tested framework with a large ecosystem.
  Vial is new. Existing frameworks have years of production use.

Vial solves one problem well. For everything else, the existing ecosystem is the
right choice.
