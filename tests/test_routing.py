from vial import Vial
from vial.core.routing import (
    RouteRegistry,
    _extract_path_params,
    _match_path,
    _normalize_path,
    make_route_record,
)


def test_extract_path_params():
    assert _extract_path_params("/users/{id}/posts/{slug}") == ["id", "slug"]
    assert _extract_path_params("/") == []


def test_normalize_path():
    assert _normalize_path("/") == "/"
    assert _normalize_path("/Users/") == "/users"
    assert _normalize_path("//a//b//") == "/a/b"


def test_record_extracts_handler_params_and_excludes_request():
    def h(id, request):
        ...

    rec = make_route_record("get", "/u/{id}", h)
    assert rec.method == "GET"
    assert rec.handler_param_names == ["id"]
    assert rec.path_param_names == ["id"]
    assert rec.is_async is False


def test_record_detects_async():
    async def h():
        ...

    assert make_route_record("GET", "/", h).is_async is True


def test_identity_normalizes():
    def h():
        ...

    a = make_route_record("GET", "/Users/", h)
    b = make_route_record("get", "/users", h)
    assert a.identity == b.identity


def test_registry_keeps_duplicates_for_kernel_to_reject():
    reg = RouteRegistry()

    def h():
        ...

    reg.register(make_route_record("GET", "/a", h))
    reg.register(make_route_record("GET", "/a", h))
    assert len(reg) == 2


def test_match_path_params():
    assert _match_path("/u/{id}", "/u/42") == {"id": "42"}
    assert _match_path("/u/{id}", "/u") is None
    assert _match_path("/u/{id}", "/x/42") is None
    assert _match_path("/", "/") == {}
    assert _match_path("/a", "/a/b") is None


def test_registry_match_respects_method():
    app = Vial()

    @app.get("/a")
    def a():
        ...

    assert app.registry.match("GET", "/a")[0] is not None
    assert app.registry.match("POST", "/a")[0] is None


def test_all_five_decorators_register():
    app = Vial()

    for deco in (app.get, app.post, app.put, app.patch, app.delete):
        deco("/x")(lambda: None)
    assert {r.method for r in app.registry.all_routes()} == {
        "GET", "POST", "PUT", "PATCH", "DELETE",
    }
