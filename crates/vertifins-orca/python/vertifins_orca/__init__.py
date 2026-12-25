"""VertiFins plugin for OrcaSlicer v2.5.4+ (Slicing Pipeline + Script/Dock Panel)."""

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
    build_core_config,
    extract_slicer_printer_params,
    get_storage_dir,
    load_shared_settings,
    merge_config,
    save_shared_settings,
)
from .mesh_extract import (
    compute_lslices_ref_center,
    extract_model_object_tris,
    extract_print_object_tris,
)
from .poly_ops import merge_and_clip_layer_fins
from .ui_html import build_config_ui_html, build_dock_panel_html

_SLUG_RE = re.compile(r"[^A-Za-z0-9._-]+")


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


class VertiFinsSliceCapability(orca.slicing.SlicingPipelineCapabilityBase):
    """Injects VertiFins vertical braces and 1-layer breakaway tines during Step.posSlice."""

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
        return merge_config(shared, cap_cfg)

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

        kiss_mode = user_cfg.get("kiss_mode", "separate_wall")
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
            fin_exes = merge_and_clip_layer_fins(
                raw_loops,
                layer.lslices(),
                scale_per_mm,
                kiss_mode,
                orca.host,
            )
            if not fin_exes:
                continue
            regions[0].slices.append(fin_exes, orca.host.SurfaceType.stInternal)
            layer.make_slices()
            modified_layers += 1

        if modified_layers == 0:
            return orca.ExecutionResult.skipped(f"{obj_name}: no non-empty fin layers after clipping")

        return orca.ExecutionResult.success(
            f"{obj_name}: injected {summary['fin_count']} fin(s) "
            f"({summary['tine_count']} tines, ~{summary['support_mass_g']:.1f}g) "
            f"across {modified_layers} layers"
        )


