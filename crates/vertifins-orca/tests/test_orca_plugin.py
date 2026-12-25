"""End-to-end tests for vertifins-orca plugin against a faithful OrcaSlicer v2.5.4 mock."""

from __future__ import annotations

import base64
import importlib
import json
import math
import os
import struct
import sys
import threading
import types
import urllib.error
import urllib.request
import zipfile
from pathlib import Path
from typing import Any

import numpy as np
import pytest

SCALE_PER_MM = 1_000_000.0


def _make_box_mesh(w: float, d: float, h: float, offset=(0.0, 0.0, 0.0)):
    ox, oy, oz = offset
    verts = np.array(
        [
            [ox, oy, oz],
            [ox + w, oy, oz],
            [ox + w, oy + d, oz],
            [ox, oy + d, oz],
            [ox, oy, oz + h],
            [ox + w, oy, oz + h],
            [ox + w, oy + d, oz + h],
            [ox, oy + d, oz + h],
        ],
        dtype=np.float32,
    )
    tris = np.array(
        [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ],
        dtype=np.int32,
    )
    return verts, tris


def _make_rot_z_matrix(deg: float, tx: float = 0.0, ty: float = 0.0, tz: float = 0.0, mirror_x: bool = False):
    rad = math.radians(deg)
    c, s = math.cos(rad), math.sin(rad)
    sx = -1.0 if mirror_x else 1.0
    return np.array(
        [
            [c * sx, -s, 0.0, tx],
            [s * sx, c, 0.0, ty],
            [0.0, 0.0, 1.0, tz],
            [0.0, 0.0, 0.0, 1.0],
        ],
        dtype=np.float64,
    )


def _poly_area(pts: np.ndarray) -> float:
    if len(pts) < 3:
        return 0.0
    x = pts[:, 0].astype(np.float64)
    y = pts[:, 1].astype(np.float64)
    return 0.5 * float(np.sum(x * np.roll(y, -1) - np.roll(x, -1) * y))


def _bbox(pts: np.ndarray) -> tuple[float, float, float, float]:
    return (
        float(pts[:, 0].min()),
        float(pts[:, 1].min()),
        float(pts[:, 0].max()),
        float(pts[:, 1].max()),
    )


