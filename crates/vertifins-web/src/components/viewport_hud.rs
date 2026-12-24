use leptos::prelude::*;

use crate::state::{AppState, ToolMode};

#[component]
pub fn ViewportHud(state: AppState) -> impl IntoView {
    let on_layer_slider = move |ev: leptos::ev::Event| {
        if let Ok(v) = event_target_value(&ev).parse::<u32>() {
            state.set_clip(true, v);
        }
    };

    view! {
        <div class="hud-top">
            <div class="pill-bar" role="toolbar" aria-label="Placement Tools">
                <button
                    id="tool-select"
                    class=move || if state.tool_mode.get() == ToolMode::Select { "pill-btn active" } else { "pill-btn" }
                    on:click=move |_| state.set_tool_mode(ToolMode::Select)
                    title="Select/Orbit (1)"
                >
                    "Select"
                </button>
                <button
                    id="tool-sway"
                    class=move || if state.tool_mode.get() == ToolMode::PlaceSway { "pill-btn active" } else { "pill-btn" }
                    on:click=move |_| state.set_tool_mode(ToolMode::PlaceSway)
                    title="Place Sway Brace on upright walls ±30° (2)"
                >
                    "Place Sway"
                </button>
                <button
                    id="tool-anchor"
                    class=move || if state.tool_mode.get() == ToolMode::PlaceAnchor { "pill-btn active-amber" } else { "pill-btn" }
                    on:click=move |_| state.set_tool_mode(ToolMode::PlaceAnchor)
                    title="Place Anchor or Short Doorstop on upright walls or leaning backs ≤45° (3)"
                >
                    "Anchor / Doorstop"
                </button>
                <button
                    id="tool-lay-flat"
                    class=move || if state.tool_mode.get() == ToolMode::LayFlat { "pill-btn active" } else { "pill-btn" }
                    on:click=move |_| state.set_tool_mode(ToolMode::LayFlat)
                    title="Click a model face to lay it flat on z=0 (4)"
                >
                    "Lay Flat"
                </button>

                {move || {
                    let m = state.tool_mode.get();
                    (m == ToolMode::PlaceSway || m == ToolMode::PlaceAnchor).then(|| {
                        view! {
                            <label class="check-row" style="padding:0 6px 0 8px;font-size:11px;border-left:1px solid #2a3441;">
                                <input
                                    type="checkbox"
                                    prop:checked=move || state.full_height_manual.get()
                                    on:change=move |ev| state.full_height_manual.set(event_target_checked(&ev))
                                />
                                "Full H"
                            </label>
                        }
                    })
                }}
            </div>

            <div class="pill-bar" role="toolbar" aria-label="View Options">
                <button
                    id="toggle-xray"
                    class=move || if state.xray.get() { "pill-btn active" } else { "pill-btn" }
                    on:click=move |_| state.set_xray(!state.xray.get_untracked())
                >
                    "X-Ray"
                </button>
                <button
                    id="toggle-wall-map"
                    class=move || if state.wall_overlay.get() { "pill-btn active" } else { "pill-btn" }
                    on:click=move |_| state.set_wall_overlay(!state.wall_overlay.get_untracked())
                    title="Tint upright sway walls (teal) and leaning anchor backs (indigo)"
                >
                    "Wall Map"
                </button>
                <button
                    id="toggle-volume"
                    class=move || if state.show_volume.get() { "pill-btn active" } else { "pill-btn" }
                    on:click=move |_| state.set_show_volume(!state.show_volume.get_untracked())
                >
                    "Build Box"
                </button>
            </div>
        </div>

        {move || {
            state.hover_info.get().map(|info| {
                let cls = if info.ok { "hover-banner ok" } else { "hover-banner bad" };
                view! { <div class=cls>{info.message}</div> }
            })
        }}

        {move || {
            state.toast.get().map(|msg| {
                view! {
                    <div class="toast" role="status">
                        {msg}
                    </div>
                }
            })
        }}

        <div class="legend-chip">
            <span><i class="dot" style="background:#14b8a6;"></i>"Fin Body"</span>
            <span><i class="dot" style="background:#f59e0b;"></i>"1-Layer Tines"</span>
            <span><i class="dot" style="background:#facc15;"></i>"Selected"</span>
        </div>

        <div class="hud-bottom">
            <div class="clip-bar">
                <button
                    id="btn-clip-toggle"
                    class=move || if state.clip_enabled.get() { "btn btn-sm btn-primary" } else { "btn btn-sm" }
                    on:click=move |_| {
                        let next = !state.clip_enabled.get_untracked();
                        state.set_clip(next, state.clip_layer.get_untracked());
                    }
                >
                    {move || if state.clip_enabled.get() { "Z-Clip ON" } else { "Z-Layer Clip" }}
                </button>

                <button
                    class="btn btn-sm"
                    title="Previous layer"
                    on:click=move |_| {
                        let cur = state.clip_layer.get_untracked();
                        state.set_clip(true, cur.saturating_sub(1).max(1));
                    }
                >
                    "−1"
                </button>

                <input
                    id="clip-slider"
                    class="clip-slider"
                    type="range"
                    min="1"
                    max=move || state.max_layers.get().max(1).to_string()
                    prop:value=move || state.clip_layer.get().to_string()
                    on:input=on_layer_slider
                />

                <button
                    class="btn btn-sm"
                    title="Next layer"
                    on:click=move |_| {
                        let cur = state.clip_layer.get_untracked();
                        state.set_clip(true, cur + 1);
                    }
                >
                    "+1"
                </button>

                <span class="clip-readout" id="clip-readout">
                    {move || {
                        let layer = state.clip_layer.get();
                        let max_l = state.max_layers.get();
                        let z = state.printer.get().layer_schedule().layer_bounds(layer).1;
                        format!("L{layer}/{max_l} · {z:.2} mm")
                    }}
                </span>

                <button
                    id="btn-jump-tine"
                    class="btn btn-sm btn-amber"
                    on:click=move |_| state.jump_to_tine_layer()
                >
                    "Jump to Tine"
                </button>
            </div>
        </div>
    }
}
