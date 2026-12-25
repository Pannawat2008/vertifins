"""Self-contained dark studio HTML UIs for OrcaSlicer config tab, dock panel, and VertiFins top tab."""

from __future__ import annotations

import json

from .config_store import DEFAULT_CONFIG


_BASE_CSS = """
:root {
  color-scheme: dark;
  --bg: #11151c;
  --panel: #171d27;
  --card: #1d2532;
  --border: #2a3444;
  --text: #e6ecf5;
  --muted: #8b9bb4;
  --accent: #2dd4bf;
  --accent-dim: #14b8a6;
  --warn: #f59e0b;
  --danger: #f43f5e;
  --ok: #22c55e;
}
* { box-sizing: border-box; }
body {
  margin: 0;
  padding: 12px;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
  font-size: 12px;
  line-height: 1.4;
  background: var(--bg);
  color: var(--text);
}
body.page-mode {
  max-width: 1120px;
  margin: 0 auto;
  padding: 18px 22px;
}
.page-grid {
  display: block;
}
body.page-mode .page-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.1fr) minmax(340px, 0.9fr);
  gap: 14px;
  align-items: start;
}
@media (max-width: 820px) {
  body.page-mode .page-grid { grid-template-columns: 1fr; }
}
h1, h2, h3 { margin: 0 0 6px 0; font-weight: 600; }
h1 { font-size: 14px; display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
body.page-mode h1 { font-size: 18px; }
.badge {
  font-size: 10px;
  font-weight: 700;
  padding: 2px 7px;
  border-radius: 999px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.badge-accent { background: rgba(45, 212, 191, 0.16); color: var(--accent); border: 1px solid rgba(45, 212, 191, 0.35); }
.badge-ok { background: rgba(34, 197, 94, 0.16); color: #4ade80; border: 1px solid rgba(34, 197, 94, 0.35); }
.badge-muted { background: rgba(139, 155, 180, 0.14); color: var(--muted); border: 1px solid var(--border); }
.badge-low { background: rgba(34, 197, 94, 0.15); color: #4ade80; }
.badge-moderate { background: rgba(245, 158, 11, 0.16); color: #fbbf24; }
.badge-high { background: rgba(249, 115, 22, 0.2); color: #fb923c; }
.badge-critical { background: rgba(244, 63, 94, 0.2); color: #fb7185; }
.dot { width: 7px; height: 7px; border-radius: 50%; background: var(--muted); display: inline-block; }
.dot.on { background: var(--ok); box-shadow: 0 0 6px var(--ok); }
.section {
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 11px 12px;
  margin-bottom: 10px;
}
.section-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  margin-bottom: 8px;
}
.section-title {
  font-size: 11px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--muted);
  margin: 0;
}
.card {
  background: var(--card);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 8px 10px;
  margin-bottom: 8px;
}
.card:last-child { margin-bottom: 0; }
.card-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  margin-bottom: 5px;
  font-weight: 600;
}
.metrics {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 6px;
  margin: 6px 0;
}
.metric {
  background: rgba(17, 21, 28, 0.6);
  border: 1px solid rgba(42, 52, 68, 0.7);
  border-radius: 4px;
  padding: 4px 6px;
}
.metric .lbl { font-size: 10px; color: var(--muted); }
.metric .val { font-size: 12px; font-weight: 600; color: var(--text); }
.muted { color: var(--muted); font-size: 11px; }
.advice { font-size: 11px; color: #cbd5e1; margin-top: 4px; }
.warn { font-size: 11px; color: #fbbf24; margin-top: 3px; }
.grid2 { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
label.field { display: flex; flex-direction: column; gap: 3px; font-size: 11px; color: var(--muted); }
input[type="number"], select {
  width: 100%;
  background: var(--bg);
  color: var(--text);
  border: 1px solid var(--border);
  border-radius: 5px;
  padding: 5px 7px;
  font-size: 12px;
}
label.check {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 11px;
  color: var(--text);
  cursor: pointer;
}
.checks { display: flex; flex-direction: column; gap: 5px; margin-top: 8px; }
.btn-row { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin-top: 8px; }
button {
  appearance: none;
  border: 1px solid var(--border);
  background: var(--card);
  color: var(--text);
  border-radius: 6px;
  padding: 7px 9px;
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
}
button:hover:not(:disabled) { border-color: var(--accent); color: #fff; }
button:disabled { opacity: 0.45; cursor: not-allowed; }
button.primary {
  background: var(--accent-dim);
  border-color: var(--accent);
  color: #06221f;
}
button.primary:hover:not(:disabled) { background: var(--accent); color: #051b18; }
button.danger:hover:not(:disabled) { border-color: var(--danger); color: #fda4af; }
.full { width: 100%; margin-top: 6px; }
.status {
  font-size: 11px;
  padding: 6px 8px;
  border-radius: 5px;
  background: rgba(45, 212, 191, 0.1);
  border: 1px solid rgba(45, 212, 191, 0.25);
  color: #ccfbf1;
  word-break: break-word;
  margin-top: 7px;
}
.status.err {
  background: rgba(244, 63, 94, 0.12);
  border-color: rgba(244, 63, 94, 0.35);
  color: #fecdd3;
}
.path-box {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 10px;
  color: var(--muted);
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: 5px 6px;
  word-break: break-all;
  margin-top: 6px;
}
.synced-card {
  border-color: rgba(45, 212, 191, 0.45);
  background: rgba(20, 184, 166, 0.08);
}
"""

