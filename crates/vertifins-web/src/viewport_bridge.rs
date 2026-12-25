use js_sys::{Float32Array, Uint8Array};
use wasm_bindgen::prelude::*;
use web_sys::HtmlElement;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = mount)]
    pub fn vp_mount(container: &HtmlElement);

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = setCallbacks)]
    pub fn vp_set_callbacks(
        on_hover: &JsValue,
        on_click_model: &JsValue,
        on_click_fin: &JsValue,
        on_click_empty: &JsValue,
    );

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = setToolMode)]
    pub fn vp_set_tool_mode(mode: &str);

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = setBuildVolume)]
    pub fn vp_set_build_volume(bx: f64, by: f64, bz: f64, visible: bool);

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = setModelMesh)]
    fn vp_set_model_mesh_raw(
        positions: &Float32Array,
        wall_colors: &Float32Array,
        use_wall_overlay: bool,
        should_fit: bool,
    );

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = setWallOverlay)]
    pub fn vp_set_wall_overlay(enabled: bool);

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = setXray)]
    pub fn vp_set_xray(enabled: bool);

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = clearFins)]
    pub fn vp_clear_fins();

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = addOrUpdateFin)]
    fn vp_add_or_update_fin_raw(
        id: f64,
        body_pos: &Float32Array,
        tine_pos: &Float32Array,
        selected: bool,
    );

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = setGhost)]
    fn vp_set_ghost_raw(body_pos: &Float32Array, tine_pos: &Float32Array, valid: bool);

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = clearGhost)]
    pub fn vp_clear_ghost();

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = setClipPlane)]
    pub fn vp_set_clip_plane(enabled: bool, z_mm: f64);

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = fitCamera)]
    pub fn vp_fit_camera();

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsViewport"], js_name = focusZ)]
    pub fn vp_focus_z(z_mm: f64);

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsStep"], js_name = warmStep)]
    pub fn step_warm();

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsStep"], js_name = readStepCallback)]
    pub fn step_read_callback(bytes: &Uint8Array, on_ok: &JsValue, on_err: &JsValue);

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsOrcaSync"], js_name = pushSync)]
    fn orca_push_sync_raw(
        base_url: &str,
        meta_json: &str,
        fin_tris: &Float32Array,
        threemf_bytes: &Uint8Array,
        fins_stl_bytes: &Uint8Array,
        on_ok: &JsValue,
        on_err: &JsValue,
    );

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsOrcaSync"], js_name = pullPlateModel)]
    pub fn orca_pull_plate_model(base_url: &str, on_ok: &JsValue, on_err: &JsValue);

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsOrcaSync"], js_name = scheduleDebounce)]
    pub fn orca_schedule_debounce(delay_ms: f64, cb: &JsValue);

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsOrcaSync"], js_name = cancelDebounce)]
    pub fn orca_cancel_debounce();

    #[wasm_bindgen(js_namespace = ["window", "VertiFinsOrcaSync"], js_name = startPolling)]
    pub fn orca_start_polling(base_url: &str, interval_ms: f64, on_status: &JsValue);
}

pub fn orca_has_bridge() -> bool {
    let Some(win) = web_sys::window() else {
        return false;
    };
    let api = js_sys::Reflect::get(&win, &JsValue::from_str("VertiFinsOrcaSync"))
        .unwrap_or(JsValue::UNDEFINED);
    !api.is_undefined() && !api.is_null()
}

pub fn orca_push_sync(
    base_url: &str,
    meta_json: &str,
    fin_tris: &[f32],
    threemf_bytes: &[u8],
    fins_stl_bytes: &[u8],
    on_ok: &JsValue,
    on_err: &JsValue,
) {
    let f = Float32Array::from(fin_tris);
    let m = Uint8Array::from(threemf_bytes);
    let s = Uint8Array::from(fins_stl_bytes);
    orca_push_sync_raw(base_url, meta_json, &f, &m, &s, on_ok, on_err);
}

pub fn vp_set_model_mesh(
    positions: &[f32],
    wall_colors: &[f32],
    use_wall_overlay: bool,
    should_fit: bool,
) {
    let pos_arr = Float32Array::from(positions);
    let col_arr = Float32Array::from(wall_colors);
    vp_set_model_mesh_raw(&pos_arr, &col_arr, use_wall_overlay, should_fit);
}

pub fn vp_add_or_update_fin(id: u64, body_pos: &[f32], tine_pos: &[f32], selected: bool) {
    let b = Float32Array::from(body_pos);
    let t = Float32Array::from(tine_pos);
    vp_add_or_update_fin_raw(id as f64, &b, &t, selected);
}

pub fn vp_set_ghost(body_pos: &[f32], tine_pos: &[f32], valid: bool) {
    let b = Float32Array::from(body_pos);
    let t = Float32Array::from(tine_pos);
    vp_set_ghost_raw(&b, &t, valid);
}
