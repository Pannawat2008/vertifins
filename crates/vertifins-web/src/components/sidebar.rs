use leptos::prelude::*;
use vertifins_core::config::{DerivedDimensions, MaterialPreset, WALL_LINES_OPTIONS};
use vertifins_core::fin_builder::FinMode;
use vertifins_core::io::{MaterialExportFormat, MaterialExportMode};
use vertifins_core::stability::RiskLevel;

use crate::state::{AppState, ToolMode};

#[component]
pub fn Sidebar(state: AppState) -> impl IntoView {
    let sec_stability = RwSignal::new(true);
    let sec_orient = RwSignal::new(true);
    let sec_fins = RwSignal::new(true);
    let sec_cal = RwSignal::new(true);
    let sec_export = RwSignal::new(true);

    let parse_f64 = |ev: leptos::ev::Event| event_target_value(&ev).parse::<f64>().ok();

    view! {
        <aside class="sidebar">
            // 1. Stability & Auto-Place
            <section class="panel">
                <div class="panel-head" on:click=move |_| sec_stability.update(|v| *v = !*v)>
                    <span>"Stability & Auto-Place"</span>
                    {move || {
                        state.stability.get().map(|s| {
                            let cls = match s.risk_level {
                                RiskLevel::Low => "badge badge-low",
                                RiskLevel::Moderate => "badge badge-moderate",
                                RiskLevel::High => "badge badge-high",
                                RiskLevel::Critical => "badge badge-critical",
                            };
                            view! { <span class=cls>{s.risk_level.label()}</span> }
                        })
                    }}
                </div>
                <Show when=move || sec_stability.get()>
                    <div class="panel-body">
                        {move || {
                            state.stability.get().map(|s| {
                                view! {
                                    <div class="stat-grid">
                                        <div class="stat-cell">
                                            <div class="stat-label">"Dimensions (mm)"</div>
                                            <div class="stat-value">
                                                {format!("{:.0} × {:.0} × {:.0}", s.size_mm[0], s.size_mm[1], s.size_mm[2])}
                                            </div>
                                        </div>
                                        <div class="stat-cell">
                                            <div class="stat-label">"Bed Contact"</div>
                                            <div class="stat-value">{format!("{:.0} mm²", s.bed_contact_area_mm2)}</div>
                                        </div>
                                        <div class="stat-cell">
                                            <div class="stat-label">"Slenderness"</div>
                                            <div class="stat-value">{format!("{:.1}×", s.slenderness_ratio)}</div>
                                        </div>
                                        <div class="stat-cell">
                                            <div class="stat-label">"Fins / Tines"</div>
                                            <div class="stat-value" id="stat-fins-tines">
                                                {format!("{} / {} (~{:.1}g)", s.fin_count, s.tine_count, s.support_mass_g)}
                                            </div>
                                        </div>
                                    </div>
                                    <div class=if s.out_of_bounds { "advice-note warn" } else { "advice-note" }>
                                        {s.advice}
                                    </div>
                                }
                            })
                        }}
                        <div class="row-grow">
                            <button
                                id="btn-auto-place"
                                class="btn btn-primary"
                                on:click=move |_| state.auto_place()
                            >
                                "Auto-Place Fins"
                            </button>
                            <button
                                id="btn-clear-fins"
                                class="btn"
                                disabled=move || state.fin_summaries.get().is_empty()
                                on:click=move |_| state.clear_fins()
                            >
                                "Clear All"
                            </button>
                        </div>
                    </div>
                </Show>
            </section>

            // 2. Selected Fin & Fin List
            <section class="panel">
                <div class="panel-head" on:click=move |_| sec_fins.update(|v| *v = !*v)>
                    <span>{move || format!("Placed Fins ({})", state.fin_summaries.get().len())}</span>
                    <span class="mono" style="font-size:10px;color:#5e6b7c;">
                        {move || if sec_fins.get() { "▾" } else { "▸" }}
                    </span>
                </div>
                <Show when=move || sec_fins.get()>
                    <div class="panel-body">
                        {move || {
                            let sel_id = state.selected_fin_id.get();
                            let list = state.fin_summaries.get();
                            sel_id.and_then(|id| list.into_iter().find(|f| f.id == id)).map(|fin| {
                                let id = fin.id;
                                let eff_depth = fin.overrides.depth_pct.unwrap_or(state.fin_config.get().brace_depth_pct);
                                let eff_spacing = fin.overrides.tine_spacing.unwrap_or(state.fin_config.get().tine_spacing);
                                let eff_grip = fin.overrides.grip_from_z.unwrap_or(state.fin_config.get().grip_from_z);
                                let max_depth = fin.mode.max_depth_pct();
                                view! {
                                    <div class="selected-box">
                                        <div class="row">
                                            <span class="mono" style="font-size:11px;font-weight:700;color:#facc15;">
                                                {format!("Fin #{id} · {}", fin.mode.label())}
                                            </span>
                                            <button
                                                id="btn-delete-selected"
                                                class="btn btn-sm btn-danger"
                                                on:click=move |_| state.delete_fin(id)
                                            >
                                                "Delete"
                                            </button>
                                        </div>

                                        <div class="row">
                                            <span class="row-label">"Mode"</span>
                                            <div class="seg-group" style="width:168px;">
                                                <button
                                                    class=if fin.mode == FinMode::Sway { "seg-btn active" } else { "seg-btn" }
                                                    on:click=move |_| state.update_fin_override(id, |_, m| *m = FinMode::Sway)
                                                >
                                                    "Sway"
                                                </button>
                                                <button
                                                    class=if fin.mode == FinMode::Anchor { "seg-btn active" } else { "seg-btn" }
                                                    on:click=move |_| state.update_fin_override(id, |_, m| *m = FinMode::Anchor)
                                                >
                                                    "Anchor"
                                                </button>
                                            </div>
                                        </div>

                                        <div class="slider-row">
                                            <span class="row-label">"Depth %"</span>
                                            <input
                                                id="override-depth"
                                                type="range"
                                                min="5"
                                                max=max_depth.to_string()
                                                step="1"
                                                prop:value=eff_depth.round().to_string()
                                                on:change=move |ev| {
                                                    if let Some(v) = parse_f64(ev) {
                                                        state.update_fin_override(id, |ov, _| ov.depth_pct = Some(v));
                                                    }
                                                }
                                            />
                                            <span class="slider-val">{format!("{eff_depth:.0}%")}</span>
                                        </div>

                                        <div class="slider-row">
                                            <span class="row-label">"Tine step"</span>
                                            <input
                                                type="range"
                                                min="2"
                                                max="20"
                                                step="0.5"
                                                prop:value=format!("{eff_spacing:.1}")
                                                on:change=move |ev| {
                                                    if let Some(v) = parse_f64(ev) {
                                                        state.update_fin_override(id, |ov, _| ov.tine_spacing = Some(v));
                                                    }
                                                }
                                            />
                                            <span class="slider-val">{format!("{eff_spacing:.1}mm")}</span>
                                        </div>

                                        <div class="slider-row">
                                            <span class="row-label">"Grip from"</span>
                                            <input
                                                type="range"
                                                min="0"
                                                max="150"
                                                step="2"
                                                prop:value=eff_grip.round().to_string()
                                                on:change=move |ev| {
                                                    if let Some(v) = parse_f64(ev) {
                                                        state.update_fin_override(id, |ov, _| ov.grip_from_z = Some(v));
                                                    }
                                                }
                                            />
                                            <span class="slider-val">{format!("{eff_grip:.0}mm")}</span>
                                        </div>

                                        <div class="muted-hint">
                                            {format!(
                                                "Height {:.1} mm · Base {:.1} mm · Th {:.2} mm · {} tines{}",
                                                fin.height,
                                                fin.depth,
                                                fin.thickness,
                                                fin.tine_count,
                                                if fin.cross_ribs > 0 { format!(" · {} cross-ribs", fin.cross_ribs) } else { String::new() }
                                            )}
                                        </div>
                                        {fin.warning.map(|w| view! { <div class="advice-note warn">{w}</div> })}
                                    </div>
                                }
                            })
                        }}

                        {move || {
                            let list = state.fin_summaries.get();
                            if list.is_empty() {
                                view! {
                                    <div class="muted-hint">
                                        "Click Auto-Place Fins or pick Place Sway / Anchor to add fins on any vertical or leaning face."
                                    </div>
                                }.into_any()
                            } else {
                                let sel = state.selected_fin_id.get();
                                view! {
                                    <div class="fin-list">
                                        {list.into_iter().map(|f| {
                                            let fid = f.id;
                                            let is_sel = sel == Some(fid);
                                            view! {
                                                <div
                                                    class=if is_sel { "fin-item selected" } else { "fin-item" }
                                                    on:click=move |_| state.select_fin(Some(fid))
                                                >
                                                    <div class="fin-item-meta">
                                                        <span class="fin-item-title">
                                                            {format!("#{fid} {} {}", if f.auto_placed { "Auto" } else { "Manual" }, if f.mode == FinMode::Anchor { "Anchor" } else { "Sway" })}
                                                        </span>
                                                        <span class="fin-item-sub">
                                                            {format!("H {:.0}mm · D {:.0}mm · {} tines", f.height, f.depth, f.tine_count)}
                                                        </span>
                                                    </div>
                                                    <button
                                                        class="btn btn-sm btn-danger"
                                                        on:click=move |ev: leptos::ev::MouseEvent| {
                                                            ev.stop_propagation();
                                                            state.delete_fin(fid);
                                                        }
                                                    >
                                                        "×"
                                                    </button>
                                                </div>
                                            }
                                        }).collect_view()}
                                    </div>
                                }.into_any()
                            }
                        }}
                    </div>
                </Show>
            </section>

            // 3. Orientation & Build Plate
            <section class="panel">
                <div class="panel-head" on:click=move |_| sec_orient.update(|v| *v = !*v)>
                    <span>"Orientation & Plate"</span>
                    <span class="mono" style="font-size:10px;color:#5e6b7c;">
                        {move || if sec_orient.get() { "▾" } else { "▸" }}
                    </span>
                </div>
                <Show when=move || sec_orient.get()>
                    <div class="panel-body">
                        <div class="row-grow">
                            <button
                                class="btn btn-sm"
                                on:click=move |_| state.set_tool_mode(ToolMode::LayFlat)
                            >
                                "Lay Flat on Face"
                            </button>
                            <button
                                class="btn btn-sm"
                                on:click=move |_| state.update_pose(|p| p.reset(), true)
                            >
                                "Reset Pose"
                            </button>
                        </div>

                        {[(0usize, "Rot X"), (1, "Rot Y"), (2, "Rot Z")].into_iter().map(|(axis, label)| {
                            view! {
                                <div class="row">
                                    <span class="row-label" style="width:42px;">{label}</span>
                                    <button
                                        class="btn btn-sm"
                                        on:click=move |_| state.update_pose(|p| p.rotate_axis_90(axis, -1.0), false)
                                    >
                                        "−90°"
                                    </button>
                                    <input
                                        class="input-num"
                                        type="number"
                                        step="5"
                                        prop:value=move || format!("{:.0}", state.pose.get().rot_deg[axis])
                                        on:change=move |ev| {
                                            if let Some(v) = parse_f64(ev) {
                                                state.update_pose(|p| p.rot_deg[axis] = v, false);
                                            }
                                        }
                                    />
                                    <button
                                        class="btn btn-sm"
                                        on:click=move |_| state.update_pose(|p| p.rotate_axis_90(axis, 1.0), false)
                                    >
                                        "+90°"
                                    </button>
                                </div>
                            }
                        }).collect_view()}

                        <div class="row">
                            <span class="row-label">"Build Plate"</span>
                            <select
                                class="select"
                                style="height:26px;font-size:11px;"
                                prop:value=move || format!("{:.0}", state.printer.get().bed_x)
                                on:change=move |ev| {
                                    if let Some(v) = parse_f64(ev) {
                                        state.update_printer(|p, _| { p.bed_x = v; p.bed_y = v; p.bed_z = v; });
                                    }
                                }
                            >
                                <option value="180">"180 × 180 × 180 mm (A1 mini)"</option>
                                <option value="220">"220 × 220 × 220 mm (Ender)"</option>
                                <option value="256">"256 × 256 × 256 mm (X1 / P1 / A1)"</option>
                                <option value="300">"300 × 300 × 300 mm (Large)"</option>
                            </select>
                        </div>
                    </div>
                </Show>
            </section>

            // 4. Printer & Fin Calibration
            <section class="panel">
                <div class="panel-head" on:click=move |_| sec_cal.update(|v| *v = !*v)>
                    <span>"Printer & Fin Calibration"</span>
                    <span class="mono" style="font-size:10px;color:#5e6b7c;">
                        {move || if sec_cal.get() { "▾" } else { "▸" }}
                    </span>
                </div>
                <Show when=move || sec_cal.get()>
                    <div class="panel-body">
                        <div class="row">
                            <span class="row-label">"Material"</span>
                            <div class="seg-group" style="width:170px;">
                                {MaterialPreset::all().into_iter().map(|m| {
                                    view! {
                                        <button
                                            class=move || if state.printer.get().material == m { "seg-btn active" } else { "seg-btn" }
                                            on:click=move |_| state.set_material(m)
                                        >
                                            {m.label()}
                                        </button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>

                        <div class="row">
                            <span class="row-label">"Nozzle (mm)"</span>
                            <select
                                class="select"
                                style="height:26px;font-family:var(--font-mono);font-size:11px;width:94px;"
                                prop:value=move || format!("{:.1}", state.printer.get().nozzle_mm)
                                on:change=move |ev| {
                                    if let Some(v) = parse_f64(ev) {
                                        state.update_printer(|p, _| p.nozzle_mm = v);
                                    }
                                }
                            >
                                <option value="0.2">"0.2 mm"</option>
                                <option value="0.4">"0.4 mm"</option>
                                <option value="0.6">"0.6 mm"</option>
                                <option value="0.8">"0.8 mm"</option>
                                <option value="1.0">"1.0 mm"</option>
                                <option value="1.2">"1.2 mm"</option>
                            </select>
                        </div>

                        <div class="row">
                            <span class="row-label">"Wall lines"</span>
                            <div class="seg-group" style="width:170px;">
                                {WALL_LINES_OPTIONS.into_iter().map(|wl| {
                                    view! {
                                        <button
                                            class=move || if state.printer.get().wall_lines == wl { "seg-btn active" } else { "seg-btn" }
                                            disabled=move || !DerivedDimensions::wall_lines_fit(wl, state.printer.get().nozzle_mm)
                                            on:click=move |_| state.update_printer(|p, _| p.wall_lines = wl)
                                        >
                                            {wl.to_string()}
                                        </button>
                                    }
                                }).collect_view()}
                            </div>
                        </div>

                        <div class="row-grow">
                            <div class="row">
                                <span class="row-label">"Layer"</span>
                                <input
                                    class="input-num"
                                    type="number"
                                    step="0.04"
                                    min="0.04"
                                    max="0.8"
                                    prop:value=move || format!("{:.2}", state.printer.get().layer_height)
                                    on:change=move |ev| {
                                        if let Some(v) = parse_f64(ev) {
                                            state.update_printer(|p, _| p.layer_height = v);
                                        }
                                    }
                                />
                            </div>
                            <div class="row">
                                <span class="row-label">"First"</span>
                                <input
                                    class="input-num"
                                    type="number"
                                    step="0.04"
                                    min="0.08"
                                    max="0.8"
                                    prop:value=move || format!("{:.2}", state.printer.get().first_layer_height)
                                    on:change=move |ev| {
                                        if let Some(v) = parse_f64(ev) {
                                            state.update_printer(|p, _| p.first_layer_height = v);
                                        }
                                    }
                                />
                            </div>
                        </div>

                        <div class="slider-row">
                            <span class="row-label">"Gap"</span>
                            <input
                                type="range"
                                min="0.10"
                                max="0.50"
                                step="0.01"
                                prop:value=move || format!("{:.2}", state.fin_config.get().breakaway_gap)
                                on:change=move |ev| {
                                    if let Some(v) = parse_f64(ev) {
                                        state.update_printer(|_, g| g.breakaway_gap = v);
                                    }
                                }
                            />
                            <span class="slider-val">{move || format!("{:.2}mm", state.fin_config.get().breakaway_gap)}</span>
                        </div>

                        <div class="slider-row">
                            <span class="row-label">"Brace depth"</span>
                            <input
                                type="range"
                                min="5"
                                max="50"
                                step="1"
                                prop:value=move || format!("{:.0}", state.fin_config.get().brace_depth_pct.min(50.0))
                                on:change=move |ev| {
                                    if let Some(v) = parse_f64(ev) {
                                        state.update_printer(|_, g| g.brace_depth_pct = v);
                                    }
                                }
                            />
                            <span class="slider-val">{move || format!("{:.0}%", state.fin_config.get().brace_depth_pct)}</span>
                        </div>

                        <div class="slider-row">
                            <span class="row-label">"Tine step"</span>
                            <input
                                type="range"
                                min="2"
                                max="20"
                                step="0.5"
                                prop:value=move || format!("{:.1}", state.fin_config.get().tine_spacing)
                                on:change=move |ev| {
                                    if let Some(v) = parse_f64(ev) {
                                        state.update_printer(|_, g| g.tine_spacing = v);
                                    }
                                }
                            />
                            <span class="slider-val">{move || format!("{:.1}mm", state.fin_config.get().tine_spacing)}</span>
                        </div>

                        <div class="slider-row">
                            <span class="row-label">"Grip from Z"</span>
                            <input
                                type="range"
                                min="0"
                                max="120"
                                step="2"
                                prop:value=move || format!("{:.0}", state.fin_config.get().grip_from_z)
                                on:change=move |ev| {
                                    if let Some(v) = parse_f64(ev) {
                                        state.update_printer(|_, g| g.grip_from_z = v);
                                    }
                                }
                            />
                            <span class="slider-val">{move || format!("{:.0}mm", state.fin_config.get().grip_from_z)}</span>
                        </div>

                        <label class="check-row">
                            <span>"Generate breakaway tines"</span>
                            <input
                                type="checkbox"
                                prop:checked=move || state.fin_config.get().tines_enabled
                                on:change=move |ev| state.update_printer(|_, g| g.tines_enabled = event_target_checked(&ev))
                            />
                        </label>
                        <label class="check-row">
                            <span>"Uncapped depth (> 60 mm)"</span>
                            <input
                                type="checkbox"
                                prop:checked=move || state.fin_config.get().uncapped_depth
                                on:change=move |ev| state.update_printer(|_, g| g.uncapped_depth = event_target_checked(&ev))
                            />
                        </label>
                        <label class="check-row">
                            <span>"Rounded support feet"</span>
                            <input
                                type="checkbox"
                                prop:checked=move || state.fin_config.get().round_feet
                                on:change=move |ev| state.update_printer(|_, g| g.round_feet = event_target_checked(&ev))
                            />
                        </label>
                        <label class="check-row">
                            <span>"Cross-ribs on tall fins (>100 mm)"</span>
                            <input
                                type="checkbox"
                                prop:checked=move || state.fin_config.get().cross_ribs_enabled
                                on:change=move |ev| state.update_printer(|_, g| g.cross_ribs_enabled = event_target_checked(&ev))
                            />
                        </label>
                    </div>
                </Show>
            </section>

            // 5. 3MF Export Options
            <section class="panel">
                <div class="panel-head" on:click=move |_| sec_export.update(|v| *v = !*v)>
                    <span>"3MF Export Settings"</span>
                    <span class="mono" style="font-size:10px;color:#5e6b7c;">
                        {move || if sec_export.get() { "▾" } else { "▸" }}
                    </span>
                </div>
                <Show when=move || sec_export.get()>
                    <div class="panel-body">
                        <label class="check-row">
                            <span>"Separate objects (cleaner break)"</span>
                            <input
                                type="checkbox"
                                prop:checked=move || state.export_opts.get().separate_objects
                                on:change=move |ev| state.export_opts.update(|o| o.separate_objects = event_target_checked(&ev))
                            />
                        </label>
                        <label class="check-row">
                            <span>"Separate tine material part"</span>
                            <input
                                type="checkbox"
                                prop:checked=move || state.export_opts.get().material_mode == MaterialExportMode::SeparateTines
                                on:change=move |ev| {
                                    let on = event_target_checked(&ev);
                                    state.export_opts.update(|o| {
                                        o.material_mode = if on {
                                            MaterialExportMode::SeparateTines
                                        } else {
                                            MaterialExportMode::Unified
                                        };
                                    });
                                }
                            />
                        </label>
                        <Show when=move || state.export_opts.get().material_mode == MaterialExportMode::SeparateTines>
                            <div class="row">
                                <span class="row-label">"Slicer schema"</span>
                                <select
                                    class="select"
                                    style="height:26px;font-size:11px;"
                                    prop:value=move || match state.export_opts.get().material_format {
                                        MaterialExportFormat::BambuOrcaPrusa3 => "bambu",
                                        MaterialExportFormat::PrusaSlicer2 => "prusa2",
                                    }
                                    on:change=move |ev| {
                                        let v = event_target_value(&ev);
                                        state.export_opts.update(|o| {
                                            o.material_format = if v == "prusa2" {
                                                MaterialExportFormat::PrusaSlicer2
                                            } else {
                                                MaterialExportFormat::BambuOrcaPrusa3
                                            };
                                        });
                                    }
                                >
                                    <option value="bambu">"Bambu / Orca / PrusaSlicer 3"</option>
                                    <option value="prusa2">"PrusaSlicer 2 (ranges)"</option>
                                </select>
                            </div>
                        </Show>
                        <label class="check-row">
                            <span>"Embed editable session JSON"</span>
                            <input
                                type="checkbox"
                                prop:checked=move || state.export_opts.get().embed_session
                                on:change=move |ev| state.export_opts.update(|o| o.embed_session = event_target_checked(&ev))
                            />
                        </label>
                        <div class="muted-hint">
                            "Pure millimeter geometry. Open in Bambu, Orca, or PrusaSlicer and slice with supports OFF."
                        </div>
                    </div>
                </Show>
            </section>
        </aside>
    }
}