_FORM_HTML = """
<div class="grid2">
  <label class="field">Contact Mode
    <select id="cfg-contact_mode">
      <option value="continuous">Connected Line (Full Seam)</option>
      <option value="tines">Breakaway Tines (1-layer)</option>
    </select>
  </label>
  <label class="field">Material
    <select id="cfg-material">
      <option value="auto">Auto (from filament)</option>
      <option value="PLA">PLA (0.20 mm gap)</option>
      <option value="PETG">PETG (0.25 mm gap)</option>
      <option value="ASA">ASA / ABS (0.20 mm gap)</option>
    </select>
  </label>
  <label class="field">Fin Mode
    <select id="cfg-mode">
      <option value="auto">Auto (Sway, else Anchor)</option>
      <option value="sway">Sway Brace (±30°)</option>
      <option value="anchor">Anchor / Doorstop (≤45°)</option>
    </select>
  </label>
  <label class="field">Fin Thickness (mm, blank=auto)
    <input id="cfg-fin_thickness_mm" type="number" step="0.05" min="0.30" max="6.00" placeholder="auto">
  </label>
  <label class="field">Wall Lines (auto or 1/2/3/4/6/8)
    <select id="cfg-wall_lines">
      <option value="">Auto (from preset)</option>
      <option value="1">1 line (slim)</option>
      <option value="2">2 lines</option>
      <option value="3">3 lines</option>
      <option value="4">4 lines</option>
      <option value="6">6 lines</option>
      <option value="8">8 lines</option>
    </select>
  </label>
  <label class="field">Slice Kiss Mode
    <select id="cfg-kiss_mode">
      <option value="fused">Fuse Connected Line</option>
      <option value="flush_zero">Flush Zero (0 µm)</option>
      <option value="separate_wall">Separate Wall (5 µm)</option>
    </select>
  </label>
  <label class="field">Wall Overlap (mm)
    <input id="cfg-seam_overlap_mm" type="number" step="0.05" min="0.00" max="1.00">
  </label>
  <label class="field">Breakaway Gap (mm, blank=auto)
    <input id="cfg-breakaway_gap" type="number" step="0.05" min="0.00" max="0.80" placeholder="auto">
  </label>
  <label class="field">Tine Spacing (mm)
    <input id="cfg-tine_spacing" type="number" step="0.5" min="1" max="40">
  </label>
  <label class="field">Brace Depth (%)
    <input id="cfg-brace_depth_pct" type="number" step="1" min="5" max="200">
  </label>
  <label class="field">Grip From Z (mm)
    <input id="cfg-grip_from_z" type="number" step="1" min="0" max="500">
  </label>
  <label class="field">Cross-Rib Above (mm)
    <input id="cfg-cross_rib_above_mm" type="number" step="5" min="25" max="500">
  </label>
  <label class="field">Tine Contact Offset (mm)
    <input id="cfg-tine_contact_offset" type="number" step="0.02" min="-0.60" max="0.20">
  </label>
</div>
<div class="checks">
  <label class="check"><input id="cfg-use_synced_fins" type="checkbox"> Use synced custom Web Studio fins during Slice</label>
  <label class="check"><input id="cfg-tines_enabled" type="checkbox"> Enable breakaway tines (in Tines mode)</label>
  <label class="check"><input id="cfg-round_feet" type="checkbox"> Round bed foot corners</label>
  <label class="check"><input id="cfg-cross_ribs_enabled" type="checkbox"> Sheared outer cross-ribs on tall fins</label>
  <label class="check"><input id="cfg-uncapped_depth" type="checkbox"> Allow uncapped brace depth</label>
  <label class="check"><input id="cfg-only_when_risky" type="checkbox"> Only add fins on Moderate+ wobble risk</label>
  <label class="check"><input id="cfg-separate_tines_material" type="checkbox"> Separate tine object/material in 3MF</label>
  <label class="check"><input id="cfg-separate_objects_3mf" type="checkbox"> Export as separate objects in 3MF</label>
</div>
"""