class VertiFinsScriptCapability(orca.script.ScriptPluginCapabilityBase):
    """One-click Speed Dial action & docked Studio panel for VertiFins."""

    def __init__(self) -> None:
        super().__init__()
        self._panel = None
        self._last_state: dict[str, Any] = {}

    def get_name(self) -> str:
        return "VertiFins Add Fins"

    def get_default_config(self) -> dict[str, Any]:
        return dict(DEFAULT_CONFIG)

    def has_config_ui(self) -> bool:
        return True

    def get_config_ui(self) -> str:
        return build_config_ui_html()

    def on_unload(self) -> None:
        if self._panel is not None:
            try:
                if self._panel.is_open():
                    self._panel.close()
            except Exception:
                pass
            self._panel = None

    def _effective_config(self) -> dict[str, Any]:
        shared = load_shared_settings(orca)
        cap_cfg = self.get_config()
        return merge_config(cap_cfg, shared)

    def _slicer_params(self) -> dict[str, Any]:
        try:
            bundle = orca.host.preset_bundle()
            return extract_slicer_printer_params(bundle.full_config_value)
        except Exception:
            return {}

    def _has_tools(self) -> bool:
        return hasattr(orca.host, "tools") and hasattr(orca.host.tools, "call")

    def _is_object_printable(self, model_obj) -> bool:
        instances = model_obj.instances()
        if not instances:
            return False
        return any(bool(getattr(inst, "printable", True)) for inst in instances)

    def _analyze_or_export(self, user_cfg: dict[str, Any], do_export: bool) -> dict[str, Any]:
        model = orca.host.model()
        slicer_params = self._slicer_params()
        export_dir = _exports_dir() if do_export else _exports_dir()
        objects_out: list[dict[str, Any]] = []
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

            item: dict[str, Any] = {
                "index": obj_idx,
                "name": obj_name,
            }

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

        if not objects_out:
            status_msg = "No printable models found on the build plate."
        elif do_export:
            status_msg = (
                f"Exported {len(objects_out)} object(s): {total_fins} fin(s), "
                f"{total_tines} tines ready."
            )
        else:
            status_msg = (
                f"Analyzed {len(objects_out)} object(s): {total_fins} fin(s), "
                f"{total_tines} tines planned."
            )

        return {
            "version": _core.core_version(),
            "has_tools": self._has_tools(),
            "config": user_cfg,
            "objects": objects_out,
            "export_dir": export_dir or "",
            "last_export_path": last_export_path,
            "total_fins": total_fins,
            "total_tines": total_tines,
            "status": status_msg,
            "error": False,
        }

    def _run_tools_part_add(self, state: dict[str, Any]) -> None:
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

            if self._panel is not None:
                try:
                    if self._panel.is_open():
                        self._panel.post(
                            {
                                **state,
                                "status": msg,
                                "error": bool(errors) and added == 0,
                            }
                        )
                except Exception:
                    pass

        thread = threading.Thread(target=worker, daemon=True)
        thread.start()

    def _open_or_show_panel(self) -> None:
        if self._panel is not None:
            try:
                if self._panel.is_open():
                    self._panel.show()
                    if self._last_state:
                        self._panel.post(self._last_state)
                    return
            except Exception:
                self._panel = None

        self._panel = orca.host.ui.create_dock_panel(
            build_dock_panel_html(),
            title="VertiFins",
            width=340,
            height=560,
            on_message=self._on_panel_message,
            on_close=self._on_panel_close,
            dock="right",
        )

    def _on_panel_close(self) -> None:
        self._panel = None

    def _post_panel(self, payload: dict[str, Any]) -> None:
        self._last_state = payload
        if self._panel is not None:
            try:
                if self._panel.is_open():
                    self._panel.post(payload)
            except Exception:
                pass

    def _on_panel_message(self, data: Any) -> None:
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
            if action == "ready":
                if not self._last_state:
                    self._last_state = self._analyze_or_export(
                        self._effective_config(), do_export=False
                    )
                self._post_panel(self._last_state)
            elif action == "analyze":
                cfg = merge_config(self._effective_config(), incoming_cfg)
                state = self._analyze_or_export(cfg, do_export=False)
                self._post_panel(state)
            elif action == "save_config":
                cfg = merge_config(self._effective_config(), incoming_cfg)
                saved_cap = self.save_config(json.dumps(cfg))
                saved_shared = save_shared_settings(orca, cfg)
                state = dict(self._last_state or {})
                state["config"] = cfg
                state["version"] = _core.core_version()
                state["has_tools"] = self._has_tools()
                state["error"] = not (saved_cap or saved_shared)
                state["status"] = (
                    "Saved settings & synced with Auto-Fins (Slice)."
                    if (saved_cap or saved_shared)
                    else "Could not persist settings."
                )
                self._post_panel(state)
            elif action == "export":
                cfg = merge_config(self._effective_config(), incoming_cfg)
                self.save_config(json.dumps(cfg))
                save_shared_settings(orca, cfg)
                state = self._analyze_or_export(cfg, do_export=True)
                self._post_panel(state)
            elif action == "add_part_tools":
                cfg = merge_config(self._effective_config(), incoming_cfg)
                state = self._analyze_or_export(cfg, do_export=True)
                if self._has_tools():
                    state["status"] = "Attaching fins via OrcaSlicer part_add…"
                    self._post_panel(state)
                    self._run_tools_part_add(state)
                else:
                    state["status"] = (
                        "Direct part_add requires OrcaSlicer Nightly/2.6+; "
                        "exported 3MF + STL instead."
                    )
                    self._post_panel(state)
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
                self._post_panel(state)
        except Exception as exc:
            err_state = dict(self._last_state or {})
            err_state["status"] = f"Error: {exc}"
            err_state["error"] = True
            self._post_panel(err_state)

    def execute(self):
        cfg = self._effective_config()
        save_shared_settings(orca, cfg)

        state = self._analyze_or_export(cfg, do_export=True)
        self._last_state = state
        self._open_or_show_panel()

        if self._has_tools() and state.get("total_fins", 0) > 0:
            self._run_tools_part_add(state)
        else:
            note = state.get("status", "VertiFins analysis complete.")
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


@orca.plugin
class VertiFinsPlugin(orca.base):
    """Registers both Auto-Fins (Slice Pipeline) and Add Fins (Script / Dock Panel)."""

    def register_capabilities(self) -> None:
        orca.register_capability(VertiFinsSliceCapability)
        orca.register_capability(VertiFinsScriptCapability)
