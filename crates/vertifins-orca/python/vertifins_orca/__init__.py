"""VertiFins plugin for OrcaSlicer v2.5.4+ (Slice Pipeline + Script/Dock + Top-Level Live Sync Tab)."""

from __future__ import annotations

import json
import os
import re
import sys
import threading
from typing import Any

import orca

from . import _core
from .config_store import (
    DEFAULT_CONFIG,
    _read_updated_at,
    build_core_config,
    clear_synced_fins,
    extract_slicer_printer_params,
    get_storage_dir,
    load_shared_settings,
    load_synced_fins,
    merge_config,
    merge_latest_config,
    save_shared_settings,
)
from .mesh_extract import (
    compute_lslices_ref_center,
    extract_model_object_tris,
    extract_print_object_tris,
)
from .poly_ops import apply_layer_fins
from .sync_bridge import get_bridge
from .ui_html import build_config_ui_html, build_dock_panel_html

_GEOM_KEYS = (
    "material",
    "mode",
    "contact_mode",
    "fin_thickness_mm",
    "wall_lines",
    "breakaway_gap",
    "seam_overlap_mm",
    "tine_spacing",
    "grip_from_z",
    "brace_depth_pct",
    "kiss_mode",
    "tines_enabled",
    "tine_contact_offset",
    "round_feet",
    "cross_ribs_enabled",
    "cross_rib_above_mm",
    "uncapped_depth",
)

_SLUG_RE = re.compile(r"[^A-Za-z0-9._-]+")
_UI_LIFECYCLE_EVENTS = {
    "ObjectAdded",
    "ObjectDeleted",
    "ObjectTransformed",
    "ObjectChanged",
    "ObjectRenamed",
    "PlateSelected",
    "PresetSelected",
    "PresetSaved",
    "ProjectOpened",
    "NewProject",
}


def _slugify(name: str, fallback: str = "model") -> str:
    cleaned = _SLUG_RE.sub("_", (name or "").strip()).strip("._-")
    return cleaned[:64] if cleaned else fallback


def _exports_dir() -> str | None:
    storage = get_storage_dir(orca)
    if not storage:
        return None
    out = os.path.join(storage, "exports")
    os.makedirs(out, exist_ok=True)
    return out


def _event_name(event: Any) -> str:
    name = getattr(event, "name", None)
    return str(name) if name else str(event)


