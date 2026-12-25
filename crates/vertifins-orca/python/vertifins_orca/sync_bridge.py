"""Loopback HTTP Live Sync Bridge connecting VertiFins Web Studio to OrcaSlicer."""

from __future__ import annotations

import base64
import json
import os
import re
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Callable
from urllib.parse import quote

from . import _core
from .config_store import (
    clear_synced_fins,
    get_storage_dir,
    load_shared_settings,
    load_synced_fins,
    merge_config,
    save_shared_settings,
    save_synced_fins,
)

MAX_BODY_BYTES = 32 * 1024 * 1024
_SLUG_RE = re.compile(r"[^A-Za-z0-9._-]+")


def _slugify(name: str, fallback: str = "model") -> str:
    cleaned = _SLUG_RE.sub("_", (name or "").strip()).strip("._-")
    return cleaned[:64] if cleaned else fallback


def _cors_headers(handler: BaseHTTPRequestHandler, expose_headers: str = "") -> None:
    handler.send_header("Access-Control-Allow-Origin", "*")
    handler.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
    handler.send_header("Access-Control-Allow-Headers", "Content-Type")
    handler.send_header("Access-Control-Allow-Private-Network", "true")
    if expose_headers:
        handler.send_header("Access-Control-Expose-Headers", expose_headers)


