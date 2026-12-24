use leptos::prelude::*;
use vertifins_core::samples::sample_catalog;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{FileReader, HtmlInputElement};

use crate::state::AppState;

pub fn read_file_into_state(file: web_sys::File, state: AppState) {
    let name = file.name();
    let Ok(reader) = FileReader::new() else {
        return;
    };
    let reader_clone = reader.clone();
    let onload = Closure::<dyn FnMut()>::new(move || {
        if let Ok(result) = reader_clone.result() {
            let buf = js_sys::Uint8Array::new(&result);
            let mut bytes = vec![0u8; buf.length() as usize];
            buf.copy_to(&mut bytes);
            state.import_bytes(&name, &bytes);
        }
    });
    reader.set_onload(Some(onload.as_ref().unchecked_ref()));
    onload.forget();
    let _ = reader.read_as_array_buffer(&file);
}

#[component]
pub fn Header(state: AppState) -> impl IntoView {
    let file_input_ref = NodeRef::<leptos::html::Input>::new();

    let on_import_click = move |_| {
        state.warm_step();
        if let Some(input) = file_input_ref.get() {
            input.click();
        }
    };

    let on_file_change = move |ev: leptos::ev::Event| {
        let Some(input) = ev
            .target()
            .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
        else {
            return;
        };
        if let Some(files) = input.files() {
            if let Some(file) = files.get(0) {
                read_file_into_state(file, state);
            }
        }
        input.set_value("");
    };

    let on_sample_change = move |ev: leptos::ev::Event| {
        let val = event_target_value(&ev);
        if !val.is_empty() {
            state.load_sample(&val);
        }
    };

    view! {
        <header class="app-header">
            <div class="header-group">
                <div class="brand">
                    <div class="brand-mark" aria-hidden="true">
                        <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
                            <path d="M3 14H13V12.2H9.5L4.8 2H3V14Z" fill="#14b8a6" />
                            <rect x="2" y="5" width="3.5" height="0.9" fill="#f59e0b" />
                            <rect x="2" y="8.2" width="3.5" height="0.9" fill="#f59e0b" />
                            <rect x="2" y="11" width="3.5" height="0.9" fill="#f59e0b" />
                        </svg>
                    </div>
                    <span class="brand-title">"VertiFins"</span>
                    <span class="brand-tag">"Rust WASM"</span>
                </div>

                <div class="header-divider" />

                <input
                    node_ref=file_input_ref
                    class="hidden-input"
                    type="file"
                    accept=".stl,.3mf,.obj,.step,.stp"
                    on:change=on_file_change
                />
                <button class="btn" id="btn-import" on:click=on_import_click title="Import STL, 3MF, OBJ, or STEP">
                    "Import Model"
                </button>

                <select
                    class="select"
                    id="sample-select"
                    aria-label="Demo Model"
                    prop:value=move || state.active_sample.get()
                    on:change=on_sample_change
                >
                    <option value="">"— Demo Models —"</option>
                    {sample_catalog()
                        .iter()
                        .map(|s| {
                            view! { <option value=s.id>{s.label}</option> }
                        })
                        .collect_view()}
                </select>
            </div>

            <div class="header-group">
                <button
                    class="btn btn-icon"
                    id="btn-undo"
                    title="Undo (Ctrl+Z)"
                    disabled=move || !state.can_undo.get()
                    on:click=move |_| state.undo()
                >
                    "↶"
                </button>
                <button
                    class="btn btn-icon"
                    id="btn-redo"
                    title="Redo (Ctrl+Shift+Z)"
                    disabled=move || !state.can_redo.get()
                    on:click=move |_| state.redo()
                >
                    "↷"
                </button>
                <button
                    class="btn"
                    id="btn-reset-cam"
                    title="Fit model in viewport"
                    on:click=move |_| state.reset_camera()
                >
                    "Reset View"
                </button>

                <div class="header-divider" />

                <button
                    class="btn"
                    id="btn-export-stl"
                    on:click=move |_| state.export_stl()
                >
                    "Export STL"
                </button>
                <button
                    class="btn btn-primary"
                    id="btn-export-3mf"
                    on:click=move |_| state.export_3mf()
                >
                    "Export 3MF"
                </button>
            </div>
        </header>
    }
}