class _StudioController:
    """Shared UI-thread plate analyzer, settings sync, and Live Bridge coordinator."""

    def __init__(self) -> None:
        self._last_state: dict[str, Any] = {}
        self._views: list[Any] = []
        self._bridge = get_bridge(orca)
        self._bridge_listener_installed = False

    def register_view(self, sender) -> None:
        if sender not in self._views:
            self._views.append(sender)
        if not self._bridge_listener_installed:
            self._bridge.add_listener(self._on_bridge_event)
            self._bridge_listener_installed = True

    def unregister_view(self, sender) -> None:
        if sender in self._views:
            self._views.remove(sender)

    def _broadcast(self, state: dict[str, Any]) -> None:
        self._last_state = state
        for sender in list(self._views):
            try:
                sender(state)
            except Exception:
                pass

    def _on_bridge_event(self, event: str, payload: dict[str, Any]) -> None:
        state = dict(self._last_state or {})
        state["bridge_running"] = self._bridge.running
        state["bridge_port"] = self._bridge.port
        if event == "synced":
            state["synced"] = payload.get("synced")
            res = payload.get("result") or {}
            state["status"] = res.get("message", "Synced custom fins from Web Studio.")
            state["error"] = False
            state["config"] = merge_config(load_shared_settings(orca))
        elif event == "cleared":
            state["synced"] = None
            state["status"] = "Cleared synced fins — reverting to Auto-Fins."
            state["error"] = False
        self._broadcast(state)

    def has_tools(self) -> bool:
        return hasattr(orca.host, "tools") and hasattr(orca.host.tools, "call")

    def slicer_params(self) -> dict[str, Any]:
        try:
            bundle = orca.host.preset_bundle()
            return extract_slicer_printer_params(bundle.full_config_value)
        except Exception:
            return {}

    def _is_object_printable(self, model_obj) -> bool:
        instances = model_obj.instances()
        if not instances:
            return False
        return any(bool(getattr(inst, "printable", True)) for inst in instances)

    def analyze_or_export(
        self,
        user_cfg: dict[str, Any],
        do_export: bool,
        status_override: str | None = None,
    ) -> dict[str, Any]:
        model = orca.host.model()
        slicer_params = self.slicer_params()
        export_dir = _exports_dir()
        objects_out: list[dict[str, Any]] = []
        bridge_objects: list[dict[str, Any]] = []
        active_stl = b""
        active_meta: dict[str, Any] = {}
        last_export_path = ""
        total_fins = 0
        total_tines = 0

        for obj_idx, model_obj in enumerate(model.objects()):
            if not self._is_object_printable(model_obj):
                continue
            tris_bytes, inv_mat = extract_model_object_tris(model_obj, 0)
            if not tris_bytes:
                continue

            obj_params = extract_slicer_printer_params(
                lambda k: slicer_params.get(k),
                model_obj.config_value,
            )
            merged_slicer = dict(slicer_params)
            merged_slicer.update(obj_params)
            core_cfg = build_core_config(user_cfg, merged_slicer)
            obj_name = getattr(model_obj, "name", "") or f"object_{obj_idx}"

            item: dict[str, Any] = {"index": obj_idx, "name": obj_name}

            if do_export and export_dir:
                summary_json, threemf_bytes, stl_bytes = _core.export_fins_artifacts(
                    obj_name,
                    tris_bytes,
                    json.dumps(core_cfg),
                    inv_mat,
                )
                summary = json.loads(summary_json)
                slug = _slugify(obj_name, f"object_{obj_idx}")
                threemf_path = os.path.join(export_dir, f"{slug}_with_vertifins.3mf")
                stl_path = os.path.join(export_dir, f"{slug}_vertifins_only.stl")
                with open(threemf_path, "wb") as fh:
                    fh.write(threemf_bytes)
                with open(stl_path, "wb") as fh:
                    fh.write(stl_bytes)
                item["threemf_path"] = threemf_path
                item["stl_path"] = stl_path
                last_export_path = threemf_path
            else:
                summary_json = _core.analyze_and_auto_place(
                    obj_name,
                    tris_bytes,
                    json.dumps(core_cfg),
                    True,
                )
                summary = json.loads(summary_json)

            item["summary"] = summary
            total_fins += int(summary.get("fin_count", 0))
            total_tines += int(summary.get("tine_count", 0))
            objects_out.append(item)
            bridge_objects.append(
                {
                    "index": obj_idx,
                    "name": obj_name,
                    "size_mm": summary.get("size_mm", [0.0, 0.0, 0.0]),
                    "risk_level": summary.get("risk_level", "Unknown"),
                    "fin_count": int(summary.get("fin_count", 0)),
                    "tine_count": int(summary.get("tine_count", 0)),
                }
            )

            if not active_stl:
                try:
                    plate_meta_json, plate_stl = _core.export_plate_stl(obj_name, tris_bytes)
                    active_stl = bytes(plate_stl)
                    active_meta = json.loads(plate_meta_json)
                except Exception:
                    pass

        self._bridge.update_snapshot(
            objects=bridge_objects,
            active_stl=active_stl,
            active_meta=active_meta,
            slicer_params=slicer_params,
            has_tools=self.has_tools(),
        )

        loaded_sync = load_synced_fins(orca)
        synced_meta = loaded_sync[0] if loaded_sync else None

        if status_override is not None:
            status_msg = status_override
        elif not objects_out:
            status_msg = "No printable models found on the build plate."
        elif do_export:
            status_msg = (
                f"Synced {len(objects_out)} object(s): {total_fins} fin(s), "
                f"{total_tines} tines ready."
            )
        else:
            status_msg = (
                f"Analyzed {len(objects_out)} object(s): {total_fins} fin(s), "
                f"{total_tines} tines planned."
            )

        state = {
            "version": _core.core_version(),
            "has_tools": self.has_tools(),
            "bridge_running": self._bridge.running,
            "bridge_port": self._bridge.port,
            "synced": synced_meta,
            "config": user_cfg,
            "objects": objects_out,
            "export_dir": export_dir or "",
            "last_export_path": last_export_path,
            "total_fins": total_fins,
            "total_tines": total_tines,
            "status": status_msg,
            "error": False,
        }
        self._last_state = state
        return state

    def run_tools_part_add(self, state: dict[str, Any]) -> None:
        """Dispatch part_add off the UI thread (required by OrcaSlicer Nightly/2.6+)."""
        targets = [
            (item["index"], item["name"], item["stl_path"])
            for item in state.get("objects", [])
            if item.get("stl_path") and item.get("summary", {}).get("fin_count", 0) > 0
        ]
        if not targets:
            return

        def worker() -> None:
            added = 0
            errors: list[str] = []
            for obj_idx, obj_name, stl_path in targets:
                try:
                    orca.host.tools.call(
                        "part_add",
                        {"type": "part", "path": stl_path, "object": obj_idx},
                    )
                    added += 1
                except Exception as exc:
                    errors.append(f"{obj_name}: {exc}")

            if errors:
                msg = (
                    f"VertiFins added to {added} object(s); "
                    f"fallback to exported 3MF/STL ({'; '.join(errors)})"
                )
                level = orca.host.ui.NotificationLevel.RegularNotificationLevel
            else:
                msg = f"VertiFins attached fins directly to {added} object(s)."
                level = orca.host.ui.NotificationLevel.PrintInfoNotificationLevel

            try:
                orca.host.ui.push_notification(level, msg)
            except Exception:
                pass

            updated = dict(state)
            updated["status"] = msg
            updated["error"] = bool(errors) and added == 0
            self._broadcast(updated)

        thread = threading.Thread(target=worker, daemon=True)
        thread.start()

    def handle_message(self, data: Any, cap) -> None:
        if isinstance(data, str):
            try:
                data = json.loads(data)
            except ValueError:
                return
        if not isinstance(data, dict):
            return

        action = data.get("action")
        incoming_cfg = data.get("config")

        try:
            current_cfg = merge_latest_config(cap.get_config(), load_shared_settings(orca))
            if action == "ready":
                if self._last_state:
                    state = dict(self._last_state)
                    state["bridge_running"] = self._bridge.running
                    state["bridge_port"] = self._bridge.port
                    state["config"] = current_cfg
                    loaded_sync = load_synced_fins(orca)
                    state["synced"] = loaded_sync[0] if loaded_sync else None
                    self._broadcast(state)
                else:
                    state = self.analyze_or_export(current_cfg, do_export=False)
                    self._broadcast(state)
            elif action in ("auto_sync_config", "save_config"):
                cfg = merge_config(current_cfg, incoming_cfg)
                cfg["bridge_enabled"] = self._bridge.running
                switched_auto = False
                if isinstance(incoming_cfg, dict) and load_synced_fins(orca) is not None:
                    if any(cfg.get(k) != current_cfg.get(k) for k in _GEOM_KEYS):
                        cfg["use_synced_fins"] = False
                        switched_auto = True
                cap.save_config(json.dumps(cfg))
                save_shared_settings(orca, cfg, source="orca_ui")
                if switched_auto:
                    note = (
                        "Applied OrcaSlicer settings (switched to live Auto-Fins) "
                        "— click Slice Plate to update Preview."
                    )
                else:
                    note = (
                        "Auto-synced settings with Slice Pipeline."
                        if action == "auto_sync_config"
                        else "Saved settings & synced with Slice Pipeline."
                    )
                state = self.analyze_or_export(cfg, do_export=False, status_override=note)
                self._broadcast(state)
            elif action == "analyze":
                cfg = merge_config(current_cfg, incoming_cfg)
                state = self.analyze_or_export(cfg, do_export=False)
                self._broadcast(state)
            elif action in ("sync_now", "export"):
                cfg = merge_config(current_cfg, incoming_cfg)
                cfg["bridge_enabled"] = self._bridge.running
                if isinstance(incoming_cfg, dict) and load_synced_fins(orca) is not None:
                    if any(cfg.get(k) != current_cfg.get(k) for k in _GEOM_KEYS):
                        cfg["use_synced_fins"] = False
                cap.save_config(json.dumps(cfg))
                save_shared_settings(orca, cfg, source="orca_ui")
                state = self.analyze_or_export(cfg, do_export=True)
                self._broadcast(state)
                if action == "sync_now" and self.has_tools() and state.get("total_fins", 0) > 0:
                    self.run_tools_part_add(state)
            elif action == "add_part_tools":
                cfg = merge_config(current_cfg, incoming_cfg)
                state = self.analyze_or_export(cfg, do_export=True)
                if self.has_tools():
                    state["status"] = "Attaching fins via OrcaSlicer part_add…"
                    self._broadcast(state)
                    self.run_tools_part_add(state)
                else:
                    state["status"] = (
                        "Direct part_add requires OrcaSlicer Nightly/2.6+; "
                        "exported 3MF + STL instead."
                    )
                    self._broadcast(state)
            elif action == "toggle_bridge":
                cfg = merge_config(current_cfg)
                if self._bridge.running:
                    self._bridge.stop()
                    cfg["bridge_enabled"] = False
                    cap.save_config(json.dumps(cfg))
                    save_shared_settings(orca, cfg)
                    state = dict(self._last_state or {})
                    state.update(
                        {
                            "bridge_running": False,
                            "bridge_port": self._bridge.port,
                            "config": cfg,
                            "status": "Live Bridge stopped.",
                            "error": False,
                        }
                    )
                    self._broadcast(state)
                else:
                    ok, msg = self._bridge.start(int(cfg.get("bridge_port", 47123)))
                    if ok:
                        cfg["bridge_enabled"] = True
                        cap.save_config(json.dumps(cfg))
                        save_shared_settings(orca, cfg)
                        try:
                            state = self.analyze_or_export(cfg, do_export=False, status_override=msg)
                        except Exception:
                            state = dict(self._last_state or {})
                            state.update(
                                {
                                    "bridge_running": True,
                                    "bridge_port": self._bridge.port,
                                    "config": cfg,
                                    "status": msg,
                                    "error": False,
                                }
                            )
                    else:
                        state = dict(self._last_state or {})
                        state.update(
                            {
                                "bridge_running": False,
                                "status": msg,
                                "error": True,
                            }
                        )
                    self._broadcast(state)
            elif action == "clear_synced":
                clear_synced_fins(orca)
                self._bridge.set_synced_meta(None)
                state = dict(self._last_state or {})
                state["synced"] = None
                state["status"] = "Cleared synced fins — reverting to Auto-Fins."
                state["error"] = False
                self._broadcast(state)
            elif action == "open_exports_dir":
                export_dir = _exports_dir()
                if not export_dir:
                    return
                if sys.platform == "win32" and hasattr(os, "startfile"):
                    os.startfile(export_dir)
                    msg = f"Opened {export_dir}"
                else:
                    msg = f"Exports folder: {export_dir}"
                state = dict(self._last_state or {})
                state["export_dir"] = export_dir
                state["status"] = msg
                state["error"] = False
                self._broadcast(state)
        except Exception as exc:
            err_state = dict(self._last_state or {})
            err_state["status"] = f"Error: {exc}"
            err_state["error"] = True
            self._broadcast(err_state)

    def handle_lifecycle_event(self, event: Any, cap) -> None:
        if _event_name(event) not in _UI_LIFECYCLE_EVENTS:
            return
        try:
            cfg = merge_latest_config(cap.get_config(), load_shared_settings(orca))
            state = self.analyze_or_export(cfg, do_export=False)
            self._broadcast(state)
        except Exception:
            pass

    def maybe_autostart_bridge(self, cap) -> None:
        try:
            cfg = merge_latest_config(cap.get_config(), load_shared_settings(orca))
            if cfg.get("bridge_enabled") and not self._bridge.running:
                self._bridge.start(int(cfg.get("bridge_port", 47123)))
        except Exception:
            pass