def _build_mock_orca(storage_dir: Path, with_tools: bool = False, tool_error: str | None = None):
    orca = types.ModuleType("orca")
    orca.registered: list[type] = []
    orca.plugin_cls: list[type] = []
    orca.notifications: list[tuple[Any, str, str, Any]] = []
    orca.panels: list[Any] = []
    orca.tool_calls: list[tuple[str, dict[str, Any], bool]] = []
    orca.ui_thread_id = threading.get_ident()

    class PluginResult:
        Success = "Success"
        Skipped = "Skipped"
        RecoverableError = "RecoverableError"
        FatalError = "FatalError"

    class ExecutionResult:
        def __init__(self, status: str, message: str = "", data: str = ""):
            self.status = status
            self.message = message
            self.data = data

        @classmethod
        def success(cls, message: str = "", data: str = ""):
            return cls(PluginResult.Success, message, data)

        @classmethod
        def skipped(cls, message: str = ""):
            return cls(PluginResult.Skipped, message)

        @classmethod
        def failure(cls, status: str, message: str, data: str = ""):
            return cls(status, message, data)

    class PythonPluginBase:
        def __init__(self):
            self._saved_cfg = "{}"

        def get_name(self) -> str:
            raise NotImplementedError

        def get_default_config(self) -> dict[str, Any]:
            return {}

        def has_config_ui(self) -> bool:
            return False

        def get_config_ui(self) -> str:
            return ""

        def get_config(self) -> str:
            return self._saved_cfg

        def save_config(self, config: str) -> bool:
            json.loads(config)
            self._saved_cfg = config
            return True

        def on_unload(self) -> None:
            pass

    class BasePackage:
        def register_capabilities(self) -> None:
            pass

    def plugin_decorator(cls):
        orca.plugin_cls.append(cls)
        return cls

    def register_capability(cls):
        orca.registered.append(cls)

    orca.PluginResult = PluginResult
    orca.ExecutionResult = ExecutionResult
    orca.PythonPluginBase = PythonPluginBase
    orca.base = BasePackage
    orca.plugin = plugin_decorator
    orca.register_capability = register_capability

    # orca.slicing
    slicing = types.ModuleType("orca.slicing")

    class Step:
        posSlice = "posSlice"
        posPerimeters = "posPerimeters"
        psGCodePostProcess = "psGCodePostProcess"

    class SlicingPipelineCapabilityBase(PythonPluginBase):
        def get_type(self) -> str:
            return "SlicingPipeline"

    slicing.Step = Step
    slicing.SlicingPipelineCapabilityBase = SlicingPipelineCapabilityBase
    slicing.unscale = lambda coord: float(coord) / SCALE_PER_MM
    orca.slicing = slicing

    # orca.script
    script = types.ModuleType("orca.script")

    class ScriptPluginCapabilityBase(PythonPluginBase):
        def get_type(self) -> str:
            return "Script"

    script.ScriptPluginCapabilityBase = ScriptPluginCapabilityBase
    orca.script = script

    # orca.pages
    pages = types.ModuleType("orca.pages")

    class PagesPluginCapabilityBase(PythonPluginBase):
        def __init__(self):
            super().__init__()
            self.page_messages: list[Any] = []

        def get_type(self) -> str:
            return "Pages"

        def get_icon(self) -> str:
            return ""

        def get_ui(self) -> str:
            return ""

        def post_message(self, data: Any) -> None:
            self.page_messages.append(data)

    pages.PagesPluginCapabilityBase = PagesPluginCapabilityBase
    orca.pages = pages

    class LifecycleEvent:
        def __init__(self, name: str):
            self.name = name

        ObjectAdded = None
        ObjectDeleted = None
        ObjectTransformed = None
        ObjectChanged = None
        SliceStarted = None

    LifecycleEvent.ObjectAdded = LifecycleEvent("ObjectAdded")
    LifecycleEvent.ObjectDeleted = LifecycleEvent("ObjectDeleted")
    LifecycleEvent.ObjectTransformed = LifecycleEvent("ObjectTransformed")
    LifecycleEvent.ObjectChanged = LifecycleEvent("ObjectChanged")
    LifecycleEvent.SliceStarted = LifecycleEvent("SliceStarted")
    orca.LifecycleEvent = LifecycleEvent

    # orca.host
    host = types.ModuleType("orca.host")

    class SurfaceType:
        stTop = "stTop"
        stBottom = "stBottom"
        stInternal = "stInternal"

    class MockPolygon:
        def __init__(self, pts):
            arr = np.asarray(pts, dtype=np.int64).copy()
            if arr.ndim != 2 or arr.shape[1] != 2:
                raise ValueError("Expected (N, 2) array")
            self._arr = arr

        def as_array(self) -> np.ndarray:
            return self._arr

        def make_counter_clockwise(self) -> bool:
            if _poly_area(self._arr) < 0:
                self._arr = self._arr[::-1].copy()
                return True
            return False

        def area(self) -> float:
            return _poly_area(self._arr)

    class MockExPolygon:
        def __init__(self, contour, holes=None):
            self.contour = contour if isinstance(contour, MockPolygon) else MockPolygon(contour)
            self.contour.make_counter_clockwise()
            self.holes = list(holes or [])

        def area(self) -> float:
            return abs(self.contour.area())

        def is_valid(self) -> bool:
            return len(self.contour._arr) >= 3 and self.area() > 0

        def offset(self, delta: int) -> list[MockExPolygon]:
            x0, y0, x1, y1 = _bbox(self.contour._arr)
            nx0, ny0, nx1, ny1 = x0 - delta, y0 - delta, x1 + delta, y1 + delta
            if nx1 <= nx0 or ny1 <= ny0:
                return []
            rect = np.array([[nx0, ny0], [nx1, ny0], [nx1, ny1], [nx0, ny1]], dtype=np.int64)
            return [MockExPolygon(rect)]

        def union_ex(self, other: MockExPolygon) -> list[MockExPolygon]:
            ax0, ay0, ax1, ay1 = _bbox(self.contour._arr)
            bx0, by0, bx1, by1 = _bbox(other.contour._arr)
            if ax1 < bx0 or bx1 < ax0 or ay1 < by0 or by1 < ay0:
                return [self, other]
            mx0, my0, mx1, my1 = min(ax0, bx0), min(ay0, by0), max(ax1, bx1), max(ay1, by1)
            rect = np.array([[mx0, my0], [mx1, my0], [mx1, my1], [mx0, my1]], dtype=np.int64)
            return [MockExPolygon(rect)]

        def diff_ex(self, other: MockExPolygon) -> list[MockExPolygon]:
            ax0, ay0, ax1, ay1 = _bbox(self.contour._arr)
            bx0, by0, bx1, by1 = _bbox(other.contour._arr)
            if ax1 <= bx0 or bx1 <= ax0 or ay1 <= by0 or by1 <= ay0:
                return [self]
            # Keep outside region if self is not fully contained inside other.
            if ax0 >= bx0 and ay0 >= by0 and ax1 <= bx1 and ay1 <= by1:
                return []
            return [self]

    class MockSurface:
        def __init__(self, surface_type: str, expolygon: MockExPolygon):
            self.surface_type = surface_type
            self.expolygon = expolygon

    class SurfaceCollection:
        def __init__(self):
            self.surfaces: list[MockSurface] = []

        def append(self, expolygons: list[MockExPolygon], surface_type: str):
            for ex in expolygons:
                self.surfaces.append(MockSurface(surface_type, ex))

        def set(self, expolygons: list[MockExPolygon], surface_type: str):
            self.surfaces = [MockSurface(surface_type, ex) for ex in expolygons]

        def size(self) -> int:
            return len(self.surfaces)

    class LayerRegion:
        def __init__(self):
            self.slices = SurfaceCollection()

    class Layer:
        def __init__(self, slice_z: float, height: float, part_lslices: list[MockExPolygon]):
            self.slice_z = slice_z
            self.print_z = slice_z + 0.5 * height
            self.height = height
            self._lslices = list(part_lslices)
            self._regions = [LayerRegion()]
            self._regions[0].slices.set(part_lslices, SurfaceType.stInternal)
            self.make_slices_calls = 0

        def lslices(self) -> list[MockExPolygon]:
            return self._lslices

        def regions(self) -> list[LayerRegion]:
            return self._regions

        def make_slices(self) -> None:
            self.make_slices_calls += 1
            self._lslices = [s.expolygon for s in self._regions[0].slices.surfaces]

    class MockMesh:
        def __init__(self, verts: np.ndarray, tris: np.ndarray):
            self._v = verts
            self._t = tris

        def is_empty(self) -> bool:
            return len(self._t) == 0

        def vertices(self) -> np.ndarray:
            return self._v

        def triangles(self) -> np.ndarray:
            return self._t

    class MockVolume:
        def __init__(self, name: str, verts: np.ndarray, tris: np.ndarray, mat: np.ndarray | None = None):
            self.name = name
            self._mesh = MockMesh(verts, tris)
            self._mat = np.eye(4, dtype=np.float64) if mat is None else mat

        def is_model_part(self) -> bool:
            return True

        def mesh(self) -> MockMesh:
            return self._mesh

        def matrix(self) -> np.ndarray:
            return self._mat

    class MockInstance:
        def __init__(self, mat: np.ndarray | None = None, printable: bool = True):
            self._mat = np.eye(4, dtype=np.float64) if mat is None else mat
            self.printable = printable

        def matrix(self) -> np.ndarray:
            return self._mat

        def is_left_handed(self) -> bool:
            return float(np.linalg.det(self._mat[:3, :3])) < 0.0

    class MockModelObject:
        def __init__(
            self,
            name: str,
            verts: np.ndarray,
            tris: np.ndarray,
            inst_mat: np.ndarray | None = None,
            overrides: dict[str, Any] | None = None,
        ):
            self.name = name
            self._vols = [MockVolume(name, verts, tris)]
            self._insts = [MockInstance(inst_mat)]
            self._overrides = overrides or {}

        def volumes(self):
            return self._vols

        def instances(self):
            return self._insts

        def instance(self, idx: int):
            return self._insts[idx]

        def config_value(self, key: str):
            return self._overrides.get(key)

    class MockPrintObject:
        def __init__(self, model_obj: MockModelObject, trafo: np.ndarray, layers: list[Layer], cfg=None):
            self._model_obj = model_obj
            self._trafo = trafo
            self._layers = layers
            self._cfg = cfg or {}

        def model_object(self):
            return self._model_obj

        def trafo(self):
            return self._trafo

        def layers(self):
            return self._layers

        def config_value(self, key: str):
            return self._cfg.get(key)

    class MockModel:
        def __init__(self, objs: list[MockModelObject]):
            self._objs = objs

        def objects(self):
            return self._objs

    class MockBundle:
        def __init__(self, cfg: dict[str, Any]):
            self._cfg = cfg

        def full_config_value(self, key: str):
            return self._cfg.get(key)

    class MockDockPanel:
        def __init__(self, html: str, title: str, on_message=None, on_close=None):
            self.html = html
            self.title = title
            self.on_message = on_message
            self.on_close = on_close
            self.messages: list[dict[str, Any]] = []
            self._open = True
            self.shown = 1

        def post(self, data: dict[str, Any]):
            self.messages.append(data)

        def show(self):
            self.shown += 1

        def close(self):
            self._open = False
            if self.on_close:
                self.on_close()

        def is_open(self) -> bool:
            return self._open

    class NotificationLevel:
        PrintInfoNotificationLevel = "PrintInfo"
        RegularNotificationLevel = "Regular"

    ui = types.ModuleType("orca.host.ui")
    ui.NotificationLevel = NotificationLevel

    def create_dock_panel(html, title="OrcaSlicer", width=320, height=480, on_message=None, on_close=None, dock="right"):
        panel = MockDockPanel(html, title, on_message=on_message, on_close=on_close)
        orca.panels.append(panel)
        return panel

    def push_notification(level, text, hyper_text="", on_click=None):
        orca.notifications.append((level, text, hyper_text, on_click))

    ui.create_dock_panel = create_dock_panel
    ui.push_notification = push_notification

    plugin_mod = types.ModuleType("orca.host.plugin")
    plugin_mod.storage = lambda: str(storage_dir)

    host.SurfaceType = SurfaceType
    host.ExPolygon = MockExPolygon
    host.Polygon = MockPolygon
    host.ui = ui
    host.plugin = plugin_mod
    host._mock_model = MockModel([])
    host._mock_bundle = MockBundle(
        {
            "nozzle_diameter": "0.4",
            "layer_height": "0.2",
            "initial_layer_print_height": "0.2",
            "wall_loops": "2",
            "filament_type": "PLA",
            "filament_density": "1.24",
            "printable_area": "0x0,256x0,256x256,0x256",
            "printable_height": "256",
        }
    )
    host.model = lambda: host._mock_model
    host.preset_bundle = lambda: host._mock_bundle

    if with_tools:
        tools = types.ModuleType("orca.host.tools")

        def call_tool(name: str, args: dict[str, Any]):
            on_ui = threading.get_ident() == orca.ui_thread_id
            orca.tool_calls.append((name, dict(args), on_ui))
            if tool_error:
                raise RuntimeError(tool_error)
            return {"status": "ok"}

        tools.call = call_tool
        host.tools = tools

    orca.host = host
    orca._helpers = types.SimpleNamespace(
        MockModel=MockModel,
        MockModelObject=MockModelObject,
        MockPrintObject=MockPrintObject,
        Layer=Layer,
        MockExPolygon=MockExPolygon,
    )
    return orca


