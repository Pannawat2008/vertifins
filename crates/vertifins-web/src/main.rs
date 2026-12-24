mod components;
mod state;
mod viewport_bridge;

use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::KeyboardEvent;

use crate::components::header::{read_file_into_state, Header};
use crate::components::sidebar::Sidebar;
use crate::components::viewport_hud::ViewportHud;
use crate::state::{AppState, ToolMode};

#[component]
fn App() -> impl IntoView {
    let state = AppState::new();
    let vp_ref = NodeRef::<leptos::html::Div>::new();
    let dragging = RwSignal::new(false);

    let vp_initialized = RwSignal::new(false);

    Effect::new(move |_| {
        if let Some(el) = vp_ref.get() {
            let html_el: &web_sys::HtmlElement = el.as_ref();
            let Some(win) = web_sys::window() else {
                return;
            };
            let vp = js_sys::Reflect::get(&win, &JsValue::from_str("VertiFinsViewport"))
                .unwrap_or(JsValue::UNDEFINED);
            if !vp.is_undefined() && !vp.is_null() {
                if !vp_initialized.get_untracked() {
                    vp_initialized.set(true);
                    state.init_viewport(html_el);
                }
            } else {
                let el_clone = html_el.clone();
                let cb = Closure::<dyn FnMut()>::new(move || {
                    if !vp_initialized.get_untracked() {
                        vp_initialized.set(true);
                        state.init_viewport(&el_clone);
                    }
                });
                let _ = win.add_event_listener_with_callback(
                    "vertifins-viewport-ready",
                    cb.as_ref().unchecked_ref(),
                );
                cb.forget();
            }
        }
    });

    // Global keyboard shortcuts (Undo/Redo, Delete, Esc, 1-4 tools).
    Effect::new(move |_| {
        let Some(win) = web_sys::window() else {
            return;
        };
        let cb = Closure::<dyn FnMut(KeyboardEvent)>::new(move |ev: KeyboardEvent| {
            let tag = ev
                .target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                .map(|e| e.tag_name().to_ascii_lowercase())
                .unwrap_or_default();
            if tag == "input" || tag == "select" || tag == "textarea" {
                return;
            }
            let key = ev.key();
            if (ev.ctrl_key() || ev.meta_key()) && key.eq_ignore_ascii_case("z") {
                ev.prevent_default();
                if ev.shift_key() {
                    state.redo();
                } else {
                    state.undo();
                }
                return;
            }
            match key.as_str() {
                "Delete" | "Backspace" => {
                    if state.selected_fin_id.get_untracked().is_some() {
                        ev.prevent_default();
                        state.delete_selected_fin();
                    }
                }
                "Escape" => state.set_tool_mode(ToolMode::Select),
                "1" => state.set_tool_mode(ToolMode::Select),
                "2" => state.set_tool_mode(ToolMode::PlaceSway),
                "3" => state.set_tool_mode(ToolMode::PlaceAnchor),
                "4" => state.set_tool_mode(ToolMode::LayFlat),
                _ => {}
            }
        });
        let _ = win.add_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref());
        cb.forget();
    });

    let on_dragover = move |ev: leptos::ev::DragEvent| {
        ev.prevent_default();
        state.warm_step();
        dragging.set(true);
    };
    let on_dragleave = move |ev: leptos::ev::DragEvent| {
        ev.prevent_default();
        dragging.set(false);
    };
    let on_drop = move |ev: leptos::ev::DragEvent| {
        ev.prevent_default();
        dragging.set(false);
        if let Some(dt) = ev.data_transfer() {
            if let Some(files) = dt.files() {
                if let Some(file) = files.get(0) {
                    read_file_into_state(file, state);
                }
            }
        }
    };

    view! {
        <div
            class="app-shell"
            on:dragover=on_dragover
            on:dragleave=on_dragleave
            on:drop=on_drop
        >
            <Header state=state />
            <main class="workspace">
                <div class="viewport-wrap">
                    <div node_ref=vp_ref id="viewport-canvas" class="viewport-canvas" />
                    <ViewportHud state=state />
                    <Show when=move || dragging.get()>
                        <div class="drop-overlay">"Drop STL, 3MF, OBJ, or STEP to load"</div>
                    </Show>
                    <Show when=move || state.importing_step.get()>
                        <div class="loading-pill" role="status">
                            <span class="spinner" aria-hidden="true" />
                            <span>"Tessellating STEP with OpenCASCADE..."</span>
                        </div>
                    </Show>
                </div>
                <Sidebar state=state />
            </main>

            {move || {
                state.pending_step.get().map(|pending| {
                    let count = pending.bodies.len();
                    let title = pending.filename.clone();
                    view! {
                        <div class="modal-backdrop">
                            <div class="modal-card" role="dialog" aria-label="Select STEP Body">
                                <div class="modal-head">
                                    <div>
                                        <div class="modal-title">{format!("STEP Assembly — {title}")}</div>
                                        <div class="modal-sub">
                                            {format!("{count} solid bodies found. Choose one body or import all merged.")}
                                        </div>
                                    </div>
                                    <button
                                        class="btn btn-sm"
                                        on:click=move |_| state.cancel_step_picker()
                                    >
                                        "×"
                                    </button>
                                </div>
                                <div class="step-body-list">
                                    {pending.bodies.into_iter().enumerate().map(|(idx, body)| {
                                        view! {
                                            <button
                                                class="step-body-item"
                                                on:click=move |_| state.select_step_body(Some(idx))
                                            >
                                                <span class="step-body-name">{body.name}</span>
                                                <span class="step-body-meta">
                                                    {format!(
                                                        "{:.1} × {:.1} × {:.1} mm · {} tris",
                                                        body.size_mm[0],
                                                        body.size_mm[1],
                                                        body.size_mm[2],
                                                        body.tris
                                                    )}
                                                </span>
                                            </button>
                                        }
                                    }).collect_view()}
                                </div>
                                <div class="modal-actions">
                                    <button
                                        class="btn"
                                        on:click=move |_| state.cancel_step_picker()
                                    >
                                        "Cancel"
                                    </button>
                                    <button
                                        class="btn btn-primary"
                                        on:click=move |_| state.select_step_body(None)
                                    >
                                        "Import All Merged"
                                    </button>
                                </div>
                            </div>
                        </div>
                    }
                })
            }}
        </div>
    }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}