_CONTROLLER: _StudioController | None = None


def _get_controller() -> _StudioController:
    global _CONTROLLER
    if _CONTROLLER is None:
        _CONTROLLER = _StudioController()
    return _CONTROLLER


def _sizes_match(a: list[float] | tuple[float, ...], b: list[float] | tuple[float, ...], tol: float = 5.0) -> bool:
    if len(a) < 3 or len(b) < 3:
        return False
    return all(abs(float(a[i]) - float(b[i])) <= tol for i in range(3))


class VertiFinsSliceCapability(orca.slicing.SlicingPipelineCapabilityBase):
    """Injects synced custom Web Studio fins or automatic VertiFins during Step.posSlice."""

    def get_name(self) -> str:
        return "VertiFins Auto-Fins (Slice)"

    def get_default_config(self) -> dict[str, Any]:
        return dict(DEFAULT_CONFIG)

    def has_config_ui(self) -> bool:
        return True

    def get_config_ui(self) -> str:
        return build_config_ui_html()

    def _effective_config(self) -> dict[str, Any]:
        shared = load_shared_settings(orca)
        cap_cfg = self.get_config()
        return merge_latest_config(cap_cfg, shared)

    def execute(self, ctx):
        # Fast-return for every non-posSlice hook; never touch orca.host.ui here.
        if ctx.step != orca.slicing.Step.posSlice:
            return orca.ExecutionResult.success()
        if ctx.cancelled():
            return orca.ExecutionResult.skipped("Cancelled")

        print_obj = ctx.object
        if print_obj is None:
            return orca.ExecutionResult.success()

        layers = print_obj.layers()
        if not layers:
            return orca.ExecutionResult.skipped("No layers")

        tris_bytes = extract_print_object_tris(print_obj)
        if not tris_bytes:
            return orca.ExecutionResult.skipped("No model-part triangles")

        user_cfg = self._effective_config()
        slicer_params = extract_slicer_printer_params(
            ctx.config_value,
            print_obj.config_value,
        )
        core_cfg = build_core_config(user_cfg, slicer_params)

        unit_mm = float(orca.slicing.unscale(1))
        if unit_mm <= 0.0:
            return orca.ExecutionResult.failure(
                orca.PluginResult.RecoverableError,
                "Invalid OrcaSlicer scaling factor",
            )
        scale_per_mm = 1.0 / unit_mm

        slice_zs = [float(layer.slice_z) for layer in layers]
        ref_info = compute_lslices_ref_center(layers, orca.slicing.unscale)
        ref_z = ref_info[0] if ref_info is not None else None
        ref_center = ref_info[1] if ref_info is not None else None
        obj_name = getattr(print_obj.model_object(), "name", "") or "model"

        used_synced = False
        layer_loops: list[tuple[int, list[list[tuple[int, int]]]]] = []
        summary: dict[str, Any] = {}

        if user_cfg.get("use_synced_fins", True):
            loaded = load_synced_fins(orca)
            if loaded is not None:
                s_meta, fin_tris_f32 = loaded
                cap_ts = _read_updated_at(self.get_config())
                synced_ts = float(s_meta.get("synced_at", 0.0) or 0.0)
                if fin_tris_f32 and not (cap_ts > synced_ts):
                    probe_json, probe_loops = _core.slice_synced_fins(
                        obj_name,
                        tris_bytes,
                        fin_tris_f32,
                        slice_zs,
                        scale_per_mm,
                        ref_z,
                        ref_center,
                    )
                    probe_meta = json.loads(probe_json)
                    expected_sz = s_meta.get("model_size_mm") or []
                    actual_sz = probe_meta.get("part_size_mm") or []
                    if s_meta.get("force_match") or _sizes_match(expected_sz, actual_sz, tol=5.0):
                        used_synced = True
                        layer_loops = probe_loops
                        summary = {
                            "fin_count": int(s_meta.get("fin_count", 0)),
                            "tine_count": int(s_meta.get("tine_count", 0)),
                            "support_mass_g": float(s_meta.get("support_mass_g", 0.0)),
                        }

        if not used_synced:
            summary_json, layer_loops = _core.generate_fin_slices(
                obj_name,
                tris_bytes,
                json.dumps(core_cfg),
                slice_zs,
                scale_per_mm,
                ref_z,
                ref_center,
            )
            summary = json.loads(summary_json)

            if summary.get("skipped_low_risk"):
                return orca.ExecutionResult.skipped(f"{obj_name}: {summary.get('advice', 'Low risk')}")

            if not layer_loops or summary.get("fin_count", 0) == 0:
                return orca.ExecutionResult.skipped(
                    f"{obj_name}: {summary.get('message', 'No fins placed')}"
                )

        kiss_mode = user_cfg.get("kiss_mode", "fused")
        modified_layers = 0
        for layer_idx, raw_loops in layer_loops:
            if ctx.cancelled():
                return orca.ExecutionResult.skipped("Cancelled")
            if layer_idx < 0 or layer_idx >= len(layers):
                continue
            layer = layers[layer_idx]
            regions = layer.regions()
            if not regions:
                continue
            if apply_layer_fins(
                raw_loops,
                layer,
                regions[0],
                scale_per_mm,
                kiss_mode,
                orca.host,
            ):
                modified_layers += 1

        if modified_layers == 0:
            return orca.ExecutionResult.skipped(f"{obj_name}: no non-empty fin layers after clipping")

        source = "synced" if used_synced else "injected"
        return orca.ExecutionResult.success(
            f"{obj_name}: {source} {summary['fin_count']} fin(s) "
            f"({summary['tine_count']} tines, ~{summary['support_mass_g']:.1f}g) "
            f"across {modified_layers} layers"
        )


