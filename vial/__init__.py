"""
Vial — A lightweight, verification-oriented Python web microframework.

Public API surface:

    from vial import Vial
    from vial.core.response import JSONResponse, TextResponse, Response
    from vial.core.request import Request
"""

from vial.core.application import Vial
from vial.core.exceptions import (
    ConfigurationError,
    HandlerReturnError,
    KernelUnavailableError,
    SchemaVersionError,
    VerificationError,
    VerificationWarning,
    VialError,
    VialWarning,
)

__all__ = [
    "Vial",
    "VialError",
    "VerificationError",
    "KernelUnavailableError",
    "SchemaVersionError",
    "ConfigurationError",
    "HandlerReturnError",
    "VialWarning",
    "VerificationWarning",
]
__version__ = "0.1.0"