_FORM_JS = """
const BOOL_KEYS = [
  "use_synced_fins", "tines_enabled", "round_feet", "cross_ribs_enabled", "uncapped_depth",
  "only_when_risky", "separate_tines_material", "separate_objects_3mf"
];
const NUM_KEYS = [
  "seam_overlap_mm", "tine_spacing", "grip_from_z", "brace_depth_pct", "cross_rib_above_mm", "tine_contact_offset"
];
const ALL_FIELD_IDS = [
  "cfg-contact_mode", "cfg-material", "cfg-mode", "cfg-kiss_mode",
  "cfg-fin_thickness_mm", "cfg-breakaway_gap", "cfg-wall_lines",
  ...NUM_KEYS.map((k) => "cfg-" + k),
  ...BOOL_KEYS.map((k) => "cfg-" + k),
];
function setFieldSafe(id, val) {
  const el = document.getElementById(id);
  if (!el || document.activeElement === el) return;
  el.value = val;
}
function setForm(cfg) {
  const c = Object.assign({}, DEFAULTS, cfg || {});
  setFieldSafe("cfg-contact_mode", c.contact_mode || "continuous");
  setFieldSafe("cfg-material", c.material || "auto");
  setFieldSafe("cfg-mode", c.mode || "auto");
  setFieldSafe("cfg-kiss_mode", c.kiss_mode || "fused");
  setFieldSafe("cfg-fin_thickness_mm", c.fin_thickness_mm == null ? "" : c.fin_thickness_mm);
  setFieldSafe("cfg-breakaway_gap", c.breakaway_gap == null ? "" : c.breakaway_gap);
  setFieldSafe("cfg-wall_lines", c.wall_lines == null ? "" : String(c.wall_lines));
  for (const k of NUM_KEYS) {
    setFieldSafe("cfg-" + k, c[k]);
  }
  for (const k of BOOL_KEYS) {
    const el = document.getElementById("cfg-" + k);
    if (el && document.activeElement !== el) el.checked = !!c[k];
  }
}
function readForm() {
  const thRaw = document.getElementById("cfg-fin_thickness_mm").value.trim();
  const gapRaw = document.getElementById("cfg-breakaway_gap").value.trim();
  const wlRaw = document.getElementById("cfg-wall_lines").value.trim();
  const thVal = thRaw === "" ? null : parseFloat(thRaw);
  const gapVal = gapRaw === "" ? null : parseFloat(gapRaw);
  const out = {
    contact_mode: document.getElementById("cfg-contact_mode").value,
    material: document.getElementById("cfg-material").value,
    mode: document.getElementById("cfg-mode").value,
    kiss_mode: document.getElementById("cfg-kiss_mode").value,
    fin_thickness_mm: thVal === null || !Number.isFinite(thVal) ? null : thVal,
    breakaway_gap: gapVal === null || !Number.isFinite(gapVal) ? null : gapVal,
    wall_lines: wlRaw === "" ? null : parseInt(wlRaw, 10),
  };
  for (const k of NUM_KEYS) {
    const v = parseFloat(document.getElementById("cfg-" + k).value);
    if (Number.isFinite(v)) out[k] = v;
  }
  for (const k of BOOL_KEYS) {
    out[k] = document.getElementById("cfg-" + k).checked;
  }
  return out;
}
"""


