use std::cell::RefCell;

use leptos::prelude::*;
use vertifins_core::config::{FinContactMode, FinGlobalConfig, MaterialPreset, PrinterConfig};
use vertifins_core::fin_builder::{
    place_fin_at_face, rebuild_fin_placement, BuiltFin, FinMode, FinOverride, FinPlacement,
};
use vertifins_core::io::{
    export_binary_stl, export_threemf, import_model_bytes, is_step_bytes, is_step_filename,
    Export3mfOptions, MaterialExportFormat, MaterialExportMode,
};
use vertifins_core::mesh::{tris_to_flat_f32, Mesh, PosedMesh, TransformPose};
use vertifins_core::samples::sample_by_id;
use vertifins_core::session::{HistoryStack, VertiFinsSession, SESSION_VERSION};
use vertifins_core::stability::{analyze_stability, auto_place_fins, StabilityReport};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

use crate::viewport_bridge::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolMode {
    Select,
    PlaceSway,
    PlaceAnchor,
    LayFlat,
}

impl ToolMode {
    pub fn as_js_str(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::PlaceSway => "sway",
            Self::PlaceAnchor => "anchor",
            Self::LayFlat => "lay_flat",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FinSummary {
    pub id: u64,
    pub mode: FinMode,
    pub contact_mode: FinContactMode,
    pub auto_placed: bool,
    pub height: f64,
    pub depth: f64,
    pub thickness: f64,
    pub tine_count: usize,
    pub cross_ribs: usize,
    pub stilt_mm: f64,
    pub warning: Option<String>,
    pub overrides: FinOverride,
    pub full_height: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HoverInfo {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StepBodyCandidate {
    pub name: String,
    pub tris: usize,
    pub size_mm: [f64; 3],
    pub positions: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PendingStepImport {
    pub filename: String,
    pub bodies: Vec<StepBodyCandidate>,
}

#[derive(Default)]
struct EngineState {
    raw_mesh: Option<Mesh>,
    posed_mesh: Option<PosedMesh>,
    session: VertiFinsSession,
    built_fins: Vec<BuiltFin>,
    history: HistoryStack,
    viewport_ready: bool,
}

const ORCA_BRIDGE_URL: &str = "http://127.0.0.1:47123";

type PointCallback = Closure<dyn FnMut(f64, f64, f64, f64)>;
type FinCallback = Closure<dyn FnMut(f64)>;
type EmptyCallback = Closure<dyn FnMut()>;
type StrCallback = Closure<dyn FnMut(String)>;
type PullOkCallback = Closure<dyn FnMut(String, js_sys::Uint8Array, String)>;

thread_local! {
    static ENGINE: RefCell<EngineState> = RefCell::new(EngineState::default());
    static CALLBACKS: RefCell<Vec<PointCallback>> = const { RefCell::new(Vec::new()) };
    static FIN_CB: RefCell<Option<FinCallback>> = const { RefCell::new(None) };
    static EMPTY_CB: RefCell<Option<EmptyCallback>> = const { RefCell::new(None) };
    static ORCA_POLL_CB: RefCell<Option<StrCallback>> = const { RefCell::new(None) };
    static ORCA_DEBOUNCE_CB: RefCell<Option<EmptyCallback>> = const { RefCell::new(None) };
    static ORCA_SYNC_OK_CB: RefCell<Option<StrCallback>> = const { RefCell::new(None) };
    static ORCA_SYNC_ERR_CB: RefCell<Option<StrCallback>> = const { RefCell::new(None) };
    static ORCA_PULL_OK_CB: RefCell<Option<PullOkCallback>> = const { RefCell::new(None) };
    static ORCA_PULL_ERR_CB: RefCell<Option<StrCallback>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy)]
pub struct AppState {
    pub model_name: RwSignal<String>,
    pub active_sample: RwSignal<String>,
    pub pose: RwSignal<TransformPose>,
    pub printer: RwSignal<PrinterConfig>,
    pub fin_config: RwSignal<FinGlobalConfig>,
    pub export_opts: RwSignal<Export3mfOptions>,
    pub stability: RwSignal<Option<StabilityReport>>,
    pub fin_summaries: RwSignal<Vec<FinSummary>>,
    pub selected_fin_id: RwSignal<Option<u64>>,
    pub tool_mode: RwSignal<ToolMode>,
    pub full_height_manual: RwSignal<bool>,
    pub xray: RwSignal<bool>,
    pub wall_overlay: RwSignal<bool>,
    pub show_volume: RwSignal<bool>,
    pub clip_enabled: RwSignal<bool>,
    pub clip_layer: RwSignal<u32>,
    pub max_layers: RwSignal<u32>,
    pub hover_info: RwSignal<Option<HoverInfo>>,
    pub toast: RwSignal<Option<String>>,
    pub can_undo: RwSignal<bool>,
    pub can_redo: RwSignal<bool>,
    pub importing_step: RwSignal<bool>,
    pub pending_step: RwSignal<Option<PendingStepImport>>,
    pub orca_connected: RwSignal<bool>,
    pub orca_realtime: RwSignal<bool>,
    pub orca_syncing: RwSignal<bool>,
    pub orca_last_sync: RwSignal<Option<String>>,
    pub orca_active_model: RwSignal<Option<String>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            model_name: RwSignal::new(String::from("Tall Slender Blade")),
            active_sample: RwSignal::new(String::from("tall-blade")),
            pose: RwSignal::new(TransformPose::default()),
            printer: RwSignal::new(PrinterConfig::default()),
            fin_config: RwSignal::new(FinGlobalConfig::default()),
            export_opts: RwSignal::new(Export3mfOptions::default()),
            stability: RwSignal::new(None),
            fin_summaries: RwSignal::new(Vec::new()),
            selected_fin_id: RwSignal::new(None),
            tool_mode: RwSignal::new(ToolMode::Select),
            full_height_manual: RwSignal::new(false),
            xray: RwSignal::new(false),
            wall_overlay: RwSignal::new(false),
            show_volume: RwSignal::new(true),
            clip_enabled: RwSignal::new(false),
            clip_layer: RwSignal::new(1),
            max_layers: RwSignal::new(100),
            hover_info: RwSignal::new(None),
            toast: RwSignal::new(None),
            can_undo: RwSignal::new(false),
            can_redo: RwSignal::new(false),
            importing_step: RwSignal::new(false),
            pending_step: RwSignal::new(None),
            orca_connected: RwSignal::new(false),
            orca_realtime: RwSignal::new(false),
            orca_syncing: RwSignal::new(false),
            orca_last_sync: RwSignal::new(None),
            orca_active_model: RwSignal::new(None),
        }
    }

    pub fn notify(&self, msg: impl Into<String>) {
        self.toast.set(Some(msg.into()));
    }

    pub fn warm_step(&self) {
        if let Some(win) = web_sys::window() {
            let api = js_sys::Reflect::get(&win, &JsValue::from_str("VertiFinsStep"))
                .unwrap_or(JsValue::UNDEFINED);
            if !api.is_undefined() && !api.is_null() {
                step_warm();
            }
        }
    }

    pub fn init_viewport(&self, container: &web_sys::HtmlElement) {
        vp_mount(container);

        let st = *self;
        let on_hover = Closure::<dyn FnMut(f64, f64, f64, f64)>::new(move |fi, x, y, z| {
            st.handle_hover(fi as usize, [x, y, z]);
        });
        let st2 = *self;
        let on_click_model = Closure::<dyn FnMut(f64, f64, f64, f64)>::new(move |fi, x, y, z| {
            st2.handle_click_model(fi as usize, [x, y, z]);
        });
        let st3 = *self;
        let on_click_fin = Closure::<dyn FnMut(f64)>::new(move |fid| {
            st3.select_fin(Some(fid as u64));
        });
        let st4 = *self;
        let on_click_empty = Closure::<dyn FnMut()>::new(move || {
            st4.select_fin(None);
        });

        vp_set_callbacks(
            on_hover.as_ref(),
            on_click_model.as_ref(),
            on_click_fin.as_ref(),
            on_click_empty.as_ref(),
        );

        CALLBACKS.with(|c| {
            let mut v = c.borrow_mut();
            v.clear();
            v.push(on_hover);
            v.push(on_click_model);
        });
        FIN_CB.with(|c| *c.borrow_mut() = Some(on_click_fin));
        EMPTY_CB.with(|c| *c.borrow_mut() = Some(on_click_empty));

        ENGINE.with(|e| e.borrow_mut().viewport_ready = true);
        let p = self.printer.get_untracked();
        vp_set_build_volume(p.bed_x, p.bed_y, p.bed_z, self.show_volume.get_untracked());
        self.load_sample("tall-blade");
        self.start_orca_polling();
    }

    pub fn load_sample(&self, id: &str) {
        let Some(mesh) = sample_by_id(id) else {
            return;
        };
        self.active_sample.set(id.to_string());
        self.set_new_mesh(mesh, None);
    }

    pub fn import_bytes(&self, filename: &str, bytes: &[u8]) {
        if is_step_filename(filename) || is_step_bytes(bytes) {
            self.import_step_bytes(filename, bytes);
            return;
        }
        match import_model_bytes(filename, bytes) {
            Ok(imported) => {
                self.active_sample.set(String::new());
                let restored_msg = imported
                    .session
                    .as_ref()
                    .map(|s| format!("Restored editable session ({} fins)", s.placements.len()));
                self.set_new_mesh(imported.mesh, imported.session);
                if let Some(msg) = restored_msg {
                    self.notify(msg);
                } else {
                    self.notify(format!("Loaded {}", self.model_name.get_untracked()));
                }
            }
            Err(err) => {
                self.notify(format!("Import failed: {err}"));
            }
        }
    }

    fn import_step_bytes(&self, filename: &str, bytes: &[u8]) {
        let stem = filename
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(filename)
            .rsplit_once('.')
            .map_or(filename, |(s, _)| s)
            .to_string();
        self.importing_step.set(true);
        self.pending_step.set(None);
        self.notify("Tessellating STEP file with OpenCASCADE...");

        let st_ok = *self;
        let stem_ok = stem.clone();
        let on_ok = Closure::once_into_js(move |val: JsValue| {
            st_ok.importing_step.set(false);
            let arr = js_sys::Array::from(&val);
            let mut bodies = Vec::with_capacity(arr.length() as usize);
            for item in arr.iter() {
                let name = js_sys::Reflect::get(&item, &JsValue::from_str("name"))
                    .ok()
                    .and_then(|v| v.as_string())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| format!("Body {}", bodies.len() + 1));
                let tris = js_sys::Reflect::get(&item, &JsValue::from_str("tris"))
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as usize;
                let mut size_mm = [0.0; 3];
                if let Ok(sz) = js_sys::Reflect::get(&item, &JsValue::from_str("size")) {
                    let sarr = js_sys::Array::from(&sz);
                    for (i, slot) in size_mm.iter_mut().enumerate() {
                        *slot = sarr.get(i as u32).as_f64().unwrap_or(0.0);
                    }
                }
                let positions = js_sys::Reflect::get(&item, &JsValue::from_str("positions"))
                    .ok()
                    .map(|v| {
                        let f32arr = js_sys::Float32Array::new(&v);
                        let mut out = vec![0.0f32; f32arr.length() as usize];
                        f32arr.copy_to(&mut out);
                        out
                    })
                    .unwrap_or_default();
                if !positions.is_empty() {
                    bodies.push(StepBodyCandidate {
                        name,
                        tris,
                        size_mm,
                        positions,
                    });
                }
            }
            if bodies.is_empty() {
                st_ok.notify("STEP import failed: no solid geometry found");
            } else if bodies.len() == 1 {
                let body = &bodies[0];
                let label = if stem_ok.is_empty() {
                    body.name.clone()
                } else {
                    stem_ok
                };
                st_ok.load_tessellated_mesh(&label, &body.positions);
            } else {
                st_ok.pending_step.set(Some(PendingStepImport {
                    filename: stem_ok,
                    bodies,
                }));
            }
        });

        let st_err = *self;
        let on_err = Closure::once_into_js(move |val: JsValue| {
            st_err.importing_step.set(false);
            let msg = val
                .as_string()
                .unwrap_or_else(|| "Unknown CAD kernel error".into());
            st_err.notify(format!("STEP import failed: {msg}"));
        });

        let u8arr = js_sys::Uint8Array::from(bytes);
        step_read_callback(&u8arr, &on_ok, &on_err);
    }

    pub fn load_tessellated_mesh(&self, name: &str, positions: &[f32]) {
        match Mesh::from_flat_f32(name, positions) {
            Ok(mesh) => {
                let tri_count = mesh.triangles.len();
                self.active_sample.set(String::new());
                self.set_new_mesh(mesh, None);
                self.notify(format!("Loaded {name} from STEP ({tri_count} triangles)"));
            }
            Err(err) => self.notify(format!("STEP mesh error: {err}")),
        }
    }

    pub fn select_step_body(&self, index: Option<usize>) {
        let Some(pending) = self.pending_step.get_untracked() else {
            return;
        };
        self.pending_step.set(None);
        match index {
            Some(i) => {
                if let Some(body) = pending.bodies.get(i) {
                    let label = format!("{} — {}", pending.filename, body.name);
                    self.load_tessellated_mesh(&label, &body.positions);
                }
            }
            None => {
                let total_len: usize = pending.bodies.iter().map(|b| b.positions.len()).sum();
                let mut merged = Vec::with_capacity(total_len);
                for b in &pending.bodies {
                    merged.extend_from_slice(&b.positions);
                }
                self.load_tessellated_mesh(&pending.filename, &merged);
            }
        }
    }

    pub fn cancel_step_picker(&self) {
        self.pending_step.set(None);
    }

    fn set_new_mesh(&self, mesh: Mesh, restored_session: Option<VertiFinsSession>) {
        let name = mesh.name.clone();
        ENGINE.with(|e| {
            let mut st = e.borrow_mut();
            st.history.clear();
            let mut session = restored_session.unwrap_or_else(|| VertiFinsSession {
                version: SESSION_VERSION,
                model_name: name.clone(),
                pose: TransformPose::default(),
                printer: self.printer.get_untracked(),
                fin_config: self.fin_config.get_untracked(),
                placements: Vec::new(),
                next_fin_id: 1,
            });
            session.model_name = name.clone();
            let posed = PosedMesh::from_mesh(&mesh, &session.pose);
            st.raw_mesh = Some(mesh);
            st.posed_mesh = Some(posed);
            st.session = session;
            st.built_fins.clear();
        });
        self.selected_fin_id.set(None);
        self.hover_info.set(None);
        self.rebuild_all_fins(false);
        self.sync_model_to_viewport(true);
        self.sync_signals_from_engine();
    }

    fn push_undo_snapshot(&self) {
        ENGINE.with(|e| {
            let mut st = e.borrow_mut();
            let snap = st.session.clone();
            st.history.push(snap);
        });
    }

    pub fn undo(&self) {
        let changed = ENGINE.with(|e| {
            let mut st = e.borrow_mut();
            let cur = st.session.clone();
            if let Some(prev) = st.history.undo(cur) {
                st.session = prev;
                if let Some(ref raw) = st.raw_mesh {
                    st.posed_mesh = Some(PosedMesh::from_mesh(raw, &st.session.pose));
                }
                true
            } else {
                false
            }
        });
        if changed {
            self.rebuild_all_fins(false);
            self.sync_model_to_viewport(false);
            self.sync_signals_from_engine();
            self.notify("Undid last action");
        }
    }

    pub fn redo(&self) {
        let changed = ENGINE.with(|e| {
            let mut st = e.borrow_mut();
            let cur = st.session.clone();
            if let Some(next) = st.history.redo(cur) {
                st.session = next;
                if let Some(ref raw) = st.raw_mesh {
                    st.posed_mesh = Some(PosedMesh::from_mesh(raw, &st.session.pose));
                }
                true
            } else {
                false
            }
        });
        if changed {
            self.rebuild_all_fins(false);
            self.sync_model_to_viewport(false);
            self.sync_signals_from_engine();
            self.notify("Redid action");
        }
    }

    pub fn set_tool_mode(&self, mode: ToolMode) {
        self.tool_mode.set(mode);
        self.hover_info.set(None);
        vp_set_tool_mode(mode.as_js_str());
    }

    pub fn auto_place(&self) {
        self.push_undo_snapshot();
        let msg = ENGINE.with(|e| {
            let mut st = e.borrow_mut();
            let Some(ref posed) = st.posed_mesh else {
                return "Load a model first".to_string();
            };
            let mut next_id = st.session.next_fin_id;
            let res = auto_place_fins(
                posed,
                &st.session.printer,
                &st.session.fin_config,
                &mut next_id,
            );
            st.session.next_fin_id = next_id;
            st.session.placements = res.placements;
            st.built_fins = res.built;
            res.message
        });
        self.selected_fin_id.set(None);
        self.sync_fins_to_viewport();
        self.sync_signals_from_engine();
        self.notify(msg);
    }

    pub fn clear_fins(&self) {
        let has_any = ENGINE.with(|e| !e.borrow().session.placements.is_empty());
        if !has_any {
            return;
        }
        self.push_undo_snapshot();
        ENGINE.with(|e| {
            let mut st = e.borrow_mut();
            st.session.placements.clear();
            st.built_fins.clear();
        });
        self.selected_fin_id.set(None);
        self.sync_fins_to_viewport();
        self.sync_signals_from_engine();
        self.notify("Cleared all fins");
    }

    pub fn select_fin(&self, id: Option<u64>) {
        self.selected_fin_id.set(id);
        self.sync_fins_to_viewport();
    }

    pub fn delete_selected_fin(&self) {
        if let Some(id) = self.selected_fin_id.get_untracked() {
            self.delete_fin(id);
        }
    }

    pub fn delete_fin(&self, id: u64) {
        self.push_undo_snapshot();
        ENGINE.with(|e| {
            let mut st = e.borrow_mut();
            st.session.placements.retain(|p| p.id != id);
            st.built_fins.retain(|f| f.id != id);
        });
        if self.selected_fin_id.get_untracked() == Some(id) {
            self.selected_fin_id.set(None);
        }
        self.sync_fins_to_viewport();
        self.sync_signals_from_engine();
        self.notify(format!("Removed Fin #{id}"));
    }

    pub fn update_fin_override<F: FnOnce(&mut FinOverride, &mut FinMode)>(&self, id: u64, f: F) {
        self.push_undo_snapshot();
        self.apply_fin_override(id, f, true);
    }

    pub fn update_fin_override_live<F: FnOnce(&mut FinOverride, &mut FinMode)>(
        &self,
        id: u64,
        f: F,
    ) {
        self.apply_fin_override(id, f, false);
    }

    fn apply_fin_override<F: FnOnce(&mut FinOverride, &mut FinMode)>(
        &self,
        id: u64,
        f: F,
        notify_err: bool,
    ) {
        let err_msg = ENGINE.with(|e| {
            let mut st = e.borrow_mut();
            let idx = st.session.placements.iter().position(|p| p.id == id)?;
            let prev = st.session.placements[idx].clone();
            let placement = &mut st.session.placements[idx];
            f(&mut placement.overrides, &mut placement.mode);
            let other_fins: Vec<BuiltFin> = st
                .built_fins
                .iter()
                .filter(|b| b.id != id)
                .cloned()
                .collect();
            let posed = st.posed_mesh.as_ref()?;
            match rebuild_fin_placement(
                &st.session.placements[idx],
                posed,
                &st.session.printer,
                &st.session.fin_config,
                &other_fins,
            ) {
                Ok(built) => {
                    if let Some(b) = st.built_fins.iter_mut().find(|x| x.id == id) {
                        *b = built;
                    } else {
                        st.built_fins.push(built);
                    }
                    None
                }
                Err(refusal) => {
                    st.session.placements[idx] = prev;
                    Some(refusal.reason)
                }
            }
        });
        if notify_err {
            if let Some(msg) = err_msg {
                self.notify(format!("Override refused: {msg}"));
            }
        }
        self.sync_fins_to_viewport();
        self.sync_signals_from_engine();
    }

    pub fn update_pose<F: FnOnce(&mut TransformPose)>(&self, f: F, fit_camera: bool) {
        self.push_undo_snapshot();
        ENGINE.with(|e| {
            let mut st = e.borrow_mut();
            f(&mut st.session.pose);
            if let Some(ref raw) = st.raw_mesh {
                st.posed_mesh = Some(PosedMesh::from_mesh(raw, &st.session.pose));
            }
            // Orientation changes invalidate prior face-anchored placements cleanly.
            st.session.placements.clear();
            st.built_fins.clear();
        });
        self.selected_fin_id.set(None);
        self.sync_model_to_viewport(fit_camera);
        self.sync_fins_to_viewport();
        self.sync_signals_from_engine();
    }

    pub fn update_printer<F: FnOnce(&mut PrinterConfig, &mut FinGlobalConfig)>(&self, f: F) {
        self.push_undo_snapshot();
        self.apply_printer_change(f, true);
    }

    pub fn update_printer_live<F: FnOnce(&mut PrinterConfig, &mut FinGlobalConfig)>(&self, f: F) {
        self.apply_printer_change(f, false);
    }

    fn apply_printer_change<F: FnOnce(&mut PrinterConfig, &mut FinGlobalConfig)>(
        &self,
        f: F,
        notify_dropped: bool,
    ) {
        ENGINE.with(|e| {
            let mut st = e.borrow_mut();
            let sess = &mut st.session;
            f(&mut sess.printer, &mut sess.fin_config);
            let p = st.session.printer.sanitized();
            st.session.printer = p;
            st.session.fin_config = st.session.fin_config.sanitized();
        });
        let p = ENGINE.with(|e| e.borrow().session.printer.clone());
        vp_set_build_volume(p.bed_x, p.bed_y, p.bed_z, self.show_volume.get_untracked());
        self.export_opts.update(|o| {
            o.bed_x = p.bed_x;
            o.bed_y = p.bed_y;
        });
        self.rebuild_all_fins(notify_dropped);
        self.sync_signals_from_engine();
    }

    pub fn set_material(&self, mat: MaterialPreset) {
        self.update_printer(|p, g| p.apply_material(mat, g));
        self.notify(format!(
            "Material set to {} (gap {:.2} mm)",
            mat.label(),
            mat.default_gap()
        ));
    }

    pub fn set_xray(&self, enabled: bool) {
        self.xray.set(enabled);
        vp_set_xray(enabled);
    }

    pub fn set_wall_overlay(&self, enabled: bool) {
        self.wall_overlay.set(enabled);
        vp_set_wall_overlay(enabled);
    }

    pub fn set_show_volume(&self, visible: bool) {
        self.show_volume.set(visible);
        let p = self.printer.get_untracked();
        vp_set_build_volume(p.bed_x, p.bed_y, p.bed_z, visible);
    }

    pub fn set_clip(&self, enabled: bool, layer: u32) {
        let max_l = self.max_layers.get_untracked().max(1);
        let clamped = layer.clamp(1, max_l);
        self.clip_enabled.set(enabled);
        self.clip_layer.set(clamped);
        let z = self
            .printer
            .get_untracked()
            .layer_schedule()
            .layer_bounds(clamped)
            .1;
        vp_set_clip_plane(enabled, z + 0.015);
    }

    pub fn jump_to_tine_layer(&self) {
        let target_z = ENGINE.with(|e| {
            let st = e.borrow();
            st.built_fins
                .iter()
                .flat_map(|f| f.tine_z_levels.iter().copied())
                .find(|&z| z > 4.0)
                .or_else(|| {
                    st.built_fins
                        .iter()
                        .flat_map(|f| f.tine_z_levels.iter().copied())
                        .next()
                })
        });
        if let Some(z) = target_z {
            let sched = self.printer.get_untracked().layer_schedule();
            let (idx, _b, top) = sched.snap_z(z);
            self.set_clip(true, idx);
            vp_focus_z(top);
            self.notify(format!("Focused seam/tine layer #{idx} ({top:.2} mm)"));
        } else {
            self.notify("Place fins first to inspect contact layer");
        }
    }

    pub fn reset_camera(&self) {
        vp_fit_camera();
    }

    pub fn export_stl(&self) {
        let payload = ENGINE.with(|e| {
            let st = e.borrow();
            let posed = st.posed_mesh.as_ref()?;
            let mut sup = Vec::new();
            for f in &st.built_fins {
                sup.extend_from_slice(&f.body_tris);
                sup.extend_from_slice(&f.tine_tris);
            }
            let bytes = export_binary_stl(&st.session.model_name, &posed.triangles, &sup);
            let filename = format!("{}-vertifins.stl", slugify(&st.session.model_name));
            Some((filename, bytes))
        });
        if let Some((filename, bytes)) = payload {
            if trigger_download(&filename, &bytes, "model/stl") {
                self.notify(format!("Exported {filename}"));
            }
        }
    }

    pub fn export_3mf(&self) {
        let opts = self.export_opts.get_untracked();
        let res = ENGINE.with(|e| {
            let st = e.borrow();
            let Some(posed) = st.posed_mesh.as_ref() else {
                return Err("No model loaded".to_string());
            };
            let mut body = Vec::new();
            let mut tines = Vec::new();
            for f in &st.built_fins {
                body.extend_from_slice(&f.body_tris);
                tines.extend_from_slice(&f.tine_tris);
            }
            let bytes = export_threemf(
                &st.session.model_name,
                &posed.triangles,
                &body,
                &tines,
                &opts,
                if opts.embed_session {
                    Some(&st.session)
                } else {
                    None
                },
            )
            .map_err(|e| e.to_string())?;
            let filename = format!("{}-vertifins.3mf", slugify(&st.session.model_name));
            Ok((filename, bytes))
        });
        match res {
            Ok((filename, bytes)) => {
                if trigger_download(&filename, &bytes, "model/3mf") {
                    let mode_txt = match opts.material_mode {
                        MaterialExportMode::Unified => "unified supports",
                        MaterialExportMode::SeparateTines => match opts.material_format {
                            MaterialExportFormat::BambuOrcaPrusa3 => {
                                "separate tines (Bambu/Orca/Prusa3)"
                            }
                            MaterialExportFormat::PrusaSlicer2 => "separate tines (Prusa2)",
                        },
                    };
                    self.notify(format!("Exported {filename} ({mode_txt})"));
                }
            }
            Err(err) => self.notify(format!("3MF export failed: {err}")),
        }
    }

    pub fn start_orca_polling(&self) {
        if !orca_has_bridge() {
            return;
        }
        let st = *self;
        let on_status = Closure::<dyn FnMut(String)>::new(move |json_str: String| {
            if json_str.is_empty() {
                st.orca_connected.set(false);
                st.orca_active_model.set(None);
                return;
            }
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&json_str) {
                let connected = val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false)
                    && val.get("running").and_then(|v| v.as_bool()).unwrap_or(true);
                let active_name = val
                    .get("active_model")
                    .and_then(|m| m.get("name"))
                    .and_then(|n| n.as_str())
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                st.orca_connected.set(connected);
                st.orca_active_model.set(active_name);
            } else {
                st.orca_connected.set(false);
                st.orca_active_model.set(None);
            }
        });
        orca_start_polling(ORCA_BRIDGE_URL, 3500.0, on_status.as_ref());
        ORCA_POLL_CB.with(|c| *c.borrow_mut() = Some(on_status));
    }

    pub fn toggle_orca_realtime(&self) {
        let next = !self.orca_realtime.get_untracked();
        self.orca_realtime.set(next);
        if next {
            self.notify("Live OrcaSlicer sync enabled");
            self.sync_to_orca(false);
        } else {
            if orca_has_bridge() {
                orca_cancel_debounce();
            }
            self.notify("Live OrcaSlicer sync paused");
        }
    }

    pub fn pull_from_orca(&self) {
        if !orca_has_bridge() {
            self.notify("OrcaSlicer Live Bridge client unavailable");
            return;
        }
        let st = *self;
        let on_ok = Closure::<dyn FnMut(String, js_sys::Uint8Array, String)>::new(
            move |filename: String, bytes_js: js_sys::Uint8Array, size_hdr: String| {
                let mut bytes = vec![0u8; bytes_js.length() as usize];
                bytes_js.copy_to(&mut bytes);
                st.orca_connected.set(true);
                st.import_bytes(&filename, &bytes);
                if !size_hdr.is_empty() {
                    st.notify(format!("Pulled {filename} from OrcaSlicer ({size_hdr} mm)"));
                } else {
                    st.notify(format!("Pulled {filename} from OrcaSlicer"));
                }
            },
        );
        let st_err = *self;
        let on_err = Closure::<dyn FnMut(String)>::new(move |err: String| {
            st_err.notify(format!("Could not pull model from OrcaSlicer: {err}"));
        });
        orca_pull_plate_model(ORCA_BRIDGE_URL, on_ok.as_ref(), on_err.as_ref());
        ORCA_PULL_OK_CB.with(|c| *c.borrow_mut() = Some(on_ok));
        ORCA_PULL_ERR_CB.with(|c| *c.borrow_mut() = Some(on_err));
    }

    pub fn sync_to_orca(&self, quiet: bool) {
        if !orca_has_bridge() {
            if !quiet {
                self.notify("OrcaSlicer Live Bridge client unavailable");
            }
            return;
        }
        let opts = self.export_opts.get_untracked();
        let payload = ENGINE.with(|e| {
            let st = e.borrow();
            let posed = st.posed_mesh.as_ref()?;
            let mut body = Vec::new();
            let mut tines = Vec::new();
            let mut sup = Vec::new();
            for f in &st.built_fins {
                body.extend_from_slice(&f.body_tris);
                tines.extend_from_slice(&f.tine_tris);
                sup.extend_from_slice(&f.body_tris);
                sup.extend_from_slice(&f.tine_tris);
            }
            let fin_tris_f32 = tris_to_flat_f32(&sup);
            let stab = analyze_stability(posed, &st.session.printer, &st.built_fins);
            let fins_stl = if !sup.is_empty() && (!quiet || sup.len() <= 15_000) {
                export_binary_stl(&st.session.model_name, &[], &sup)
            } else {
                Vec::new()
            };
            let threemf = if !quiet {
                export_threemf(
                    &st.session.model_name,
                    &posed.triangles,
                    &body,
                    &tines,
                    &opts,
                    if opts.embed_session {
                        Some(&st.session)
                    } else {
                        None
                    },
                )
                .unwrap_or_default()
            } else {
                Vec::new()
            };
            let fc = &st.session.fin_config;
            let pr = &st.session.printer;
            let meta = serde_json::json!({
                "model_name": st.session.model_name,
                "model_size_mm": stab.size_mm,
                "fin_count": stab.fin_count,
                "tine_count": stab.tine_count,
                "support_mass_g": stab.support_mass_g,
                "force_match": false,
                "fin_config": {
                    "material": pr.material.label(),
                    "wall_lines": pr.wall_lines,
                    "contact_mode": fc.contact_mode.as_str(),
                    "fin_thickness_mm": if fc.fin_thickness_mm > 0.0 {
                        serde_json::json!(fc.fin_thickness_mm)
                    } else {
                        serde_json::Value::Null
                    },
                    "seam_overlap_mm": fc.seam_overlap_mm,
                    "kiss_mode": "fused",
                    "breakaway_gap": fc.breakaway_gap,
                    "tines_enabled": fc.tines_enabled,
                    "tine_spacing": fc.tine_spacing,
                    "grip_from_z": fc.grip_from_z,
                    "brace_depth_pct": fc.brace_depth_pct,
                    "uncapped_depth": fc.uncapped_depth,
                    "round_feet": fc.round_feet,
                    "cross_ribs_enabled": fc.cross_ribs_enabled,
                    "cross_rib_above_mm": fc.cross_rib_above_mm,
                    "tine_contact_offset": fc.tine_contact_offset,
                },
            });
            Some((
                meta.to_string(),
                fin_tris_f32,
                threemf,
                fins_stl,
                stab.fin_count,
            ))
        });

        let Some((meta_json, fin_tris, threemf, fins_stl, fin_count)) = payload else {
            if !quiet {
                self.notify("Load a model before syncing to OrcaSlicer");
            }
            return;
        };

        self.orca_syncing.set(true);
        let st_ok = *self;
        let on_ok = Closure::<dyn FnMut(String)>::new(move |resp_json: String| {
            st_ok.orca_syncing.set(false);
            st_ok.orca_connected.set(true);
            st_ok
                .orca_last_sync
                .set(Some(format!("{fin_count} fin(s)")));
            if !quiet {
                let msg = serde_json::from_str::<serde_json::Value>(&resp_json)
                    .ok()
                    .and_then(|v| {
                        v.get("message")
                            .and_then(|m| m.as_str())
                            .map(ToOwned::to_owned)
                    })
                    .unwrap_or_else(|| format!("Synced {fin_count} fin(s) to OrcaSlicer"));
                st_ok.notify(msg);
            }
        });
        let st_err = *self;
        let on_err = Closure::<dyn FnMut(String)>::new(move |err: String| {
            st_err.orca_syncing.set(false);
            st_err.orca_connected.set(false);
            if !quiet {
                st_err.notify(format!(
                    "OrcaSlicer Live Bridge offline — open VertiFins tab in OrcaSlicer and click Start Live Bridge ({err})"
                ));
            }
        });
        orca_push_sync(
            ORCA_BRIDGE_URL,
            &meta_json,
            &fin_tris,
            &threemf,
            &fins_stl,
            on_ok.as_ref(),
            on_err.as_ref(),
        );
        ORCA_SYNC_OK_CB.with(|c| *c.borrow_mut() = Some(on_ok));
        ORCA_SYNC_ERR_CB.with(|c| *c.borrow_mut() = Some(on_err));
    }

    fn handle_hover(&self, face_index: usize, pt: [f64; 3]) {
        let mode = match self.tool_mode.get_untracked() {
            ToolMode::PlaceSway => FinMode::Sway,
            ToolMode::PlaceAnchor => FinMode::Anchor,
            _ => {
                vp_clear_ghost();
                return;
            }
        };
        let full = self.full_height_manual.get_untracked();
        let outcome = ENGINE.with(|e| {
            let st = e.borrow();
            let posed = st.posed_mesh.as_ref()?;
            let id = st.session.next_fin_id;
            Some(place_fin_at_face(
                id,
                mode,
                posed,
                face_index,
                pt,
                full,
                &st.session.printer,
                &st.session.fin_config,
                &FinOverride::default(),
                &st.built_fins,
            ))
        });
        match outcome {
            Some(Ok(built)) => {
                let b_f32 = tris_to_flat_f32(&built.body_tris);
                let t_f32 = tris_to_flat_f32(&built.tine_tris);
                vp_set_ghost(&b_f32, &t_f32, true);
                let warn = built
                    .warning
                    .as_deref()
                    .map(|w| format!(" · {w}"))
                    .unwrap_or_default();
                self.hover_info.set(Some(HoverInfo {
                    ok: true,
                    message: format!(
                        "{}: {:.1} mm tall · {:.1} mm deep · {} tines{}",
                        mode.label(),
                        built.height,
                        built.depth,
                        built.tine_count,
                        warn
                    ),
                }));
            }
            Some(Err(refusal)) => {
                vp_clear_ghost();
                self.hover_info.set(Some(HoverInfo {
                    ok: false,
                    message: refusal.reason,
                }));
            }
            None => vp_clear_ghost(),
        }
    }

    fn handle_click_model(&self, face_index: usize, pt: [f64; 3]) {
        match self.tool_mode.get_untracked() {
            ToolMode::LayFlat => {
                let normal = ENGINE.with(|e| {
                    let st = e.borrow();
                    let posed = st.posed_mesh.as_ref()?;
                    posed.face_normals.get(face_index).copied()
                });
                if let Some(n) = normal {
                    self.update_pose(|p| p.lay_flat_on_posed_normal(n), true);
                    self.set_tool_mode(ToolMode::Select);
                    self.notify("Aligned clicked face flat onto build plate");
                }
            }
            ToolMode::PlaceSway | ToolMode::PlaceAnchor => {
                let mode = if self.tool_mode.get_untracked() == ToolMode::PlaceSway {
                    FinMode::Sway
                } else {
                    FinMode::Anchor
                };
                let full = self.full_height_manual.get_untracked();
                self.push_undo_snapshot();
                let res = ENGINE.with(|e| {
                    let mut st = e.borrow_mut();
                    let Some(ref posed) = st.posed_mesh else {
                        return Err("No model loaded".to_string());
                    };
                    let id = st.session.next_fin_id;
                    let built = place_fin_at_face(
                        id,
                        mode,
                        posed,
                        face_index,
                        pt,
                        full,
                        &st.session.printer,
                        &st.session.fin_config,
                        &FinOverride::default(),
                        &st.built_fins,
                    )
                    .map_err(|r| r.reason)?;
                    st.session.next_fin_id += 1;
                    st.session.placements.push(FinPlacement {
                        id,
                        mode,
                        auto_placed: false,
                        face_index,
                        click_point: pt,
                        full_height: full,
                        overrides: FinOverride::default(),
                    });
                    let summary = format!(
                        "Placed {} #{id} ({:.0} mm, {} tines)",
                        mode.label(),
                        built.height,
                        built.tine_count
                    );
                    st.built_fins.push(built);
                    Ok((id, summary))
                });
                match res {
                    Ok((id, msg)) => {
                        self.selected_fin_id.set(Some(id));
                        self.sync_fins_to_viewport();
                        self.sync_signals_from_engine();
                        self.notify(msg);
                    }
                    Err(err) => {
                        // Drop the unused undo snapshot.
                        ENGINE.with(|e| {
                            let mut st = e.borrow_mut();
                            let cur = st.session.clone();
                            let _ = st.history.undo(cur);
                        });
                        self.notify(err);
                    }
                }
            }
            ToolMode::Select => {}
        }
    }

    fn rebuild_all_fins(&self, notify_dropped: bool) {
        let dropped = ENGINE.with(|e| {
            let mut st = e.borrow_mut();
            let Some(ref posed) = st.posed_mesh else {
                return 0usize;
            };
            let placements = st.session.placements.clone();
            let mut rebuilt = Vec::new();
            let mut dropped = 0usize;
            for p in &placements {
                match rebuild_fin_placement(
                    p,
                    posed,
                    &st.session.printer,
                    &st.session.fin_config,
                    &rebuilt,
                ) {
                    Ok(fin) => rebuilt.push(fin),
                    Err(_) => dropped += 1,
                }
            }
            st.built_fins = rebuilt;
            dropped
        });
        self.sync_fins_to_viewport();
        if notify_dropped && dropped > 0 {
            self.notify(format!(
                "{dropped} fin(s) could not rebuild under new settings"
            ));
        }
    }

    fn sync_model_to_viewport(&self, fit_camera: bool) {
        ENGINE.with(|e| {
            let st = e.borrow();
            if !st.viewport_ready {
                return;
            }
            if let Some(ref posed) = st.posed_mesh {
                let pos = posed.flat_positions_f32();
                let col = posed.wall_overlay_colors_f32();
                vp_set_model_mesh(&pos, &col, self.wall_overlay.get_untracked(), fit_camera);
            }
        });
    }

    fn sync_fins_to_viewport(&self) {
        let sel = self.selected_fin_id.get_untracked();
        ENGINE.with(|e| {
            let st = e.borrow();
            if !st.viewport_ready {
                return;
            }
            vp_clear_fins();
            for fin in &st.built_fins {
                let b = tris_to_flat_f32(&fin.body_tris);
                let t = tris_to_flat_f32(&fin.tine_tris);
                vp_add_or_update_fin(fin.id, &b, &t, sel == Some(fin.id));
            }
        });
    }

    fn sync_signals_from_engine(&self) {
        let (name, pose, printer, fin_cfg, stability, summaries, max_l, can_u, can_r) = ENGINE
            .with(|e| {
                let st = e.borrow();
                let stab = st
                    .posed_mesh
                    .as_ref()
                    .map(|m| analyze_stability(m, &st.session.printer, &st.built_fins));
                let sched = st.session.printer.layer_schedule();
                let max_h = st.posed_mesh.as_ref().map_or(20.0, PosedMesh::height);
                let max_l = sched.layer_count_for_height(max_h).max(1);
                let summaries: Vec<FinSummary> = st
                    .built_fins
                    .iter()
                    .map(|f| {
                        let placement = st.session.placements.iter().find(|p| p.id == f.id);
                        FinSummary {
                            id: f.id,
                            mode: f.mode,
                            contact_mode: f.contact_mode,
                            auto_placed: f.auto_placed,
                            height: f.height,
                            depth: f.depth,
                            thickness: f.thickness,
                            tine_count: f.tine_count,
                            cross_ribs: f.cross_ribs,
                            stilt_mm: f.stilt_mm,
                            warning: f.warning.clone(),
                            overrides: placement.map(|p| p.overrides.clone()).unwrap_or_default(),
                            full_height: placement.is_none_or(|p| p.full_height),
                        }
                    })
                    .collect();
                (
                    st.session.model_name.clone(),
                    st.session.pose.clone(),
                    st.session.printer.clone(),
                    st.session.fin_config.clone(),
                    stab,
                    summaries,
                    max_l,
                    st.history.can_undo(),
                    st.history.can_redo(),
                )
            });
        self.model_name.set(name);
        self.pose.set(pose);
        self.printer.set(printer);
        self.fin_config.set(fin_cfg);
        self.stability.set(stability);
        self.fin_summaries.set(summaries);
        self.max_layers.set(max_l);
        if self.clip_layer.get_untracked() > max_l {
            self.clip_layer.set(max_l);
        }
        self.can_undo.set(can_u);
        self.can_redo.set(can_r);
        if self.orca_realtime.get_untracked() && orca_has_bridge() {
            let st = *self;
            let cb = Closure::<dyn FnMut()>::new(move || {
                st.sync_to_orca(true);
            });
            orca_schedule_debounce(300.0, cb.as_ref());
            ORCA_DEBOUNCE_CB.with(|c| *c.borrow_mut() = Some(cb));
        }
    }
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "model".into()
    } else {
        trimmed.to_string()
    }
}

fn trigger_download(filename: &str, bytes: &[u8], mime: &str) -> bool {
    let uint8 = js_sys::Uint8Array::from(bytes);
    let arr = js_sys::Array::new();
    arr.push(&uint8);
    let bag = BlobPropertyBag::new();
    bag.set_type(mime);
    let Ok(blob) = Blob::new_with_u8_array_sequence_and_options(&arr, &bag) else {
        return false;
    };
    let Ok(url) = Url::create_object_url_with_blob(&blob) else {
        return false;
    };
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        let _ = Url::revoke_object_url(&url);
        return false;
    };
    let Ok(el) = doc.create_element("a") else {
        let _ = Url::revoke_object_url(&url);
        return false;
    };
    let Ok(a) = el.dyn_into::<HtmlAnchorElement>() else {
        let _ = Url::revoke_object_url(&url);
        return false;
    };
    a.set_href(&url);
    a.set_download(filename);
    a.click();
    let _ = Url::revoke_object_url(&url);
    true
}
