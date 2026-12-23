"""
Vial CLI — two commands, implemented with argparse.

    vial run <file>    Start the ASGI application.
    vial check <file>  Verify configuration without starting the server.
"""

from __future__ import annotations

import argparse
import importlib.util
import os
import sys
from pathlib import Path
from typing import Any

# ANSI colour codes — disabled automatically on non-TTY
_RESET = "\033[0m"
_GREEN = "\033[32m"
_RED = "\033[31m"
_YELLOW = "\033[33m"
_BOLD = "\033[1m"
_DIM = "\033[2m"


def _colour_enabled() -> bool:
    return sys.stdout.isatty() and os.environ.get("NO_COLOR") is None


def _c(code: str, text: str) -> str:
    return f"{code}{text}{_RESET}" if _colour_enabled() else text


# ── App discovery ─────────────────────────────────────────────────────────────

def _load_module(file_path: str) -> Any:
    """Import a Python file as a module and return it."""
    path = Path(file_path).resolve()
    if not path.exists():
        print(f"Error: file not found: {file_path}", file=sys.stderr)
        sys.exit(2)

    # Add the file's directory to sys.path so relative imports work
    module_dir = str(path.parent)
    if module_dir not in sys.path:
        sys.path.insert(0, module_dir)

    spec = importlib.util.spec_from_file_location("_vial_app", str(path))
    if spec is None or spec.loader is None:
        print(f"Error: could not load module from {file_path}", file=sys.stderr)
        sys.exit(2)

    module = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(module)  # type: ignore[union-attr]
    except Exception as exc:
        print(f"Error loading {file_path}: {exc}", file=sys.stderr)
        sys.exit(2)

    return module


def _find_vial_app(module: Any) -> Any:
    """
    Find the Vial instance in a module's globals.
    Raises SystemExit(2) if none is found.
    """
    from vial import Vial  # import here to avoid circular import at CLI import time

    candidates = [
        value for value in vars(module).values()
        if isinstance(value, Vial)
    ]
    if not candidates:
        print(
            "Error: no Vial instance found in the module. "
            "Create one with `app = Vial()` at module level.",
            file=sys.stderr,
        )
        sys.exit(2)
    if len(candidates) > 1:
        print(
            f"Warning: found {len(candidates)} Vial instances; using the first one.",
            file=sys.stderr,
        )
    return candidates[0]


# ── Output formatting ─────────────────────────────────────────────────────────

def _status_icon(proof_status: str, severity: str) -> str:
    if proof_status == "Proven":
        return _c(_GREEN, "✓")
    if proof_status == "AssumedByMetadata":
        return _c(_YELLOW, "~")
    if proof_status == "Failed":
        if severity == "WARNING":
            return _c(_YELLOW, "⚠")
        return _c(_RED, "✗")
    return _c(_DIM, "?")


def _print_check_report(diagnostics: list[Any], verified: bool) -> None:
    """Print the full verification report to stdout."""
    print()
    print(_c(_BOLD, "Vial Configuration Check"))
    print(_c(_DIM, "━" * 40))
    print()

    failures = []
    warnings_list = []
    for d in diagnostics:
        icon = _status_icon(d.proof_status, d.severity)
        status_text = (
            "WARNING" if d.proof_status == "Failed" and d.severity == "WARNING"
            else d.proof_status
        )
        label = f"{d.rule_id:<6} {d.id:<50} {status_text}"
        if d.proof_status == "AssumedByMetadata":
            detail = d.detail or "trusted from metadata"
            label += f" ({detail})"
        print(f"  {icon} {label}")
        if d.proof_status == "Failed":
            if d.severity == "ERROR":
                failures.append(d)
            elif d.severity == "WARNING":
                warnings_list.append(d)

    if failures:
        print()
        print(_c(_RED, _c(_BOLD, "  Errors:")))
        for d in failures:
            print(_c(_RED, f"  Rule:        {d.rule_id} — {d.description}"))
            print(f"  Source:      {d.source}")
            if d.detail:
                print(f"  Detail:      {d.detail}")
            if d.suggestion:
                print(f"  Suggestion:  {d.suggestion}")
            print()

    if warnings_list:
        print()
        print(_c(_YELLOW, _c(_BOLD, "  Warnings:")))
        for d in warnings_list:
            print(_c(_YELLOW, f"  Rule:        {d.rule_id} — {d.description}"))
            print(f"  Source:      {d.source}")
            if d.detail:
                print(f"  Detail:      {d.detail}")
            if d.suggestion:
                print(f"  Suggestion:  {d.suggestion}")
            print()

    # Summary line
    proven = sum(1 for d in diagnostics if d.proof_status == "Proven")
    assumed = sum(1 for d in diagnostics if d.proof_status == "AssumedByMetadata")
    warn_count = len(warnings_list)
    err_count = len(failures)
    total = len(diagnostics)

    print(
        f"  Summary: {total} obligation(s) — "
        f"{_c(_GREEN, str(proven) + ' proven')}, "
        f"{_c(_YELLOW, str(assumed) + ' assumed')}, "
        f"{_c(_YELLOW, str(warn_count) + ' warning(s)') if warn_count else '0 warnings'}, "
        f"{_c(_RED, str(err_count) + ' FAILED') if err_count else '0 failed'}"
    )
    print()
    if verified:
        suffix = " (with warnings)" if warn_count else ""
        print(_c(_GREEN, _c(_BOLD, f"  Build: VERIFIED ✓{suffix}")))
    else:
        print(_c(_RED, _c(_BOLD, "  Build: NOT VERIFIED ✗")))
    print()