def build_config_ui_html() -> str:
    """Return sandboxed HTML configuration page using window.orca.getConfig/saveConfig."""
    defaults_json = json.dumps(DEFAULT_CONFIG)
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>VertiFins Settings</title>
<style>{_BASE_CSS}</style>
</head>
<body>
  <div class="section">
    <h1>VertiFins <span class="badge badge-accent">Config</span></h1>
    <div class="muted">Configure breakaway vertical-side fin defaults for OrcaSlicer. Preset overrides take priority over shared tab/panel settings.</div>
  </div>
  <div class="section">
    <div class="section-title" style="margin-bottom:8px">Parameters</div>
    {_FORM_HTML}
    <div class="btn-row">
      <button class="primary" id="btn-save">Save Config</button>
      <button id="btn-reset">Restore Defaults</button>
    </div>
    <div id="status" class="status" style="display:none"></div>
  </div>
<script>
const DEFAULTS = {defaults_json};
{_FORM_JS}
function showStatus(msg, isErr) {{
  const el = document.getElementById("status");
  el.textContent = msg;
  el.className = isErr ? "status err" : "status";
  el.style.display = "block";
}}
try {{
  const existing = window.orca && window.orca.getConfig ? window.orca.getConfig() : {{}};
  const parsed = typeof existing === "string" ? JSON.parse(existing || "{{}}") : existing;
  setForm(parsed);
}} catch (e) {{
  setForm(DEFAULTS);
  showStatus("Loaded defaults (" + e + ")", true);
}}
document.getElementById("btn-save").onclick = () => {{
  try {{
    const cfg = readForm();
    cfg._updated_at = Date.now() / 1000;
    const ok = window.orca.saveConfig(cfg);
    showStatus(ok === false ? "Save failed — check values." : "Saved VertiFins configuration.", ok === false);
  }} catch (e) {{
    showStatus("Save error: " + e, true);
  }}
}};
document.getElementById("btn-reset").onclick = () => setForm(DEFAULTS);
</script>
</body>
</html>"""


def build_dock_panel_html(is_page: bool = False) -> str:
    """Return self-contained UI HTML for both the top-level VertiFins tab and docked panel."""
    defaults_json = json.dumps(DEFAULT_CONFIG)
    body_cls = "page-mode" if is_page else "dock-mode"
    web_url = "https://pannawat2008.github.io/vertifins/"
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>VertiFins Studio</title>
<style>{_BASE_CSS}</style>
</head>
<body class="{body_cls}">
  <div class="section">
    <h1>
      VertiFins
      <span class="badge badge-accent" id="ver-badge">v0.3.0</span>
      <span class="badge badge-muted" id="bridge-pill"><span class="dot" id="bridge-dot"></span><span id="bridge-label">Bridge Offline</span></span>
    </h1>
    <div class="muted" id="mode-note">Loading live build-plate analysis…</div>
  </div>

  <div class="page-grid">
    <div>
      <div class="section">
        <div class="section-head">
          <div class="section-title">Live Web Studio Bridge</div>
        </div>
        <div class="muted">Connects <b>{web_url}</b> directly to this OrcaSlicer session over <code>127.0.0.1</code> for 1-click &amp; realtime two-way fin sync.</div>
        <div class="btn-row">
          <button class="primary" id="btn-bridge-toggle">Start Live Bridge</button>
          <button id="btn-copy-web-url">Copy Web Studio URL</button>
        </div>
      </div>

      <div class="section synced-card" id="synced-section" style="display:none">
        <div class="section-head">
          <div class="section-title" style="color:var(--accent)">Synced Custom Web Fins</div>
          <span class="badge badge-accent">Active</span>
        </div>
        <div id="synced-info" class="advice"></div>
        <div class="btn-row">
          <button id="btn-clear-synced" class="danger">Clear (Use Auto-Fins)</button>
          <button id="btn-analyze-top">Refresh Plate</button>
        </div>
      </div>

      <div class="section">
        <div class="section-head">
          <div class="section-title">Plate Objects (Realtime)</div>
          <button id="btn-analyze" style="padding:3px 8px;font-size:10px">Refresh</button>
        </div>
        <div id="objects-list"><div class="muted">No objects analyzed yet.</div></div>
      </div>
    </div>

    <div>
      <div class="section">
        <div class="section-head">
          <div class="section-title">Fin Parameters (Auto-Syncs)</div>
          <span class="muted" id="sync-indicator">Saved</span>
        </div>
        {_FORM_HTML}
        <button class="primary full" id="btn-sync-now" style="margin-top:10px">Sync Fins Now</button>
        <div class="btn-row">
          <button id="btn-export">Export 3MF + STL</button>
          <button id="btn-add-part" disabled>Add Fins (Nightly)</button>
        </div>
        <div class="btn-row">
          <button id="btn-copy-path">Copy Export Path</button>
          <button id="btn-open-dir">Open Exports Folder</button>
        </div>
        <div id="status" class="status" style="display:none"></div>
        <div id="export-path" class="path-box" style="display:none"></div>
      </div>
    </div>
  </div>

<script>
const DEFAULTS = {defaults_json};
const WEB_STUDIO_URL = "{web_url}";
{_FORM_JS}
let lastExportDir = "";
let lastExportPath = "";
let hasTools = false;
let bridgeRunning = false;
let autoSyncTimer = null;
let applyingRemote = false;

function riskClass(level) {{
  const l = String(level || "").toLowerCase();
  if (l === "critical") return "badge badge-critical";
  if (l === "high") return "badge badge-high";
  if (l === "moderate") return "badge badge-moderate";
  return "badge badge-low";
}}

function escapeHtml(s) {{
  return String(s == null ? "" : s)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}}

function showStatus(msg, isErr) {{
  const el = document.getElementById("status");
  if (!msg) {{ el.style.display = "none"; return; }}
  el.textContent = msg;
  el.className = isErr ? "status err" : "status";
  el.style.display = "block";
}}

function copyText(text, okMsg) {{
  if (navigator.clipboard && navigator.clipboard.writeText) {{
    navigator.clipboard.writeText(text).then(
      () => showStatus(okMsg),
      () => showStatus("Copy manually: " + text)
    );
  }} else {{
    showStatus("Copy manually: " + text);
  }}
}}

function renderState(msg) {{
  if (!msg) return;
  if (msg.version) {{
    document.getElementById("ver-badge").textContent = "v" + msg.version;
  }}
  if (msg.config) {{
    applyingRemote = true;
    setForm(msg.config);
    applyingRemote = false;
  }}
  bridgeRunning = !!msg.bridge_running;
  const pill = document.getElementById("bridge-pill");
  const dot = document.getElementById("bridge-dot");
  const lbl = document.getElementById("bridge-label");
  const toggleBtn = document.getElementById("btn-bridge-toggle");
  if (bridgeRunning) {{
    pill.className = "badge badge-ok";
    dot.className = "dot on";
    lbl.textContent = "127.0.0.1:" + (msg.bridge_port || 47123);
    toggleBtn.textContent = "Stop Bridge";
    toggleBtn.className = "danger";
  }} else {{
    pill.className = "badge badge-muted";
    dot.className = "dot";
    lbl.textContent = "Bridge Offline";
    toggleBtn.textContent = "Start Live Bridge";
    toggleBtn.className = "primary";
  }}

  const syncedSec = document.getElementById("synced-section");
  if (msg.synced) {{
    syncedSec.style.display = "block";
    const s = msg.synced;
    document.getElementById("synced-info").textContent =
      (s.model_name || "Model") + " — " + (s.fin_count || 0) + " fin(s), " +
      (s.tine_count || 0) + " tines (~" + Number(s.support_mass_g || 0).toFixed(1) + " g) ready for Slice Plate.";
  }} else {{
    syncedSec.style.display = "none";
  }}

  hasTools = !!msg.has_tools;
  const addBtn = document.getElementById("btn-add-part");
  addBtn.disabled = !hasTools;
  addBtn.textContent = hasTools ? "Add Fins (1-Click)" : "Add Fins (Nightly)";
  document.getElementById("mode-note").textContent = hasTools
    ? "Direct part_add available — Sync Fins Now attaches fins directly in Prepare."
    : "Parameter edits auto-sync to Slice Pipeline in real time. Enable 'VertiFins Auto-Fins (Slice)' under Process > Others > Slicing Pipeline Plugin.";

  const listEl = document.getElementById("objects-list");
  const items = msg.objects || [];
  if (!items.length) {{
    listEl.innerHTML = '<div class="muted">Place a printable model on the build plate to see live stability &amp; fin estimates.</div>';
  }} else {{
    listEl.innerHTML = items.map((o) => {{
      const s = o.summary || {{}};
      const warns = (s.warnings || []).map((w) => '<div class="warn">' + escapeHtml(w) + '</div>').join("");
      const files = [];
      if (o.threemf_path) files.push("3MF");
      if (o.stl_path) files.push("STL");
      const fileNote = files.length ? ' · Exported ' + files.join(" + ") : "";
      return '<div class="card">' +
        '<div class="card-head"><span>' + escapeHtml(o.name) + '</span>' +
        '<span class="' + riskClass(s.risk_level) + '">' + escapeHtml(s.risk_level || "Unknown") + '</span></div>' +
        '<div class="metrics">' +
          '<div class="metric"><div class="lbl">Height</div><div class="val">' + Number(s.height_mm || 0).toFixed(1) + ' mm</div></div>' +
          '<div class="metric"><div class="lbl">Bed Contact</div><div class="val">' + Number(s.bed_contact_area_mm2 || 0).toFixed(0) + ' mm²</div></div>' +
          '<div class="metric"><div class="lbl">Slenderness</div><div class="val">' + Number(s.slenderness_ratio || 0).toFixed(1) + '×</div></div>' +
          '<div class="metric"><div class="lbl">Fins</div><div class="val">' + (s.fin_count || 0) + '</div></div>' +
          '<div class="metric"><div class="lbl">' + (s.contact_mode === "continuous" ? "Thickness" : "Tines") + '</div><div class="val">' + (s.contact_mode === "continuous" ? Number(s.fin_thickness_mm || 0).toFixed(2) + ' mm' : (s.tine_count || 0)) + '</div></div>' +
          '<div class="metric"><div class="lbl">Mass</div><div class="val">' + Number(s.support_mass_g || 0).toFixed(1) + ' g</div></div>' +
        '</div>' +
        '<div class="advice">' + escapeHtml(s.advice || s.message || "") + escapeHtml(fileNote) + '</div>' +
        warns +
      '</div>';
    }}).join("");
  }}

  if (msg.export_dir) lastExportDir = msg.export_dir;
  if (msg.last_export_path) lastExportPath = msg.last_export_path;
  const pathEl = document.getElementById("export-path");
  if (lastExportPath || lastExportDir) {{
    pathEl.textContent = lastExportPath || lastExportDir;
    pathEl.style.display = "block";
  }}
  if (msg.status) showStatus(msg.status, !!msg.error);
  document.getElementById("sync-indicator").textContent = "Synced";
}}

function post(action, extra) {{
  if (window.orca && window.orca.postMessage) {{
    window.orca.postMessage(Object.assign({{ action: action }}, extra || {{}}));
  }}
}}

function scheduleAutoSync() {{
  if (applyingRemote) return;
  document.getElementById("sync-indicator").textContent = "Syncing…";
  if (autoSyncTimer) clearTimeout(autoSyncTimer);
  autoSyncTimer = setTimeout(() => {{
    post("auto_sync_config", {{ config: readForm() }});
  }}, 250);
}}

for (const id of ALL_FIELD_IDS) {{
  const el = document.getElementById(id);
  if (!el) continue;
  el.addEventListener("change", scheduleAutoSync);
  if (el.tagName === "INPUT" && el.type === "number") {{
    el.addEventListener("input", scheduleAutoSync);
  }}
}}

if (window.orca && window.orca.onMessage) {{
  window.orca.onMessage(renderState);
}}

document.getElementById("btn-bridge-toggle").onclick = () => post("toggle_bridge");
document.getElementById("btn-copy-web-url").onclick = () => copyText(WEB_STUDIO_URL, "Copied Web Studio URL.");
document.getElementById("btn-clear-synced").onclick = () => post("clear_synced");
document.getElementById("btn-analyze-top").onclick = () => post("analyze", {{ config: readForm() }});
document.getElementById("btn-analyze").onclick = () => post("analyze", {{ config: readForm() }});
document.getElementById("btn-sync-now").onclick = () => post("sync_now", {{ config: readForm() }});
document.getElementById("btn-export").onclick = () => post("export", {{ config: readForm() }});
document.getElementById("btn-add-part").onclick = () => post("add_part_tools", {{ config: readForm() }});
document.getElementById("btn-open-dir").onclick = () => post("open_exports_dir");
document.getElementById("btn-copy-path").onclick = () => {{
  const target = lastExportPath || lastExportDir;
  if (!target) {{ showStatus("No export path yet — click Sync Fins Now first.", true); return; }}
  copyText(target, "Copied export path to clipboard.");
}};

setForm(DEFAULTS);
window.addEventListener("load", () => post("ready"));
</script>
</body>
</html>"""