class VertiFinsScriptCapability(orca.script.ScriptPluginCapabilityBase):
    """One-click Speed Dial action & docked Studio panel for VertiFins."""

    def __init__(self) -> None:
        super().__init__()
        self._panel = None
        self._ctrl = _get_controller()
        self._sender = self._post_panel

    def get_name(self) -> str:
        return "VertiFins Add Fins"

    def get_default_config(self) -> dict[str, Any]:
        return dict(DEFAULT_CONFIG)

    def has_config_ui(self) -> bool:
        return True

    def get_config_ui(self) -> str:
        return build_config_ui_html()

    def on_unload(self) -> None:
        self._ctrl.unregister_view(self._sender)
        if self._panel is not None:
            try:
                if self._panel.is_open():
                    self._panel.close()
            except Exception:
                pass
            self._panel = None

    def on_lifecycle_event(self, event, _ctx) -> None:
        if self._panel is not None:
            self._ctrl.handle_lifecycle_event(event, self)

    def _post_panel(self, payload: dict[str, Any]) -> None:
        if self._panel is not None:
            try:
                if self._panel.is_open():
                    self._panel.post(payload)
            except Exception:
                pass

    def _on_panel_close(self) -> None:
        self._ctrl.unregister_view(self._sender)
        self._panel = None

    def _open_or_show_panel(self) -> None:
        if self._panel is not None:
            try:
                if self._panel.is_open():
                    self._panel.show()
                    if self._ctrl._last_state:
                        self._panel.post(self._ctrl._last_state)
                    return
            except Exception:
                self._panel = None

        self._ctrl.register_view(self._sender)
        self._panel = orca.host.ui.create_dock_panel(
            build_dock_panel_html(is_page=False),
            title="VertiFins",
            width=340,
            height=600,
            on_message=lambda data: self._ctrl.handle_message(data, self),
            on_close=self._on_panel_close,
            dock="right",
        )

    def execute(self):
        cfg = merge_latest_config(self.get_config(), load_shared_settings(orca))
        save_shared_settings(orca, cfg)
        state = self._ctrl.analyze_or_export(cfg, do_export=True)
        self._open_or_show_panel()
        self._post_panel(state)

        if self._ctrl.has_tools() and state.get("total_fins", 0) > 0:
            self._ctrl.run_tools_part_add(state)
        else:
            note = state.get("status", "VertiFins sync complete.")
            try:
                orca.host.ui.push_notification(
                    orca.host.ui.NotificationLevel.PrintInfoNotificationLevel,
                    f"VertiFins: {note}",
                    "Open Panel",
                    self._open_or_show_panel,
                )
            except Exception:
                pass

        return orca.ExecutionResult.success(state.get("status", "Done"))