# ── Commands ──────────────────────────────────────────────────────────────────

def cmd_run(args: argparse.Namespace) -> None:
    """
    vial run <file> [--host HOST] [--port PORT]

    Load the application, run verification, and start the ASGI server.
    Exits with code 1 if verification fails.
    """
    module = _load_module(args.file)
    app = _find_vial_app(module)

    from vial.core.exceptions import VerificationError, VialError

    try:
        app.build()
    except VerificationError as exc:
        if exc.diagnostics:
            print(_c(_RED, "\nVerification failed — server will not start.\n"), file=sys.stderr)
            _print_check_report(exc.diagnostics, verified=False)
        else:
            print(f"Error: {exc}", file=sys.stderr)
        sys.exit(1)
    except (VialError, RuntimeError) as exc:
        print(f"Error: {exc}", file=sys.stderr)
        sys.exit(1)

    try:
        import uvicorn  # type: ignore[import]
    except ImportError:
        print(
            "Error: uvicorn is not installed. Install it with: pip install uvicorn",
            file=sys.stderr,
        )
        sys.exit(1)

    print(_c(_GREEN, f"\n  Vial application verified. Starting server on {args.host}:{args.port}\n"))
    uvicorn.run(app, host=args.host, port=args.port)


def cmd_check(args: argparse.Namespace) -> None:
    """
    vial check <file>

    Load the application, run verification, print the diagnostic report,
    and exit 0 if no ERROR-severity failures, 1 otherwise.
    """
    module = _load_module(args.file)
    app = _find_vial_app(module)

    from vial.core.exceptions import VerificationError, VialError
    from vial.verification.bridge import run_verification

    try:
        # Run verification without starting the server
        diagnostics = run_verification(
            routes=app.registry.all_routes(),
            middleware=app.middleware_stack,
        )
    except (VerificationError, VialError, RuntimeError) as exc:
        print(f"Error: {exc}", file=sys.stderr)
        sys.exit(1)

    failed_errors = [
        d for d in diagnostics
        if d.proof_status == "Failed" and d.severity == "ERROR"
    ]
    verified = len(failed_errors) == 0

    _print_check_report(diagnostics, verified)

    sys.exit(0 if verified else 1)


# ── Entry point ───────────────────────────────────────────────────────────────

def main() -> None:
    """Main CLI entry point, registered as `vial` in pyproject.toml."""
    from vial.core.exceptions import install_cli_error_hooks

    install_cli_error_hooks()

    parser = argparse.ArgumentParser(
        prog="vial",
        description="Vial — verification-oriented Python web framework",
    )
    subparsers = parser.add_subparsers(dest="command", required=True)

    # vial run
    run_parser = subparsers.add_parser("run", help="Start the ASGI application")
    run_parser.add_argument("file", help="Path to the Python file containing the Vial app")
    run_parser.add_argument("--host", default="127.0.0.1", help="Bind host (default: 127.0.0.1)")
    run_parser.add_argument("--port", type=int, default=8000, help="Bind port (default: 8000)")

    # vial check
    check_parser = subparsers.add_parser(
        "check", help="Verify app configuration without starting the server"
    )
    check_parser.add_argument("file", help="Path to the Python file containing the Vial app")

    args = parser.parse_args()

    if args.command == "run":
        cmd_run(args)
    elif args.command == "check":
        cmd_check(args)
    else:
        parser.print_help()
        sys.exit(2)


if __name__ == "__main__":
    main()