class SyncBridge:
    """Thread-safe 127.0.0.1 HTTP bridge with cached UI-thread plate snapshots."""

    def __init__(self, orca_mod) -> None:
        self._orca = orca_mod
        self._lock = threading.Lock()
        self._server: ThreadingHTTPServer | None = None
        self._thread: threading.Thread | None = None
        self._port: int = 47123
        self._plate_objects: list[dict[str, Any]] = []
        self._active_plate_stl: bytes = b""
        self._active_plate_meta: dict[str, Any] = {}
        self._slicer_params: dict[str, Any] = {}
        self._synced_meta: dict[str, Any] | None = None
        self._has_tools: bool = False
        self._listeners: list[Callable[[str, dict[str, Any]], None]] = []

    def add_listener(self, fn: Callable[[str, dict[str, Any]], None]) -> None:
        with self._lock:
            if fn not in self._listeners:
                self._listeners.append(fn)

    def remove_listener(self, fn: Callable[[str, dict[str, Any]], None]) -> None:
        with self._lock:
            if fn in self._listeners:
                self._listeners.remove(fn)

    def _emit(self, event: str, payload: dict[str, Any]) -> None:
        with self._lock:
            listeners = list(self._listeners)
        for fn in listeners:
            try:
                fn(event, payload)
            except Exception:
                pass

    @property
    def running(self) -> bool:
        with self._lock:
            return self._server is not None

    @property
    def port(self) -> int:
        with self._lock:
            return self._port

    def status_dict(self) -> dict[str, Any]:
        with self._lock:
            return {
                "ok": True,
                "version": _core.core_version(),
                "port": self._port,
                "running": self._server is not None,
                "has_tools": self._has_tools,
                "objects": list(self._plate_objects),
                "active_model": dict(self._active_plate_meta) if self._active_plate_meta else None,
                "synced": dict(self._synced_meta) if self._synced_meta else None,
                "slicer_params": dict(self._slicer_params),
            }

    def update_snapshot(
        self,
        *,
        objects: list[dict[str, Any]],
        active_stl: bytes,
        active_meta: dict[str, Any],
        slicer_params: dict[str, Any],
        has_tools: bool,
    ) -> None:
        synced_meta = None
        loaded = load_synced_fins(self._orca)
        if loaded is not None:
            synced_meta = loaded[0]
        with self._lock:
            self._plate_objects = list(objects)
            self._active_plate_stl = active_stl
            self._active_plate_meta = dict(active_meta) if active_meta else {}
            self._slicer_params = dict(slicer_params)
            self._has_tools = bool(has_tools)
            self._synced_meta = synced_meta

    def set_synced_meta(self, meta: dict[str, Any] | None) -> None:
        with self._lock:
            self._synced_meta = dict(meta) if meta else None

    def get_plate_stl(self) -> tuple[bytes, dict[str, Any]]:
        with self._lock:
            return self._active_plate_stl, dict(self._active_plate_meta)

    def start(self, port: int = 47123) -> tuple[bool, str]:
        with self._lock:
            if self._server is not None and (port == 0 or port == self._port):
                return True, f"Live Bridge already running on http://127.0.0.1:{self._port}"
        if self.running:
            self.stop()

        bridge = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
                return

            def _send_json(self, code: int, data: dict[str, Any]) -> None:
                body = json.dumps(data).encode("utf-8")
                self.send_response(code)
                _cors_headers(self)
                self.send_header("Content-Type", "application/json; charset=utf-8")
                self.send_header("Cache-Control", "no-store")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_OPTIONS(self) -> None:  # noqa: N802
                self.send_response(204)
                _cors_headers(self)
                self.send_header("Content-Length", "0")
                self.end_headers()

            def do_GET(self) -> None:  # noqa: N802
                path = self.path.split("?", 1)[0]
                if path == "/status":
                    self._send_json(200, bridge.status_dict())
                    return
                if path == "/plate-model":
                    stl, meta = bridge.get_plate_stl()
                    if not stl:
                        self._send_json(404, {"ok": False, "error": "No printable model on OrcaSlicer plate"})
                        return
                    name = str(meta.get("name") or "orca_plate_model")
                    size = meta.get("size_mm") or [0.0, 0.0, 0.0]
                    size_str = ",".join(f"{float(v):.3f}" for v in size[:3])
                    self.send_response(200)
                    _cors_headers(
                        self,
                        expose_headers="X-VertiFins-Model-Name, X-VertiFins-Model-Size",
                    )
                    self.send_header("Content-Type", "application/octet-stream")
                    self.send_header("Cache-Control", "no-store")
                    safe_name = quote(name.replace("\r", " ").replace("\n", " "), safe="._()-")
                    self.send_header("X-VertiFins-Model-Name", safe_name)
                    self.send_header("X-VertiFins-Model-Size", size_str)
                    self.send_header("Content-Length", str(len(stl)))
                    self.end_headers()
                    self.wfile.write(stl)
                    return
                self._send_json(404, {"ok": False, "error": f"Unknown endpoint: {path}"})

            def do_POST(self) -> None:  # noqa: N802
                path = self.path.split("?", 1)[0]
                if path == "/clear-sync":
                    clear_synced_fins(bridge._orca)
                    bridge.set_synced_meta(None)
                    bridge._emit("cleared", {})
                    self._send_json(200, {"ok": True, "message": "Cleared synced fins — reverting to Auto-Fins."})
                    return

                if path != "/sync":
                    self._send_json(404, {"ok": False, "error": f"Unknown endpoint: {path}"})
                    return

                try:
                    length = int(self.headers.get("Content-Length", "0"))
                except ValueError:
                    length = 0
                if length <= 0 or length > MAX_BODY_BYTES:
                    self._send_json(
                        413 if length > MAX_BODY_BYTES else 400,
                        {"ok": False, "error": "Invalid or oversized payload (max 32 MB)"},
                    )
                    return

                try:
                    raw_body = self.rfile.read(length)
                    payload = json.loads(raw_body.decode("utf-8"))
                    if not isinstance(payload, dict):
                        raise ValueError("JSON body must be an object")
                except Exception as exc:
                    self._send_json(400, {"ok": False, "error": f"Bad JSON: {exc}"})
                    return

                try:
                    result = bridge._handle_sync_payload(payload)
                    self._send_json(200, result)
                except Exception as exc:
                    self._send_json(400, {"ok": False, "error": str(exc)})

        try:
            # Bind synchronously on the calling (UI) thread so OrcaSlicer permission prompts stay clean.
            class ReuseServer(ThreadingHTTPServer):
                allow_reuse_address = True

            server = ReuseServer(("127.0.0.1", port), Handler)
        except Exception as exc:
            return False, f"Could not start Live Bridge on 127.0.0.1:{port}: {exc}"

        actual_port = int(server.server_address[1])
        thread = threading.Thread(
            target=server.serve_forever,
            name="vertifins-sync-bridge",
            daemon=True,
        )
        try:
            thread.start()
        except Exception as exc:
            try:
                server.server_close()
            except Exception:
                pass
            return False, f"Could not start Live Bridge thread: {exc}"
        with self._lock:
            self._server = server
            self._thread = thread
            self._port = actual_port
        return True, f"Live Bridge listening on http://127.0.0.1:{actual_port}"

    def stop(self) -> None:
        with self._lock:
            server = self._server
            thread = self._thread
            self._server = None
            self._thread = None
        if server is not None:
            try:
                server.shutdown()
            except Exception:
                pass
            try:
                server.server_close()
            except Exception:
                pass
        if thread is not None:
            try:
                thread.join(timeout=1.5)
            except Exception:
                pass

    def _handle_sync_payload(self, payload: dict[str, Any]) -> dict[str, Any]:
        model_name = str(payload.get("model_name") or "model")
        size_mm = payload.get("model_size_mm") or [0.0, 0.0, 0.0]
        fin_count = int(payload.get("fin_count") or 0)
        tine_count = int(payload.get("tine_count") or 0)
        support_mass_g = float(payload.get("support_mass_g") or 0.0)
        fin_tris_b64 = payload.get("fin_tris_b64") or ""

        fin_tris_raw = base64.b64decode(fin_tris_b64) if fin_tris_b64 else b""
        if fin_tris_raw and len(fin_tris_raw) % 36 != 0:
            raise ValueError("fin_tris_b64 decoded length must be a multiple of 36 bytes (9 float32/tri)")

        meta = {
            "model_name": model_name,
            "model_size_mm": [float(v) for v in size_mm[:3]],
            "fin_count": fin_count,
            "tine_count": tine_count,
            "support_mass_g": support_mass_g,
            "synced_at": time.time(),
            "force_match": bool(payload.get("force_match", False)),
            "source": "web_studio",
        }
        saved_meta = save_synced_fins(self._orca, meta, fin_tris_raw)
        self.set_synced_meta(saved_meta)

        incoming_cfg = payload.get("fin_config")
        if isinstance(incoming_cfg, dict):
            existing = load_shared_settings(self._orca)
            merged = merge_config(existing, incoming_cfg)
            merged["use_synced_fins"] = True
            save_shared_settings(self._orca, merged, source="web_studio")

        threemf_path = ""
        stl_path = ""
        storage = get_storage_dir(self._orca)
        if storage:
            exports_dir = os.path.join(storage, "exports")
            os.makedirs(exports_dir, exist_ok=True)
            slug = _slugify(model_name)
            threemf_b64 = payload.get("threemf_b64")
            if threemf_b64:
                data = base64.b64decode(threemf_b64)
                threemf_path = os.path.join(exports_dir, f"{slug}_synced_vertifins.3mf")
                with open(threemf_path, "wb") as fh:
                    fh.write(data)
            stl_b64 = payload.get("fins_stl_b64")
            if stl_b64:
                data = base64.b64decode(stl_b64)
                stl_path = os.path.join(exports_dir, f"{slug}_synced_fins.stl")
                with open(stl_path, "wb") as fh:
                    fh.write(data)

        part_added = False
        part_error = ""
        with self._lock:
            has_tools = self._has_tools
        if has_tools and stl_path and fin_count > 0:
            try:
                self._orca.host.tools.call(
                    "part_add",
                    {"type": "part", "path": stl_path, "object": 0},
                )
                part_added = True
            except Exception as exc:
                part_error = str(exc)

        msg = (
            f"Synced {fin_count} fin(s) ({tine_count} tines, ~{support_mass_g:.1f}g) for {model_name}"
        )
        if part_added:
            msg += " — attached in Prepare!"
        elif part_error:
            msg += f" — saved for Slice (part_add failed: {part_error})"
        else:
            msg += " — ready for Slice Plate!"

        try:
            self._orca.host.ui.push_notification(
                self._orca.host.ui.NotificationLevel.PrintInfoNotificationLevel,
                f"VertiFins Live Sync: {msg}",
            )
        except Exception:
            pass

        result = {
            "ok": True,
            "model_name": model_name,
            "fin_count": fin_count,
            "tine_count": tine_count,
            "support_mass_g": support_mass_g,
            "part_added": part_added,
            "threemf_path": threemf_path,
            "stl_path": stl_path,
            "message": msg,
        }
        self._emit("synced", {"synced": saved_meta, "result": result})
        return result


_BRIDGE_SINGLETON: SyncBridge | None = None
_BRIDGE_LOCK = threading.Lock()


def get_bridge(orca_mod) -> SyncBridge:
    global _BRIDGE_SINGLETON
    with _BRIDGE_LOCK:
        if _BRIDGE_SINGLETON is None:
            _BRIDGE_SINGLETON = SyncBridge(orca_mod)
        return _BRIDGE_SINGLETON