@pytest.fixture
def load_plugin(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    def _loader(with_tools: bool = False, tool_error: str | None = None):
        mock = _build_mock_orca(tmp_path / "plugin_data", with_tools=with_tools, tool_error=tool_error)
        monkeypatch.setitem(sys.modules, "orca", mock)
        monkeypatch.setitem(sys.modules, "orca.host", mock.host)
        monkeypatch.setitem(sys.modules, "orca.host.ui", mock.host.ui)
        monkeypatch.setitem(sys.modules, "orca.host.plugin", mock.host.plugin)
        monkeypatch.setitem(sys.modules, "orca.slicing", mock.slicing)
        monkeypatch.setitem(sys.modules, "orca.script", mock.script)
        monkeypatch.setitem(sys.modules, "orca.pages", mock.pages)
        for mod_name in list(sys.modules):
            if mod_name == "vertifins_orca" or mod_name.startswith("vertifins_orca."):
                if mod_name != "vertifins_orca._core":
                    del sys.modules[mod_name]
        pkg = importlib.import_module("vertifins_orca")
        return pkg, mock

    return _loader


def _make_part_layers(w: float, d: float, h: float, step: float = 0.2, cx_mm: float = 0.0, cy_mm: float = 0.0, mock=None):
    hx = 0.5 * w * SCALE_PER_MM
    hy = 0.5 * d * SCALE_PER_MM
    cx = cx_mm * SCALE_PER_MM
    cy = cy_mm * SCALE_PER_MM
    rect = np.array(
        [[cx - hx, cy - hy], [cx + hx, cy - hy], [cx + hx, cy + hy], [cx - hx, cy + hy]],
        dtype=np.int64,
    )
    layers = []
    n = int(round(h / step))
    for i in range(n):
        z = (i + 0.5) * step
        layers.append(mock._helpers.Layer(z, step, [mock.host.ExPolygon(rect)]))
    return layers


def test_wheel_compliance_matches_orcaslicer_v254():
    wheel_env = os.environ.get("VERTIFINS_WHEEL_PATH")
    if not wheel_env:
        pytest.skip("VERTIFINS_WHEEL_PATH not set")
    wheel_path = Path(wheel_env)
    assert wheel_path.is_file(), f"Wheel not found: {wheel_path}"

    with zipfile.ZipFile(wheel_path, "r") as zf:
        names = zf.namelist()
        dist_infos = [n for n in names if n.endswith(".dist-info/METADATA")]
        assert len(dist_infos) == 1, f"Expected 1 METADATA file, got {dist_infos}"
        dist_dir = dist_infos[0].rsplit("/", 1)[0] + "/"

        meta = zf.read(dist_dir + "METADATA").decode("utf-8")
        assert "Name: vertifins-orca" in meta
        assert "Version:" in meta
        assert "Requires-Dist: numpy" in meta

        wheel_txt = zf.read(dist_dir + "WHEEL").decode("utf-8")
        assert "Wheel-Version:" in wheel_txt
        tags = [line.split(":", 1)[1].strip() for line in wheel_txt.splitlines() if line.startswith("Tag:")]
        assert tags, "WHEEL missing Tag headers"
        if sys.platform == "win32":
            assert any(t.startswith("cp312") and "-win" in t for t in tags), tags
        elif sys.platform == "darwin":
            assert any(t.startswith("cp312") and "-macosx" in t for t in tags), tags
        else:
            assert any(t.startswith("cp312") and ("-linux" in t or "-manylinux" in t) for t in tags), tags

        record = zf.read(dist_dir + "RECORD").decode("utf-8")
        assert len(record.strip()) > 0

        # Check unambiguous entry package and compiled _core binary.
        assert "vertifins_orca/__init__.py" in names
        assert any(
            n.startswith("vertifins_orca/_core") and (n.endswith(".pyd") or n.endswith(".so"))
            for n in names
        ), f"Missing compiled _core extension in {names}"


def test_registration_and_capability_metadata(load_plugin):
    pkg, mock = load_plugin()
    assert len(mock.plugin_cls) == 1
    assert issubclass(mock.plugin_cls[0], mock.base)

    inst = mock.plugin_cls[0]()
    inst.register_capabilities()
    assert len(mock.registered) == 3

    names = []
    for cap_cls in mock.registered:
        cap = cap_cls()
        name = cap.get_name()
        assert name and ";" not in name
        if cap.get_type() == "Pages":
            assert cap.get_icon() == ""
            page_html = cap.get_ui()
            assert "window.orca.postMessage" in page_html
            assert "Start Live Bridge" in page_html
            assert "src=\"http" not in page_html and "href=\"http" not in page_html
        else:
            assert isinstance(cap.get_default_config(), dict)
            assert cap.has_config_ui() is True
            ui_html = cap.get_config_ui()
            assert "window.orca.getConfig" in ui_html
            assert "window.orca.saveConfig" in ui_html
            assert "http://" not in ui_html and "https://" not in ui_html
        names.append(name)

    assert "VertiFins Auto-Fins (Slice)" in names
    assert "VertiFins Add Fins" in names
    assert "VertiFins" in names
    assert pkg._core.core_version() == "0.3.0"


def test_slicing_pipeline_pos_slice_injects_fins_and_respects_guards(load_plugin):
    pkg, mock = load_plugin()
    cap = pkg.VertiFinsSliceCapability()

    # Non-posSlice steps must fast-return success without touching object.
    ctx_other = types.SimpleNamespace(
        step=mock.slicing.Step.posPerimeters,
        cancelled=lambda: False,
        object=None,
        config_value=lambda _k: None,
    )
    assert cap.execute(ctx_other).status == mock.PluginResult.Success

    # Tall blade (40 x 8 x 120 mm), rotated 30° and shifted in XY.
    verts, tris = _make_box_mesh(40.0, 8.0, 120.0, offset=(-20.0, -4.0, 0.0))
    trafo = _make_rot_z_matrix(30.0, tx=5.0, ty=-3.0, tz=0.0)
    mobj = mock._helpers.MockModelObject("TallBlade", verts, tris)
    layers = _make_part_layers(40.0, 8.0, 120.0, step=1.0, cx_mm=0.0, cy_mm=0.0, mock=mock)
    pobj = mock._helpers.MockPrintObject(mobj, trafo, layers)

    slice_cfg = {
        "nozzle_diameter": "0.4",
        "layer_height": "0.2",
        "initial_layer_print_height": "0.2",
        "wall_loops": "2",
        "filament_type": "PLA",
        "filament_density": "1.24",
    }
    ctx_slice = types.SimpleNamespace(
        step=mock.slicing.Step.posSlice,
        cancelled=lambda: False,
        object=pobj,
        config_value=lambda k: slice_cfg.get(k),
    )
    res = cap.execute(ctx_slice)
    assert res.status == mock.PluginResult.Success, res.message
    assert "injected" in res.message

    touched = [l for l in layers if l.make_slices_calls > 0]
    assert len(touched) >= 50, f"expected >=50 fin layers, got {len(touched)}"
    for layer in touched:
        assert layer.regions()[0].slices.size() > 0
        for surf in layer.regions()[0].slices.surfaces:
            assert surf.surface_type == mock.host.SurfaceType.stInternal
            assert surf.expolygon.area() > 0

    # Cancelled slice skips cleanly.
    ctx_cancel = types.SimpleNamespace(
        step=mock.slicing.Step.posSlice,
        cancelled=lambda: True,
        object=pobj,
        config_value=lambda k: slice_cfg.get(k),
    )
    assert cap.execute(ctx_cancel).status == mock.PluginResult.Skipped

    # Mirrored negative-determinant transform still works.
    trafo_mir = _make_rot_z_matrix(0.0, mirror_x=True)
    layers_mir = _make_part_layers(40.0, 8.0, 120.0, step=2.0, mock=mock)
    pobj_mir = mock._helpers.MockPrintObject(mobj, trafo_mir, layers_mir)
    ctx_mir = types.SimpleNamespace(
        step=mock.slicing.Step.posSlice,
        cancelled=lambda: False,
        object=pobj_mir,
        config_value=lambda k: slice_cfg.get(k),
    )
    res_mir = cap.execute(ctx_mir)
    assert res_mir.status == mock.PluginResult.Success, res_mir.message
    assert any(l.make_slices_calls > 0 for l in layers_mir)

    # Low-risk short flat plate skipped when only_when_risky=True.
    cap.save_config(json.dumps({"only_when_risky": True}))
    fv, ft = _make_box_mesh(40.0, 40.0, 10.0, offset=(-20.0, -20.0, 0.0))
    fobj = mock._helpers.MockModelObject("FlatPlate", fv, ft)
    flayers = _make_part_layers(40.0, 40.0, 10.0, step=1.0, mock=mock)
    fpobj = mock._helpers.MockPrintObject(fobj, np.eye(4), flayers)
    ctx_flat = types.SimpleNamespace(
        step=mock.slicing.Step.posSlice,
        cancelled=lambda: False,
        object=fpobj,
        config_value=lambda k: slice_cfg.get(k),
    )
    res_flat = cap.execute(ctx_flat)
    assert res_flat.status == mock.PluginResult.Skipped
    assert all(l.make_slices_calls == 0 for l in flayers)


def test_script_capability_v254_exports_and_dock_panel(load_plugin):
    pkg, mock = load_plugin(with_tools=False)
    verts, tris = _make_box_mesh(40.0, 8.0, 120.0, offset=(-20.0, -4.0, 0.0))
    mobj = mock._helpers.MockModelObject(
        "Blade Part",
        verts,
        tris,
        inst_mat=_make_rot_z_matrix(20.0, tx=128.0, ty=128.0, tz=0.0),
    )
    mock.host._mock_model = mock._helpers.MockModel([mobj])

    cap = pkg.VertiFinsScriptCapability()
    res = cap.execute()
    assert res.status == mock.PluginResult.Success
    assert len(mock.panels) == 1
    assert len(mock.notifications) == 1

    panel = mock.panels[0]
    assert 'src="http' not in panel.html and 'href="http' not in panel.html
    assert "Start Live Bridge" in panel.html
    assert "Sync Fins Now" in panel.html
    panel.on_message({"action": "ready"})
    assert panel.messages, "panel should receive state after ready"
    state = panel.messages[-1]
    assert state["has_tools"] is False
    assert state["total_fins"] >= 2

    obj_info = state["objects"][0]
    threemf_path = Path(obj_info["threemf_path"])
    stl_path = Path(obj_info["stl_path"])
    assert threemf_path.is_file()
    assert stl_path.is_file()

    with zipfile.ZipFile(threemf_path, "r") as zf:
        assert "3D/3dmodel.model" in zf.namelist()
        assert "Metadata/vertifins_session.json" in zf.namelist()

    stl_bytes = stl_path.read_bytes()
    assert len(stl_bytes) >= 84
    tri_count = struct.unpack("<I", stl_bytes[80:84])[0]
    assert tri_count > 100
    assert len(stl_bytes) == 84 + tri_count * 50

    # Sync settings through panel message and verify shared settings.json exists.
    panel.on_message({"action": "save_config", "config": {"material": "PETG", "brace_depth_pct": 25}})
    settings_path = Path(mock.host.plugin.storage()) / "settings.json"
    assert settings_path.is_file()
    saved = json.loads(settings_path.read_text(encoding="utf-8"))
    assert saved["material"] == "PETG"
    assert saved["brace_depth_pct"] == 25.0

    # Re-running execute reuses the open panel handle instead of spawning a second panel.
    cap.execute()
    assert len(mock.panels) == 1
    assert panel.shown == 2

    cap.on_unload()
    assert not panel.is_open()


def test_script_capability_nightly_tools_runs_off_ui_thread_and_falls_back(load_plugin):
    pkg, mock = load_plugin(with_tools=True)
    verts, tris = _make_box_mesh(40.0, 8.0, 120.0, offset=(-20.0, -4.0, 0.0))
    mobj = mock._helpers.MockModelObject("BladeTools", verts, tris)
    mock.host._mock_model = mock._helpers.MockModel([mobj])

    cap = pkg.VertiFinsScriptCapability()
    res = cap.execute()
    assert res.status == mock.PluginResult.Success

    # Wait briefly for worker thread to finish.
    for _ in range(50):
        if mock.tool_calls:
            break
        threading.Event().wait(0.05)

    assert len(mock.tool_calls) == 1
    tool_name, args, called_on_ui = mock.tool_calls[0]
    assert tool_name == "part_add"
    assert called_on_ui is False, "orca.host.tools.call must run off the UI thread"
    assert args["type"] == "part"
    assert Path(args["path"]).is_file()
    assert args["object"] == 0

    # Verify ToolError fallback leaves plugin healthy and notifies user.
    pkg2, mock2 = load_plugin(with_tools=True, tool_error="Simulated ToolError")
    mock2.host._mock_model = mock2._helpers.MockModel([mobj])
    cap2 = pkg2.VertiFinsScriptCapability()
    assert cap2.execute().status == mock2.PluginResult.Success
    for _ in range(50):
        if mock2.notifications:
            break
        threading.Event().wait(0.05)
    assert mock2.notifications
    assert "fallback" in mock2.notifications[-1][1].lower()


def _box_tris_f32_bytes(w: float, d: float, h: float, offset=(0.0, 0.0, 0.0)) -> bytes:
    verts, tris = _make_box_mesh(w, d, h, offset=offset)
    return verts[tris].reshape(-1).astype(np.float32).tobytes()


def test_live_bridge_http_sync_and_page_capability(load_plugin):
    pkg, mock = load_plugin(with_tools=True)
    verts, tris = _make_box_mesh(40.0, 8.0, 120.0, offset=(-20.0, -4.0, 0.0))
    mobj = mock._helpers.MockModelObject("Blade Sync", verts, tris)
    mock.host._mock_model = mock._helpers.MockModel([mobj])

    page_cap = pkg.VertiFinsPageCapability()
    page_cap.on_load()
    page_cap.on_message(json.dumps({"action": "ready"}))
    assert page_cap.page_messages, "page should receive initial state on ready"
    assert page_cap.page_messages[-1]["objects"][0]["name"] == "Blade Sync"

    bridge = pkg.get_bridge(mock)
    ok, msg = bridge.start(0)
    assert ok, msg
    base = f"http://127.0.0.1:{bridge.port}"
    try:
        # 1) OPTIONS preflight carries CORS + Private Network Access headers.
        req_opt = urllib.request.Request(
            f"{base}/sync",
            method="OPTIONS",
            headers={
                "Origin": "https://pannawat2008.github.io",
                "Access-Control-Request-Method": "POST",
                "Access-Control-Request-Private-Network": "true",
            },
        )
        with urllib.request.urlopen(req_opt, timeout=5) as resp:
            assert resp.status == 204
            assert resp.headers.get("Access-Control-Allow-Origin") == "*"
            assert resp.headers.get("Access-Control-Allow-Private-Network") == "true"

        # 2) GET /status exposes active plate snapshot.
        with urllib.request.urlopen(f"{base}/status", timeout=5) as resp:
            assert resp.status == 200
            status = json.loads(resp.read().decode("utf-8"))
            assert status["ok"] is True
            assert status["running"] is True
            assert status["version"] == "0.3.0"
            assert status["active_model"]["name"] == "Blade Sync"
            assert resp.headers.get("Access-Control-Allow-Private-Network") == "true"

        # 3) GET /plate-model returns a valid binary STL + sanitized headers.
        with urllib.request.urlopen(f"{base}/plate-model", timeout=5) as resp:
            assert resp.status == 200
            stl_bytes = resp.read()
            tri_count = struct.unpack("<I", stl_bytes[80:84])[0]
            assert tri_count == len(tris)
            assert len(stl_bytes) == 84 + tri_count * 50
            assert resp.headers.get("X-VertiFins-Model-Name") == "Blade%20Sync"
            assert resp.headers.get("X-VertiFins-Model-Size")

        # 4) POST /sync persists synced fin triangles, updates settings, notifies page, and runs part_add.
        fin_tris = _box_tris_f32_bytes(4.0, 20.0, 90.0, offset=(-2.0, 4.0, 0.0))
        fins_stl = _make_fins_stl_bytes(fin_tris)
        payload = {
            "model_name": "Blade Sync",
            "model_size_mm": [40.0, 8.0, 120.0],
            "fin_count": 2,
            "tine_count": 14,
            "support_mass_g": 4.2,
            "fin_tris_b64": base64.b64encode(fin_tris).decode("ascii"),
            "fins_stl_b64": base64.b64encode(fins_stl).decode("ascii"),
            "fin_config": {"material": "PETG", "tine_spacing": 8.0},
        }
        req_sync = urllib.request.Request(
            f"{base}/sync",
            data=json.dumps(payload).encode("utf-8"),
            method="POST",
            headers={"Content-Type": "application/json"},
        )
        with urllib.request.urlopen(req_sync, timeout=5) as resp:
            assert resp.status == 200
            body = json.loads(resp.read().decode("utf-8"))
            assert body["ok"] is True
            assert body["fin_count"] == 2
            assert body["part_added"] is True
            assert Path(body["stl_path"]).is_file()

        synced_dir = Path(mock.host.plugin.storage()) / "synced"
        assert (synced_dir / "synced_fins.json").is_file()
        assert (synced_dir / "synced_fin_tris.bin").read_bytes() == fin_tris

        settings = json.loads((Path(mock.host.plugin.storage()) / "settings.json").read_text("utf-8"))
        assert settings["material"] == "PETG"
        assert settings["tine_spacing"] == 8.0
        assert settings["use_synced_fins"] is True

        assert page_cap.page_messages[-1]["synced"]["fin_count"] == 2
        assert mock.tool_calls and mock.tool_calls[-1][0] == "part_add"
        assert mock.tool_calls[-1][2] is False, "part_add must run off UI thread"

        # 5) POST /clear-sync clears synced files and updates page state.
        req_clear = urllib.request.Request(f"{base}/clear-sync", data=b"", method="POST")
        with urllib.request.urlopen(req_clear, timeout=5) as resp:
            assert resp.status == 200
        assert not (synced_dir / "synced_fins.json").exists()
        assert page_cap.page_messages[-1]["synced"] is None
    finally:
        page_cap.on_unload()
        assert not bridge.running


def _make_fins_stl_bytes(fin_tris_f32: bytes) -> bytes:
    tri_count = len(fin_tris_f32) // 36
    out = bytearray(80)
    out += struct.pack("<I", tri_count)
    arr = np.frombuffer(fin_tris_f32, dtype=np.float32).reshape((tri_count, 3, 3))
    for tri in arr:
        out += struct.pack("<3f", 0.0, 0.0, 1.0)
        for v in tri:
            out += struct.pack("<3f", float(v[0]), float(v[1]), float(v[2]))
        out += struct.pack("<H", 0)
    return bytes(out)


def test_synced_fins_pos_slice_and_mismatch_fallback(load_plugin):
    pkg, mock = load_plugin()
    slice_cap = pkg.VertiFinsSliceCapability()

    verts, tris = _make_box_mesh(40.0, 8.0, 120.0, offset=(-20.0, -4.0, 0.0))
    mobj = mock._helpers.MockModelObject("TallBlade", verts, tris)
    layers = _make_part_layers(40.0, 8.0, 120.0, step=2.0, mock=mock)
    pobj = mock._helpers.MockPrintObject(mobj, np.eye(4), layers)

    slice_cfg = {
        "nozzle_diameter": "0.4",
        "layer_height": "0.2",
        "initial_layer_print_height": "0.2",
        "wall_loops": "2",
        "filament_type": "PLA",
        "filament_density": "1.24",
    }
    ctx = types.SimpleNamespace(
        step=mock.slicing.Step.posSlice,
        cancelled=lambda: False,
        object=pobj,
        config_value=lambda k: slice_cfg.get(k),
    )

    # Save size-matched synced custom fin positioned beside the blade.
    fin_tris = _box_tris_f32_bytes(4.0, 20.0, 90.0, offset=(-2.0, 4.5, 0.0))
    pkg.config_store.save_synced_fins(
        mock,
        {
            "model_name": "TallBlade",
            "model_size_mm": [40.0, 8.0, 120.0],
            "fin_count": 1,
            "tine_count": 8,
            "support_mass_g": 2.5,
            "force_match": False,
        },
        fin_tris,
    )
    res_synced = slice_cap.execute(ctx)
    assert res_synced.status == mock.PluginResult.Success, res_synced.message
    assert "synced 1 fin(s)" in res_synced.message
    assert any(l.make_slices_calls > 0 for l in layers)

    # Mismatched size must fall back cleanly to auto-generated fins.
    pkg.config_store.save_synced_fins(
        mock,
        {
            "model_name": "OtherPart",
            "model_size_mm": [90.0, 90.0, 30.0],
            "fin_count": 1,
            "tine_count": 4,
            "support_mass_g": 1.0,
            "force_match": False,
        },
        fin_tris,
    )
    layers_fb = _make_part_layers(40.0, 8.0, 120.0, step=2.0, mock=mock)
    pobj_fb = mock._helpers.MockPrintObject(mobj, np.eye(4), layers_fb)
    ctx_fb = types.SimpleNamespace(
        step=mock.slicing.Step.posSlice,
        cancelled=lambda: False,
        object=pobj_fb,
        config_value=lambda k: slice_cfg.get(k),
    )
    res_fb = slice_cap.execute(ctx_fb)
    assert res_fb.status == mock.PluginResult.Success, res_fb.message
    assert "injected" in res_fb.message


def test_lifecycle_event_realtime_and_ignores_slice_started(load_plugin):
    pkg, mock = load_plugin()
    page_cap = pkg.VertiFinsPageCapability()
    page_cap.on_load()

    calls = 0
    orig_model = mock.host.model

    def counting_model():
        nonlocal calls
        calls += 1
        return orig_model()

    mock.host.model = counting_model

    # SliceStarted runs off the UI thread and must be ignored.
    page_cap.on_lifecycle_event(mock.LifecycleEvent.SliceStarted, None)
    assert calls == 0

    # ObjectAdded refreshes the plate snapshot and pushes updated state to the tab.
    verts, tris = _make_box_mesh(40.0, 8.0, 120.0, offset=(-20.0, -4.0, 0.0))
    mobj = mock._helpers.MockModelObject("AddedBlade", verts, tris)
    mock.host._mock_model = mock._helpers.MockModel([mobj])
    page_cap.on_lifecycle_event(mock.LifecycleEvent.ObjectAdded, None)
    assert calls == 1
    assert page_cap.page_messages[-1]["objects"][0]["name"] == "AddedBlade"
    page_cap.on_unload()


def test_config_merge_latest_timestamp_precedence(load_plugin):
    pkg, mock = load_plugin()
    slice_cap = pkg.VertiFinsSliceCapability()
    page_cap = pkg.VertiFinsPageCapability()
    assert page_cap.get_default_config()["bridge_port"] == 47123

    # Newer shared settings from Page tab auto_sync_config override default slice cap config.
    page_cap.on_message(
        json.dumps(
            {
                "action": "auto_sync_config",
                "config": {"material": "PETG", "tine_spacing": 9.5},
            }
        )
    )
    eff1 = slice_cap._effective_config()
    assert eff1["material"] == "PETG"
    assert eff1["tine_spacing"] == 9.5

    # Newer capability Config UI save (stamped with _updated_at) overrides settings.json.
    shared_ts = float(pkg.config_store.load_shared_settings(mock).get("_updated_at", 0.0))
    slice_cap.save_config(
        json.dumps(
            {
                "material": "ASA",
                "tine_spacing": 11.0,
                "_updated_at": shared_ts + 5.0,
            }
        )
    )
    eff2 = slice_cap._effective_config()
    assert eff2["material"] == "ASA"
    assert eff2["tine_spacing"] == 11.0

    # SyncBridge.start rollback leaves running=False if thread.start raises PermissionError.
    bridge = pkg.get_bridge(mock)
    orig_thread_cls = pkg.sync_bridge.threading.Thread

    class FailThread:
        def __init__(self, *args, **kwargs):
            pass

        def start(self):
            raise PermissionError("mock thread denied")

    pkg.sync_bridge.threading.Thread = FailThread
    try:
        ok, err_msg = bridge.start(0)
        assert ok is False
        assert "Live Bridge thread" in err_msg
        assert bridge.running is False
    finally:
        pkg.sync_bridge.threading.Thread = orig_thread_cls


def test_fused_slice_mode_and_thin_thickness_and_stale_sync_override(load_plugin):
    pkg, mock = load_plugin()
    slice_cap = pkg.VertiFinsSliceCapability()
    page_cap = pkg.VertiFinsPageCapability()

    verts, tris = _make_box_mesh(40.0, 8.0, 120.0, offset=(-20.0, -4.0, 0.0))
    mobj = mock._helpers.MockModelObject("TallBlade", verts, tris)
    mock.host._mock_model = mock._helpers.MockModel([mobj])
    tris_bytes = np.ascontiguousarray(verts[tris], dtype="<f8").tobytes()

    # 1) Thin fin thickness scaling: 1 wall -> 0.46 mm, 2 walls -> 0.84 mm, explicit 0.55 mm.
    s1 = json.loads(
        pkg._core.analyze_and_auto_place(
            "TallBlade",
            tris_bytes,
            json.dumps({"wall_lines": 1, "nozzle_mm": 0.4, "contact_mode": "continuous"}),
            True,
        )
    )
    assert s1["contact_mode"] == "continuous"
    assert abs(s1["fin_thickness_mm"] - 0.46) < 1e-4, s1

    s2 = json.loads(
        pkg._core.analyze_and_auto_place(
            "TallBlade",
            tris_bytes,
            json.dumps({"wall_lines": 2, "nozzle_mm": 0.4, "contact_mode": "continuous"}),
            True,
        )
    )
    assert abs(s2["fin_thickness_mm"] - 0.84) < 1e-4, s2

    s_exp = json.loads(
        pkg._core.analyze_and_auto_place(
            "TallBlade",
            tris_bytes,
            json.dumps({"fin_thickness_mm": 0.55, "nozzle_mm": 0.4, "contact_mode": "continuous"}),
            True,
        )
    )
    assert abs(s_exp["fin_thickness_mm"] - 0.55) < 1e-4, s_exp

    # 2) Default fused kiss_mode unions part + overlapping fin into one ExPolygon.
    layers = _make_part_layers(40.0, 8.0, 120.0, step=2.0, mock=mock)
    pobj = mock._helpers.MockPrintObject(mobj, np.eye(4), layers)
    slice_cfg = {
        "nozzle_diameter": "0.4",
        "layer_height": "0.2",
        "initial_layer_print_height": "0.2",
        "wall_loops": "2",
        "filament_type": "PLA",
        "filament_density": "1.24",
    }
    ctx = types.SimpleNamespace(
        step=mock.slicing.Step.posSlice,
        cancelled=lambda: False,
        object=pobj,
        config_value=lambda k: slice_cfg.get(k),
    )
    res_fused = slice_cap.execute(ctx)
    assert res_fused.status == mock.PluginResult.Success, res_fused.message
    touched = [l for l in layers if l.make_slices_calls > 0]
    assert len(touched) >= 40
    # In our bbox union mock, a single connected island fuses into 1 ExPolygon with larger area than the part alone.
    base_area = 40.0 * 8.0 * (SCALE_PER_MM ** 2)
    assert len(touched[10].regions()[0].slices.surfaces) == 1
    assert touched[10].regions()[0].slices.surfaces[0].expolygon.area() > base_area

    # 3) Editing a fin parameter in OrcaSlicer overrides stale synced Web fins on next Slice.
    import time as _time

    fin_tris = _box_tris_f32_bytes(4.0, 20.0, 90.0, offset=(-2.0, 3.8, 0.0))
    now = _time.time()
    pkg.config_store.save_synced_fins(
        mock,
        {
            "model_name": "TallBlade",
            "model_size_mm": [40.0, 8.0, 120.0],
            "fin_count": 1,
            "tine_count": 10,
            "support_mass_g": 2.0,
            "synced_at": now,
            "force_match": False,
        },
        fin_tris,
    )
    # 3a) auto_sync_config changing a geometry key disables use_synced_fins automatically.
    page_cap.on_message(
        json.dumps(
            {
                "action": "auto_sync_config",
                "config": {"fin_thickness_mm": 0.65, "use_synced_fins": True},
            }
        )
    )
    shared = pkg.config_store.load_shared_settings(mock)
    assert shared["use_synced_fins"] is False
    layers_after = _make_part_layers(40.0, 8.0, 120.0, step=2.0, mock=mock)
    ctx_after = types.SimpleNamespace(
        step=mock.slicing.Step.posSlice,
        cancelled=lambda: False,
        object=mock._helpers.MockPrintObject(mobj, np.eye(4), layers_after),
        config_value=lambda k: slice_cfg.get(k),
    )
    res_after = slice_cap.execute(ctx_after)
    assert res_after.status == mock.PluginResult.Success, res_after.message
    assert "injected" in res_after.message, res_after.message

    # 3b) Even if use_synced_fins stays True, a newer Config UI save (_updated_at > synced_at) overrides synced fins.
    pkg.config_store.save_shared_settings(mock, {"use_synced_fins": True}, source="web_studio")
    slice_cap.save_config(
        json.dumps(
            {
                "use_synced_fins": True,
                "fin_thickness_mm": 0.50,
                "_updated_at": now + 10.0,
            }
        )
    )
    layers_newer = _make_part_layers(40.0, 8.0, 120.0, step=2.0, mock=mock)
    ctx_newer = types.SimpleNamespace(
        step=mock.slicing.Step.posSlice,
        cancelled=lambda: False,
        object=mock._helpers.MockPrintObject(mobj, np.eye(4), layers_newer),
        config_value=lambda k: slice_cfg.get(k),
    )
    res_newer = slice_cap.execute(ctx_newer)
    assert res_newer.status == mock.PluginResult.Success, res_newer.message
    assert "injected" in res_newer.message, res_newer.message



