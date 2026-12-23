"""CLI tests for `vial check` and `vial run`."""

from __future__ import annotations

import argparse
from pathlib import Path
from unittest.mock import MagicMock

import pytest

from vial.cli import commands
from vial.core.exceptions import KernelUnavailableError
from tests.conftest import requires_kernel


def _write_app(tmp_path: Path, source: str, name: str = "sample_app.py") -> str:
    p = tmp_path / name
    p.write_text(source, encoding="utf-8")
    return str(p)


def test_check_missing_file_exits_2(capsys):
    args = argparse.Namespace(file="/does/not/exist/app.py")
    with pytest.raises(SystemExit) as exc:
        commands.cmd_check(args)
    assert exc.value.code == 2
    assert "not found" in capsys.readouterr().err


def test_check_module_without_vial_app_exits_2(tmp_path: Path, capsys):
    path = _write_app(tmp_path, "x = 1\n")
    args = argparse.Namespace(file=path)
    with pytest.raises(SystemExit) as exc:
        commands.cmd_check(args)
    assert exc.value.code == 2
    assert "no Vial instance found" in capsys.readouterr().err


def test_check_without_kernel_exits_1(tmp_path: Path, monkeypatch, capsys):
    path = _write_app(
        tmp_path,
        "from vial import Vial\napp = Vial()\n",
    )

    def boom(**_kwargs):
        raise KernelUnavailableError("missing")

    monkeypatch.setattr("vial.verification.bridge.run_verification", boom)
    args = argparse.Namespace(file=path)
    with pytest.raises(SystemExit) as exc:
        commands.cmd_check(args)
    assert exc.value.code == 1
    assert "maturin develop" in capsys.readouterr().err


@requires_kernel
def test_check_valid_app_exits_0(tmp_path: Path, capsys):
    path = _write_app(
        tmp_path,
        """
from vial import Vial
from vial.core.response import TextResponse

app = Vial()

@app.get("/")
def index():
    return TextResponse("ok")
""",
    )
    args = argparse.Namespace(file=path)
    with pytest.raises(SystemExit) as exc:
        commands.cmd_check(args)
    assert exc.value.code == 0
    out = capsys.readouterr().out
    assert "Build: VERIFIED" in out
    assert "AssumedByMetadata" in out


@requires_kernel
def test_check_warning_app_exits_0_and_reports_warning(tmp_path: Path, capsys):
    path = _write_app(
        tmp_path,
        """
from vial import Vial
from vial.core.response import TextResponse

app = Vial()

@app.get("/items")
def items(page):
    return TextResponse("ok")
""",
    )
    args = argparse.Namespace(file=path)
    with pytest.raises(SystemExit) as exc:
        commands.cmd_check(args)
    assert exc.value.code == 0
    out = capsys.readouterr().out
    assert "WARNING" in out
    assert "VERIFIED" in out
    assert "with warnings" in out


@requires_kernel
def test_check_invalid_app_exits_1(tmp_path: Path, capsys):
    path = _write_app(
        tmp_path,
        """
from vial import Vial
from vial.core.response import TextResponse

app = Vial()

@app.get("/dup")
def a():
    return TextResponse("a")

@app.get("/dup/")
def b():
    return TextResponse("b")
""",
    )
    args = argparse.Namespace(file=path)
    with pytest.raises(SystemExit) as exc:
        commands.cmd_check(args)
    assert exc.value.code == 1
    out = capsys.readouterr().out
    assert "V001" in out
    assert "Build: NOT VERIFIED" in out


@requires_kernel
def test_run_refuses_to_start_invalid_app(tmp_path: Path, monkeypatch, capsys):
    path = _write_app(
        tmp_path,
        """
from vial import Vial
from vial.core.response import TextResponse

app = Vial()

@app.get("/users/{id}")
def get_user(wrong):
    return TextResponse("bad")
""",
    )
    mock_uvicorn = MagicMock()
    monkeypatch.setitem(__import__("sys").modules, "uvicorn", mock_uvicorn)
    args = argparse.Namespace(file=path, host="127.0.0.1", port=8000)
    with pytest.raises(SystemExit) as exc:
        commands.cmd_run(args)
    assert exc.value.code == 1
    mock_uvicorn.run.assert_not_called()
    err = capsys.readouterr().err
    assert "will not start" in err


@requires_kernel
def test_run_starts_verified_app(tmp_path: Path, monkeypatch):
    path = _write_app(
        tmp_path,
        """
from vial import Vial
from vial.core.response import TextResponse

app = Vial()

@app.get("/")
def index():
    return TextResponse("ok")
""",
    )
    mock_uvicorn = MagicMock()
    monkeypatch.setitem(__import__("sys").modules, "uvicorn", mock_uvicorn)
    args = argparse.Namespace(file=path, host="0.0.0.0", port=9000)
    commands.cmd_run(args)
    mock_uvicorn.run.assert_called_once()
    call_args, call_kwargs = mock_uvicorn.run.call_args
    assert call_args[0].verified is True
    assert call_kwargs == {"host": "0.0.0.0", "port": 9000}