class VertiFinsPageCapability(orca.pages.PagesPluginCapabilityBase):
    """Top-level VertiFins tab with realtime plate monitoring and Live Web Studio Bridge."""

    def __init__(self) -> None:
        super().__init__()
        self._ctrl = _get_controller()
        self._sender = self._post_page

    def get_name(self) -> str:
        return "VertiFins"

    def get_default_config(self) -> dict[str, Any]:
        return dict(DEFAULT_CONFIG)

    def get_icon(self) -> str:
        return ""

    def get_ui(self) -> str:
        return build_dock_panel_html(is_page=True)

    def _post_page(self, payload: dict[str, Any]) -> None:
        try:
            self.post_message(payload)
        except Exception:
            pass

    def on_load(self) -> None:
        self._ctrl.register_view(self._sender)
        self._ctrl.maybe_autostart_bridge(self)

    def on_unload(self) -> None:
        self._ctrl.unregister_view(self._sender)
        get_bridge(orca).stop()

    def on_message(self, data: str) -> None:
        self._ctrl.handle_message(data, self)

    def on_lifecycle_event(self, event, _ctx) -> None:
        self._ctrl.handle_lifecycle_event(event, self)


@orca.plugin
class VertiFinsPlugin(orca.base):
    """Registers Auto-Fins (Slice Pipeline), Add Fins (Script/Dock), and VertiFins (Top Tab)."""

    def register_capabilities(self) -> None:
        orca.register_capability(VertiFinsSliceCapability)
        orca.register_capability(VertiFinsScriptCapability)
        orca.register_capability(VertiFinsPageCapability)
