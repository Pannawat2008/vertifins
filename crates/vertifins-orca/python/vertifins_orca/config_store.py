"""Shared configuration schema, persistence, synced-fin storage, and OrcaSlicer preset parsing."""

from __future__ import annotations

import json
import os
import re
import time
from typing import Any

DEFAULT_CONFIG: dict[str, Any] = {
    "material": "auto",
    "mode": "auto",
    "contact_mode": "continuous",
    "fin_thickness_mm": None,
    "seam_overlap_mm": 0.20,
    "breakaway_gap": None,
    "tines_enabled": True,
    "tine_spacing": 6.0,
    "grip_from_z": 0.0,
    "brace_depth_pct": 15.0,
    "uncapped_depth": False,
    "round_feet": False,
    "cross_ribs_enabled": True,
    "cross_rib_above_mm": 100.0,
    "tine_contact_offset": -0.08,
    "wall_lines": None,
    "kiss_mode": "fused",
    "only_when_risky": False,
    "separate_tines_material": False,
    "separate_objects_3mf": False,
    "bridge_port": 47123,
    "bridge_enabled": False,
    "use_synced_fins": True,
}

_FLOAT_RE = re.compile(r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")


def merge_config(*sources: dict[str, Any] | str | None) -> dict[str, Any]:
    """Merge config dicts or JSON strings left-to-right on top of DEFAULT_CONFIG."""
    merged = dict(DEFAULT_CONFIG)
    for src in sources:
        if not src:
            continue
        data = src
        if isinstance(src, str):
            try:
                data = json.loads(src)
            except (TypeError, ValueError):
                continue
        if isinstance(data, dict):
            for key, val in data.items():
                if key in DEFAULT_CONFIG:
                    merged[key] = val
    return sanitize_config(merged)


def _parse_cfg_dict(src: dict[str, Any] | str | None) -> dict[str, Any]:
    if not src:
        return {}
    if isinstance(src, str):
        try:
            data = json.loads(src)
            return data if isinstance(data, dict) else {}
        except (TypeError, ValueError):
            return {}
    return src if isinstance(src, dict) else {}


def _read_updated_at(src: dict[str, Any] | str | None) -> float:
    data = _parse_cfg_dict(src)
    raw = data.get("_updated_at")
    try:
        val = float(raw) if raw is not None else 0.0
    except (TypeError, ValueError):
        return 0.0
    return val if val > 0.0 else 0.0


def merge_latest_config(
    cap_cfg: dict[str, Any] | str | None,
    shared_cfg: dict[str, Any] | str | None,
) -> dict[str, Any]:
    """Merge capability config and shared settings.json, letting the strictly newer _updated_at win."""
    cap_dict = _parse_cfg_dict(cap_cfg)
    shared_dict = _parse_cfg_dict(shared_cfg)
    if not shared_dict:
        return merge_config(cap_dict)
    shared_ts = _read_updated_at(shared_dict)
    cap_ts = _read_updated_at(cap_dict)
    if shared_ts > cap_ts:
        return merge_config(cap_dict, shared_dict)
    return merge_config(shared_dict, cap_dict)


def sanitize_config(cfg: dict[str, Any]) -> dict[str, Any]:
    """Clamp numeric options and normalize enums to safe values."""
    out = dict(DEFAULT_CONFIG)
    out.update(cfg)

    mat = str(out.get("material", "auto")).strip().upper()
    out["material"] = mat if mat in {"AUTO", "PLA", "PETG", "ASA", "ABS"} else "auto"
    if out["material"] == "AUTO":
        out["material"] = "auto"

    mode = str(out.get("mode", "auto")).strip().lower()
    out["mode"] = mode if mode in {"auto", "sway", "anchor"} else "auto"

    contact = str(out.get("contact_mode", "continuous")).strip().lower()
    out["contact_mode"] = contact if contact in {"continuous", "tines"} else "continuous"

    kiss = str(out.get("kiss_mode", "fused")).strip().lower()
    out["kiss_mode"] = kiss if kiss in {"fused", "flush_zero", "separate_wall"} else "fused"

    th = out.get("fin_thickness_mm")
    if th in (None, "", "auto", 0, 0.0):
        out["fin_thickness_mm"] = None
    else:
        try:
            v = float(th)
            out["fin_thickness_mm"] = None if v <= 0.0 else max(0.30, min(6.0, v))
        except (TypeError, ValueError):
            out["fin_thickness_mm"] = None

    gap = out.get("breakaway_gap")
    if gap in (None, "", "auto"):
        out["breakaway_gap"] = None
    else:
        try:
            out["breakaway_gap"] = max(0.0, min(0.8, float(gap)))
        except (TypeError, ValueError):
            out["breakaway_gap"] = None

    wall_lines = out.get("wall_lines")
    if wall_lines in (None, "", "auto"):
        out["wall_lines"] = None
    else:
        try:
            out["wall_lines"] = max(1, min(8, int(wall_lines)))
        except (TypeError, ValueError):
            out["wall_lines"] = None

    try:
        port = int(out.get("bridge_port", 47123))
    except (TypeError, ValueError):
        port = 47123
    out["bridge_port"] = max(1024, min(65535, port))

    def _clamp_float(key: str, lo: float, hi: float, fallback: float) -> None:
        try:
            v = float(out.get(key, fallback))
        except (TypeError, ValueError):
            v = fallback
        out[key] = max(lo, min(hi, v))

    _clamp_float("seam_overlap_mm", 0.0, 1.0, 0.20)
    _clamp_float("tine_spacing", 1.0, 40.0, 6.0)
    _clamp_float("grip_from_z", 0.0, 500.0, 0.0)
    _clamp_float("brace_depth_pct", 5.0, 200.0, 15.0)
    _clamp_float("cross_rib_above_mm", 25.0, 500.0, 100.0)
    _clamp_float("tine_contact_offset", -0.6, 0.2, -0.08)

    for bkey in (
        "tines_enabled",
        "uncapped_depth",
        "round_feet",
        "cross_ribs_enabled",
        "only_when_risky",
        "separate_tines_material",
        "separate_objects_3mf",
        "bridge_enabled",
        "use_synced_fins",
    ):
        out[bkey] = bool(out.get(bkey, DEFAULT_CONFIG[bkey]))

    return out


def parse_orca_float(raw: Any) -> float | None:
    """Parse OrcaSlicer serialized scalar or vector config strings (e.g. '0.4,0.4' or '0.2%')."""
    if raw is None:
        return None
    if isinstance(raw, (int, float)):
        return float(raw)
    text = str(raw).strip()
    if not text:
        return None
    first = text.split(",")[0].split(";")[0].strip().strip('"').strip("'")
    match = _FLOAT_RE.search(first)
    if not match:
        return None
    try:
        return float(match.group(0))
    except ValueError:
        return None


def parse_orca_int(raw: Any) -> int | None:
    val = parse_orca_float(raw)
    if val is None:
        return None
    return int(round(val))


def parse_orca_material(raw: Any) -> str:
    """Map OrcaSlicer filament_type string (e.g. 'PETG;PLA') to VertiFins preset name."""
    if raw is None:
        return "PLA"
    text = str(raw).split(";")[0].split(",")[0].strip().strip('"').upper()
    if "PETG" in text or "PCT" in text:
        return "PETG"
    if "ASA" in text or "ABS" in text:
        return "ASA"
    return "PLA"


def extract_slicer_printer_params(get_value_fn, obj_get_value_fn=None) -> dict[str, Any]:
    """Read nozzle, layer height, wall loops, density, and filament type from OrcaSlicer config."""

    def read(key: str) -> Any:
        if obj_get_value_fn is not None:
            try:
                v = obj_get_value_fn(key)
                if v not in (None, ""):
                    return v
            except Exception:
                pass
        try:
            return get_value_fn(key)
        except Exception:
            return None

    params: dict[str, Any] = {}
    nozzle = parse_orca_float(read("nozzle_diameter"))
    if nozzle is not None and 0.15 <= nozzle <= 2.5:
        params["nozzle_mm"] = nozzle

    lh = parse_orca_float(read("layer_height"))
    if lh is not None and 0.04 <= lh <= 0.8:
        params["layer_height"] = lh

    flh = parse_orca_float(read("initial_layer_print_height"))
    if flh is not None and 0.08 <= flh <= 0.8:
        params["first_layer_height"] = flh

    walls = parse_orca_int(read("wall_loops"))
    if walls is not None and walls >= 1:
        params["wall_lines"] = walls

    density = parse_orca_float(read("filament_density"))
    if density is not None and 0.5 <= density <= 3.0:
        params["density_g_cm3"] = density

    max_z = parse_orca_float(read("printable_height"))
    if max_z is not None and max_z >= 50.0:
        params["bed_z"] = max_z

    bed_area_raw = read("printable_area")
    if isinstance(bed_area_raw, str) and bed_area_raw.strip():
        xs: list[float] = []
        ys: list[float] = []
        for token in bed_area_raw.split(","):
            parts = token.strip().split("x")
            if len(parts) == 2:
                fx = parse_orca_float(parts[0])
                fy = parse_orca_float(parts[1])
                if fx is not None and fy is not None:
                    xs.append(fx)
                    ys.append(fy)
        if xs and ys:
            params["bed_x"] = max(80.0, max(xs) - min(xs))
            params["bed_y"] = max(80.0, max(ys) - min(ys))

    mat_raw = read("filament_type")
    if mat_raw is not None:
        params["detected_material"] = parse_orca_material(mat_raw)

    return params


def build_core_config(user_cfg: dict[str, Any], slicer_params: dict[str, Any]) -> dict[str, Any]:
    """Combine plugin config with live OrcaSlicer preset parameters for `_core`."""
    cfg = sanitize_config(user_cfg)
    return {
        "material": (
            slicer_params.get("detected_material", "PLA")
            if cfg["material"] == "auto"
            else cfg["material"]
        ),
        "mode": cfg["mode"],
        "contact_mode": cfg["contact_mode"],
        "fin_thickness_mm": cfg["fin_thickness_mm"],
        "seam_overlap_mm": cfg["seam_overlap_mm"],
        "breakaway_gap": cfg["breakaway_gap"],
        "tines_enabled": cfg["tines_enabled"],
        "tine_spacing": cfg["tine_spacing"],
        "grip_from_z": cfg["grip_from_z"],
        "brace_depth_pct": cfg["brace_depth_pct"],
        "uncapped_depth": cfg["uncapped_depth"],
        "round_feet": cfg["round_feet"],
        "cross_ribs_enabled": cfg["cross_ribs_enabled"],
        "cross_rib_above_mm": cfg["cross_rib_above_mm"],
        "tine_contact_offset": cfg["tine_contact_offset"],
        "wall_lines": (
            cfg["wall_lines"]
            if cfg["wall_lines"] is not None
            else slicer_params.get("wall_lines")
        ),
        "nozzle_mm": slicer_params.get("nozzle_mm"),
        "layer_height": slicer_params.get("layer_height"),
        "first_layer_height": slicer_params.get("first_layer_height"),
        "bed_x": slicer_params.get("bed_x"),
        "bed_y": slicer_params.get("bed_y"),
        "bed_z": slicer_params.get("bed_z"),
        "density_g_cm3": slicer_params.get("density_g_cm3"),
        "only_when_risky": cfg["only_when_risky"],
        "separate_tines_material": cfg["separate_tines_material"],
        "separate_objects_3mf": cfg["separate_objects_3mf"],
    }


def get_storage_dir(orca_mod) -> str | None:
    """Return plugin storage dir safely, or None if unavailable."""
    try:
        storage = orca_mod.host.plugin.storage()
        if storage:
            os.makedirs(storage, exist_ok=True)
            return str(storage)
    except Exception:
        return None
    return None


def load_shared_settings(orca_mod) -> dict[str, Any]:
    storage = get_storage_dir(orca_mod)
    if not storage:
        return {}
    path = os.path.join(storage, "settings.json")
    try:
        with open(path, "r", encoding="utf-8") as fh:
            data = json.load(fh)
            return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def save_shared_settings(orca_mod, cfg: dict[str, Any], source: str = "orca_ui") -> bool:
    storage = get_storage_dir(orca_mod)
    if not storage:
        return False
    path = os.path.join(storage, "settings.json")
    clean = sanitize_config(cfg)
    clean["_updated_at"] = time.time()
    clean["_source"] = source
    try:
        with open(path, "w", encoding="utf-8") as fh:
            json.dump(clean, fh, indent=2)
        return True
    except OSError:
        return False


def _synced_dir(orca_mod) -> str | None:
    storage = get_storage_dir(orca_mod)
    if not storage:
        return None
    path = os.path.join(storage, "synced")
    os.makedirs(path, exist_ok=True)
    return path


def save_synced_fins(orca_mod, meta: dict[str, Any], fin_tris_f32: bytes) -> dict[str, Any]:
    """Atomically persist custom fin triangles synced from VertiFins Web Studio."""
    sdir = _synced_dir(orca_mod)
    if not sdir:
        return dict(meta)
    bin_path = os.path.join(sdir, "synced_fin_tris.bin")
    bin_tmp = bin_path + ".tmp"
    with open(bin_tmp, "wb") as fh:
        fh.write(fin_tris_f32)
    os.replace(bin_tmp, bin_path)

    meta_out = dict(meta)
    meta_out["fin_tri_bytes"] = len(fin_tris_f32)
    meta_out["fin_tri_count"] = len(fin_tris_f32) // 36
    meta_path = os.path.join(sdir, "synced_fins.json")
    meta_tmp = meta_path + ".tmp"
    with open(meta_tmp, "w", encoding="utf-8") as fh:
        json.dump(meta_out, fh, indent=2)
    os.replace(meta_tmp, meta_path)
    return meta_out


def load_synced_fins(orca_mod) -> tuple[dict[str, Any], bytes] | None:
    """Load persisted custom fin metadata and raw float32 triangles, or None."""
    storage = get_storage_dir(orca_mod)
    if not storage:
        return None
    sdir = os.path.join(storage, "synced")
    meta_path = os.path.join(sdir, "synced_fins.json")
    bin_path = os.path.join(sdir, "synced_fin_tris.bin")
    try:
        with open(meta_path, "r", encoding="utf-8") as fh:
            meta = json.load(fh)
        with open(bin_path, "rb") as fh:
            raw = fh.read()
        if not isinstance(meta, dict):
            return None
        return meta, raw
    except (OSError, ValueError):
        return None


def clear_synced_fins(orca_mod) -> bool:
    """Remove persisted custom Web Studio fins so Step.posSlice reverts to auto-fins."""
    storage = get_storage_dir(orca_mod)
    if not storage:
        return False
    sdir = os.path.join(storage, "synced")
    removed = False
    for name in ("synced_fins.json", "synced_fin_tris.bin"):
        path = os.path.join(sdir, name)
        try:
            if os.path.exists(path):
                os.remove(path)
                removed = True
        except OSError:
            pass
    return removed
