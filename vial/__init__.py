"""
Vial — A lightweight, verification-oriented Python web microframework.

Public API surface:

    from vial import Vial
    from vial.core.response import JSONResponse, TextResponse, Response
    from vial.core.request import Request
"""

from vial.core.application import Vial

__all__ = ["Vial"]
__version__ = "0.1.0"
