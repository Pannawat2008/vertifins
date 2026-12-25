use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use serde::{Deserialize, Serialize};
use vertifins_core::clash::fins_clash;
use vertifins_core::config::{
    DerivedDimensions, FinContactMode, FinGlobalConfig, MaterialPreset, PrinterConfig,
    WALL_LINES_OPTIONS,
};
use vertifins_core::fin_builder::{
    build_vertical_fin, BuiltFin, FinMode, FinOverride, FinPlacement, ANCHOR_MIN_RIB_H,
};
use vertifins_core::io::{
    export_binary_stl, export_threemf, Export3mfOptions, MaterialExportFormat, MaterialExportMode,
};
use vertifins_core::mesh::{shift_tris, Mesh, PosedMesh, TransformPose, Tri};
use vertifins_core::patch::{
    face_takes_mode, find_wall_patches, WallPatch, AUTO_MIN_FACE_H, AUTO_MIN_TOP_FRAC,
};
use vertifins_core::session::{VertiFinsSession, SESSION_VERSION};
use vertifins_core::slice2d::{slice_aabb_at_z, slice_tris_at_zs};
use vertifins_core::stability::{
    analyze_stability, auto_place_fins, AutoPlaceResult, RiskLevel, AUTO_END_INSET_MM,
    AUTO_MAX_FACES, AUTO_MAX_PER_FACE, AUTO_MIN_BEARING_SEP_DEG, AUTO_PITCH_MM,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct PluginFinParams {
    material: String,
    mode: String,
    contact_mode: String,
    fin_thickness_mm: Option<f64>,
    seam_overlap_mm: f64,
    breakaway_gap: Option<f64>,
    tines_enabled: bool,
    tine_spacing: f64,
    grip_from_z: f64,
    brace_depth_pct: f64,
    uncapped_depth: bool,
    round_feet: bool,
    cross_ribs_enabled: bool,
    cross_rib_above_mm: f64,
    tine_contact_offset: f64,
    wall_lines: Option<u32>,
    nozzle_mm: Option<f64>,
    layer_height: Option<f64>,
    first_layer_height: Option<f64>,
    bed_x: Option<f64>,
    bed_y: Option<f64>,
    bed_z: Option<f64>,
    density_g_cm3: Option<f64>,
    only_when_risky: bool,
    separate_tines_material: bool,
    separate_objects_3mf: bool,
}

impl Default for PluginFinParams {
    fn default() -> Self {
        let fg = FinGlobalConfig::default();
        Self {
            material: "auto".into(),
            mode: "auto".into(),
            contact_mode: fg.contact_mode.as_str().into(),
            fin_thickness_mm: None,
            seam_overlap_mm: fg.seam_overlap_mm,
            breakaway_gap: None,
            tines_enabled: fg.tines_enabled,
            tine_spacing: fg.tine_spacing,
            grip_from_z: fg.grip_from_z,
            brace_depth_pct: fg.brace_depth_pct,
            uncapped_depth: fg.uncapped_depth,
            round_feet: fg.round_feet,
            cross_ribs_enabled: fg.cross_ribs_enabled,
            cross_rib_above_mm: fg.cross_rib_above_mm,
            tine_contact_offset: fg.tine_contact_offset,
            wall_lines: None,
            nozzle_mm: None,
            layer_height: None,
            first_layer_height: None,
            bed_x: None,
            bed_y: None,
            bed_z: None,
            density_g_cm3: None,
            only_when_risky: false,
            separate_tines_material: false,
            separate_objects_3mf: false,
        }
    }
}

impl PluginFinParams {
    fn to_configs(&self) -> (PrinterConfig, FinGlobalConfig) {
        let mut printer = PrinterConfig::default();
        let contact_mode = match self.contact_mode.trim().to_ascii_lowercase().as_str() {
            "tines" => FinContactMode::Tines,
            _ => FinContactMode::Continuous,
        };
        let mut fin_cfg = FinGlobalConfig {
            contact_mode,
            fin_thickness_mm: self.fin_thickness_mm.unwrap_or(0.0),
            seam_overlap_mm: self.seam_overlap_mm,
            breakaway_gap: FinGlobalConfig::default().breakaway_gap,
            tines_enabled: self.tines_enabled,
            tine_spacing: self.tine_spacing,
            grip_from_z: self.grip_from_z,
            brace_depth_pct: self.brace_depth_pct,
            uncapped_depth: self.uncapped_depth,
            round_feet: self.round_feet,
            cross_ribs_enabled: self.cross_ribs_enabled,
            cross_rib_above_mm: self.cross_rib_above_mm,
            tine_contact_offset: self.tine_contact_offset,
        };

        let mat = match self.material.trim().to_ascii_uppercase().as_str() {
            "PETG" => MaterialPreset::Petg,
            "ASA" | "ABS" => MaterialPreset::Asa,
            _ => MaterialPreset::Pla,
        };
        printer.apply_material(mat, &mut fin_cfg);

        if let Some(gap) = self.breakaway_gap {
            fin_cfg.breakaway_gap = gap;
        }
        if let Some(wl) = self.wall_lines {
            let snapped = WALL_LINES_OPTIONS
                .iter()
                .copied()
                .min_by_key(|&opt| opt.abs_diff(wl))
                .unwrap_or(2);
            printer.wall_lines = snapped;
        }
        if let Some(v) = self.nozzle_mm {
            printer.nozzle_mm = v;
        }
        if let Some(v) = self.layer_height {
            printer.layer_height = v;
        }
        if let Some(v) = self.first_layer_height {
            printer.first_layer_height = v;
        }
        if let Some(v) = self.bed_x {
            printer.bed_x = v;
        }
        if let Some(v) = self.bed_y {
            printer.bed_y = v;
        }
        if let Some(v) = self.bed_z {
            printer.bed_z = v;
        }
        if let Some(v) = self.density_g_cm3 {
            printer.density_g_cm3 = v;
        }

        (printer.sanitized(), fin_cfg.sanitized())
    }
}

#[derive(Debug, Serialize)]
struct FinSummary {
    risk_level: String,
    slenderness_ratio: f64,
    height_mm: f64,
    size_mm: [f64; 3],
    bed_contact_area_mm2: f64,
    fin_count: usize,
    tine_count: usize,
    fin_thickness_mm: f64,
    contact_mode: String,
    support_mass_g: f64,
    advice: String,
    out_of_bounds: bool,
    warnings: Vec<String>,
    posed_offset: [f64; 3],
    mode_used: String,
    skipped_low_risk: bool,
    message: String,
}

fn parse_tris_bytes(name: &str, tris_bytes: &[u8]) -> PyResult<Mesh> {
    if !tris_bytes.len().is_multiple_of(72) {
        return Err(PyValueError::new_err(format!(
            "tris_bytes length ({}) must be a multiple of 72 bytes (9 float64 per triangle)",
            tris_bytes.len()
        )));
    }
    let floats: Vec<f64> = tris_bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| f64::from_le_bytes(*b))
        .collect();
    Mesh::from_flat_f64(name, &floats).map_err(|e| PyValueError::new_err(e.to_string()))
}

fn parse_params(config_json: &str) -> PyResult<PluginFinParams> {
    if config_json.trim().is_empty() {
        return Ok(PluginFinParams::default());
    }
    serde_json::from_str(config_json)
        .map_err(|e| PyValueError::new_err(format!("Invalid config_json: {e}")))
}

fn anchor_columns_for(p: &WallPatch) -> Vec<f64> {
    let w = p.u1 - p.u0;
    let n = (w / AUTO_PITCH_MM)
        .round()
        .clamp(1.0, AUTO_MAX_PER_FACE as f64) as usize;
    let inset = AUTO_END_INSET_MM.min(w * 0.25);
    let a = p.u0 + inset;
    let b = p.u1 - inset;
    let steps = ((b - a) / 5.0).round().clamp(1.0, 24.0) as usize;
    let mid = 0.5 * (a + b);

    let mut samples: Vec<(f64, f64)> = (0..=steps)
        .map(|k| {
            let u = a + (b - a) * (k as f64 / steps as f64);
            let mut top = f64::NEG_INFINITY;
            let mut z = p.z0.max(0.0);
            while z <= p.z1 + 1e-6 {
                if p.probe(u, p.t_at_z(0.0, z)).is_some() {
                    top = z;
                }
                z += 2.0;
            }
            (u, top)
        })
        .collect();
    samples.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal));

    let apart = (AUTO_PITCH_MM * 0.5).max(w / (n as f64 + 1.0));
    let mut cols = Vec::new();
    for (u, top) in samples {
        if cols.len() >= n || !top.is_finite() {
            break;
        }
        if cols.iter().any(|&c: &f64| (c - u).abs() < apart) {
            continue;
        }
        cols.push(u);
    }
    if cols.is_empty() {
        vec![mid]
    } else {
        cols
    }
}

fn anchor_face_for_column(mesh: &PosedMesh, patch: &WallPatch, uc: f64) -> (usize, [f64; 3]) {
    let mut best_face = patch.faces[0];
    let mut best_score = f64::NEG_INFINITY;
    let mut best_pt = mesh.triangles[best_face][0];
    for &fi in &patch.faces {
        let tri = &mesh.triangles[fi];
        let cx = (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0;
        let cy = (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0;
        let cz = (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0;
        let u = cx * patch.u[0] + cy * patch.u[1];
        let score = cz - (u - uc).abs() * 2.0;
        if score > best_score {
            best_score = score;
            best_face = fi;
            best_pt = [cx, cy, cz];
        }
    }
    (best_face, best_pt)
}

fn auto_place_anchor_fins(
    mesh: &PosedMesh,
    printer: &PrinterConfig,
    global: &FinGlobalConfig,
    next_id: &mut u64,
) -> AutoPlaceResult {
    let part_top = mesh.height();
    if part_top < ANCHOR_MIN_RIB_H {
        return AutoPlaceResult {
            placements: Vec::new(),
            built: Vec::new(),
            skipped: 0,
            message: format!("Part is only {part_top:.1} mm tall — too short for anchor fins"),
        };
    }

    let min_face_h = AUTO_MIN_FACE_H.min((part_top * 0.6).max(ANCHOR_MIN_RIB_H));
    let mut cands: Vec<(WallPatch, f64, f64)> = find_wall_patches(mesh)
        .into_iter()
        .filter(|p| {
            face_takes_mode(p.n[2], FinMode::Anchor)
                && (p.z1 - p.z0.max(0.0)) >= min_face_h
                && p.z1 >= (AUTO_MIN_TOP_FRAC * 0.5) * part_top
        })
        .map(|p| {
            // Favor taller and slightly upward-leaning back faces in Anchor mode.
            let lean_bonus = if p.n[2] > 0.25 { 1.35 } else { 1.0 };
            let score = (p.z1 - p.z0.max(0.0)) * (p.u1 - p.u0) * lean_bonus;
            let bearing = p.n[1].atan2(p.n[0]);
            (p, score, bearing)
        })
        .collect();
    cands.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    if cands.is_empty() {
        return AutoPlaceResult {
            placements: Vec::new(),
            built: Vec::new(),
            skipped: 0,
            message: "No eligible upright or leaning back faces found for anchor fins".into(),
        };
    }

    let sep = AUTO_MIN_BEARING_SEP_DEG.to_radians();
    let ang_gap = |a: f64, b: f64| -> f64 {
        let d = (a - b).abs() % (2.0 * std::f64::consts::PI);
        d.min(2.0 * std::f64::consts::PI - d)
    };

    let mut chosen: Vec<(WallPatch, f64)> = Vec::new();
    for (p, _score, bearing) in cands {
        if chosen.len() >= AUTO_MAX_FACES {
            break;
        }
        if chosen.iter().any(|(_, b)| ang_gap(*b, bearing) < sep) {
            continue;
        }
        chosen.push((p, bearing));
    }

    let dim = DerivedDimensions::compute(printer, global);
    let mut placements = Vec::new();
    let mut built_fins: Vec<BuiltFin> = Vec::new();
    let mut skipped = 0usize;

    for (patch, _) in &chosen {
        for u in anchor_columns_for(patch) {
            let mut placed: Option<(f64, BuiltFin)> = None;
            for du in [0.0_f64, 3.0, -3.0, 6.0, -6.0, 10.0, -10.0] {
                let uc = u + du;
                if uc < patch.u0 || uc > patch.u1 {
                    continue;
                }
                let id = *next_id;
                if let Ok(fin) = build_vertical_fin(
                    id,
                    FinMode::Anchor,
                    true,
                    patch,
                    uc,
                    mesh,
                    printer,
                    global,
                    &FinOverride::default(),
                    true,
                    true,
                    None,
                    &built_fins,
                ) {
                    if !fins_clash(&fin, &built_fins, dim.clearance) {
                        placed = Some((uc, fin));
                        break;
                    }
                }
            }
            if let Some((uc, fin)) = placed {
                let id = *next_id;
                *next_id += 1;
                let (face_index, click_point) = anchor_face_for_column(mesh, patch, uc);
                placements.push(FinPlacement {
                    id,
                    mode: FinMode::Anchor,
                    auto_placed: true,
                    face_index,
                    click_point,
                    full_height: true,
                    overrides: FinOverride::default(),
                });
                built_fins.push(fin);
            } else {
                skipped += 1;
            }
        }
    }

    let message = if built_fins.is_empty() {
        "Candidate faces were blocked by geometry — no anchor fins placed".into()
    } else {
        let total_tines: usize = built_fins.iter().map(|f| f.tine_count).sum();
        format!(
            "Auto-placed {} anchor fin{} ({total_tines} tines){}",
            built_fins.len(),
            if built_fins.len() == 1 { "" } else { "s" },
            if skipped > 0 {
                format!(", {skipped} skipped due to clearance")
            } else {
                String::new()
            }
        )
    };

    AutoPlaceResult {
        placements,
        built: built_fins,
        skipped,
        message,
    }
}

fn run_placement(
    posed: &PosedMesh,
    params: &PluginFinParams,
    printer: &PrinterConfig,
    fin_cfg: &FinGlobalConfig,
) -> (AutoPlaceResult, u64, String, bool, FinSummary) {
    let dim = DerivedDimensions::compute(printer, fin_cfg);
    let initial = analyze_stability(posed, printer, &[]);
    if params.only_when_risky && initial.risk_level == RiskLevel::Low {
        let summary = FinSummary {
            risk_level: initial.risk_level.label().into(),
            slenderness_ratio: initial.slenderness_ratio,
            height_mm: initial.height_mm,
            size_mm: initial.size_mm,
            bed_contact_area_mm2: initial.bed_contact_area_mm2,
            fin_count: 0,
            tine_count: 0,
            fin_thickness_mm: dim.base_wall_th,
            contact_mode: fin_cfg.contact_mode.as_str().into(),
            support_mass_g: 0.0,
            advice: "Low wobble risk — skipped (Only When Risky is enabled).".into(),
            out_of_bounds: initial.out_of_bounds,
            warnings: Vec::new(),
            posed_offset: posed.offset,
            mode_used: "skipped".into(),
            skipped_low_risk: true,
            message: "Skipped low-risk part".into(),
        };
        let empty = AutoPlaceResult {
            placements: Vec::new(),
            built: Vec::new(),
            skipped: 0,
            message: summary.message.clone(),
        };
        return (empty, 1, "skipped".into(), true, summary);
    }

    let mut next_id = 1u64;
    let mode_norm = params.mode.trim().to_ascii_lowercase();
    let (res, mode_used) = match mode_norm.as_str() {
        "anchor" => (
            auto_place_anchor_fins(posed, printer, fin_cfg, &mut next_id),
            "anchor".to_string(),
        ),
        "sway" => (
            auto_place_fins(posed, printer, fin_cfg, &mut next_id),
            "sway".to_string(),
        ),
        _ => {
            let sway = auto_place_fins(posed, printer, fin_cfg, &mut next_id);
            if sway.built.is_empty() && posed.height() >= ANCHOR_MIN_RIB_H {
                let anchor = auto_place_anchor_fins(posed, printer, fin_cfg, &mut next_id);
                if !anchor.built.is_empty() {
                    (anchor, "anchor".to_string())
                } else {
                    (sway, "sway".to_string())
                }
            } else {
                (sway, "sway".to_string())
            }
        }
    };

    let report = analyze_stability(posed, printer, &res.built);
    let fin_thickness_mm = res.built.first().map_or(dim.base_wall_th, |f| f.thickness);
    let warnings: Vec<String> = res.built.iter().filter_map(|f| f.warning.clone()).collect();
    let summary = FinSummary {
        risk_level: report.risk_level.label().into(),
        slenderness_ratio: report.slenderness_ratio,
        height_mm: report.height_mm,
        size_mm: report.size_mm,
        bed_contact_area_mm2: report.bed_contact_area_mm2,
        fin_count: report.fin_count,
        tine_count: report.tine_count,
        fin_thickness_mm,
        contact_mode: fin_cfg.contact_mode.as_str().into(),
        support_mass_g: report.support_mass_g,
        advice: report.advice,
        out_of_bounds: report.out_of_bounds,
        warnings,
        posed_offset: posed.offset,
        mode_used: mode_used.clone(),
        skipped_low_risk: false,
        message: res.message.clone(),
    };
    (res, next_id, mode_used, false, summary)
}

fn transform_tris_4x4(tris: &[Tri], m: &[f64]) -> Vec<Tri> {
    let apply = |p: [f64; 3]| -> [f64; 3] {
        [
            m[0] * p[0] + m[1] * p[1] + m[2] * p[2] + m[3],
            m[4] * p[0] + m[5] * p[1] + m[6] * p[2] + m[7],
            m[8] * p[0] + m[9] * p[1] + m[10] * p[2] + m[11],
        ]
    };
    let det = m[0] * (m[5] * m[10] - m[6] * m[9]) - m[1] * (m[4] * m[10] - m[6] * m[8])
        + m[2] * (m[4] * m[9] - m[5] * m[8]);
    let flip = det < 0.0;
    tris.iter()
        .map(|t| {
            let mut out = [apply(t[0]), apply(t[1]), apply(t[2])];
            if flip {
                out.swap(1, 2);
            }
            out
        })
        .collect()
}

#[pyfunction]
fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[pyfunction]
#[pyo3(signature = (name, tris_bytes, config_json, keep_z_on_bed = true))]
fn analyze_and_auto_place(
    name: &str,
    tris_bytes: &[u8],
    config_json: &str,
    keep_z_on_bed: bool,
) -> PyResult<String> {
    let mesh = parse_tris_bytes(name, tris_bytes)?;
    let params = parse_params(config_json)?;
    let (printer, fin_cfg) = params.to_configs();
    let posed = PosedMesh::from_prealigned_mesh(&mesh, keep_z_on_bed);
    let (_res, _next_id, _mode_used, _skipped, summary) =
        run_placement(&posed, &params, &printer, &fin_cfg);
    serde_json::to_string(&summary).map_err(|e| PyValueError::new_err(e.to_string()))
}

type ScaledPoly = Vec<(i64, i64)>;
type ScaledLayerSlices = Vec<(usize, Vec<ScaledPoly>)>;

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (name, tris_bytes, config_json, slice_zs, scale_per_mm, ref_z = None, ref_orca_center_xy = None))]
fn generate_fin_slices(
    name: &str,
    tris_bytes: &[u8],
    config_json: &str,
    slice_zs: Vec<f64>,
    scale_per_mm: f64,
    ref_z: Option<f64>,
    ref_orca_center_xy: Option<(f64, f64)>,
) -> PyResult<(String, ScaledLayerSlices)> {
    if !scale_per_mm.is_finite() || scale_per_mm <= 0.0 {
        return Err(PyValueError::new_err("scale_per_mm must be finite and > 0"));
    }
    let mesh = parse_tris_bytes(name, tris_bytes)?;
    let params = parse_params(config_json)?;
    let (printer, fin_cfg) = params.to_configs();
    let posed = PosedMesh::from_prealigned_mesh(&mesh, true);
    let (res, _next_id, _mode_used, _skipped, summary) =
        run_placement(&posed, &params, &printer, &fin_cfg);

    if res.built.is_empty() || slice_zs.is_empty() {
        let json =
            serde_json::to_string(&summary).map_err(|e| PyValueError::new_err(e.to_string()))?;
        return Ok((json, Vec::new()));
    }

    // Calibrate exact XY frame shift against OrcaSlicer's sliced middle-layer center.
    let delta_xy = calibrate_xy_delta(&posed, ref_z, ref_orca_center_xy);

    let mut fin_tris: Vec<Tri> = Vec::new();
    for fin in &res.built {
        fin_tris.extend_from_slice(&fin.body_tris);
        fin_tris.extend_from_slice(&fin.tine_tris);
    }

    let scaled_layers = scale_fin_layers(&fin_tris, &slice_zs, delta_xy, scale_per_mm);
    let json = serde_json::to_string(&summary).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok((json, scaled_layers))
}

#[pyfunction]
#[pyo3(signature = (name, tris_bytes, config_json, world_to_local_4x4 = None))]
fn export_fins_artifacts<'py>(
    py: Python<'py>,
    name: &str,
    tris_bytes: &[u8],
    config_json: &str,
    world_to_local_4x4: Option<Vec<f64>>,
) -> PyResult<(String, Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
    if let Some(ref m) = world_to_local_4x4 {
        if m.len() != 16 {
            return Err(PyValueError::new_err(
                "world_to_local_4x4 must contain exactly 16 floats (row-major 4x4)",
            ));
        }
    }

    let mesh = parse_tris_bytes(name, tris_bytes)?;
    let params = parse_params(config_json)?;
    let (printer, fin_cfg) = params.to_configs();
    let posed = PosedMesh::from_prealigned_mesh(&mesh, true);
    let (res, next_id, _mode_used, _skipped, summary) =
        run_placement(&posed, &params, &printer, &fin_cfg);

    let mut body_tris = Vec::new();
    let mut tine_tris = Vec::new();
    for fin in &res.built {
        body_tris.extend_from_slice(&fin.body_tris);
        tine_tris.extend_from_slice(&fin.tine_tris);
    }

    let session = VertiFinsSession {
        version: SESSION_VERSION,
        model_name: name.to_string(),
        pose: TransformPose::default(),
        printer: printer.clone(),
        fin_config: fin_cfg.clone(),
        placements: res.placements,
        next_fin_id: next_id,
    };
    let opts = Export3mfOptions {
        separate_objects: params.separate_objects_3mf,
        material_mode: if params.separate_tines_material {
            MaterialExportMode::SeparateTines
        } else {
            MaterialExportMode::Unified
        },
        material_format: MaterialExportFormat::BambuOrcaPrusa3,
        embed_session: true,
        bed_x: printer.bed_x,
        bed_y: printer.bed_y,
    };
    let threemf_bytes = export_threemf(
        name,
        &posed.triangles,
        &body_tris,
        &tine_tris,
        &opts,
        Some(&session),
    )
    .map_err(|e| PyValueError::new_err(e.to_string()))?;

    let mut all_fin_tris = Vec::with_capacity(body_tris.len() + tine_tris.len());
    all_fin_tris.extend_from_slice(&body_tris);
    all_fin_tris.extend_from_slice(&tine_tris);

    let inv_offset = [-posed.offset[0], -posed.offset[1], -posed.offset[2]];
    let mut stl_tris = shift_tris(&all_fin_tris, inv_offset);
    if let Some(ref m) = world_to_local_4x4 {
        stl_tris = transform_tris_4x4(&stl_tris, m);
    }
    let fins_stl_bytes = export_binary_stl(&format!("{name} VertiFins"), &[], &stl_tris);

    let json = serde_json::to_string(&summary).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok((
        json,
        PyBytes::new(py, &threemf_bytes),
        PyBytes::new(py, &fins_stl_bytes),
    ))
}

fn calibrate_xy_delta(
    posed: &PosedMesh,
    ref_z: Option<f64>,
    ref_orca_center_xy: Option<(f64, f64)>,
) -> [f64; 2] {
    let (Some(rz), Some((orca_cx, orca_cy))) = (ref_z, ref_orca_center_xy) else {
        return [0.0, 0.0];
    };
    let Some((min_xy, max_xy)) = slice_aabb_at_z(&posed.triangles, rz) else {
        return [0.0, 0.0];
    };
    let part_cx = 0.5 * (min_xy[0] + max_xy[0]);
    let part_cy = 0.5 * (min_xy[1] + max_xy[1]);
    let dx = orca_cx - part_cx;
    let dy = orca_cy - part_cy;
    let sz = posed.aabb.size();
    let bound = sz[0].max(sz[1]).max(10.0);
    if dx.is_finite() && dy.is_finite() && dx.abs() < bound && dy.abs() < bound {
        [dx, dy]
    } else {
        [0.0, 0.0]
    }
}

fn scale_fin_layers(
    fin_tris: &[Tri],
    slice_zs: &[f64],
    delta_xy: [f64; 2],
    scale_per_mm: f64,
) -> ScaledLayerSlices {
    let raw_layers = slice_tris_at_zs(fin_tris, slice_zs);
    let mut scaled_layers: ScaledLayerSlices = Vec::with_capacity(raw_layers.len());
    for (idx, polys) in raw_layers {
        let mut out_polys = Vec::with_capacity(polys.len());
        for poly in polys {
            let mut pts: ScaledPoly = Vec::with_capacity(poly.len());
            for p in poly {
                let pt = (
                    ((p[0] + delta_xy[0]) * scale_per_mm).round() as i64,
                    ((p[1] + delta_xy[1]) * scale_per_mm).round() as i64,
                );
                if pts.last().copied() != Some(pt) {
                    pts.push(pt);
                }
            }
            if pts.len() >= 2 && pts.first() == pts.last() {
                pts.pop();
            }
            if pts.len() >= 3 {
                out_polys.push(pts);
            }
        }
        if !out_polys.is_empty() {
            scaled_layers.push((idx, out_polys));
        }
    }
    scaled_layers
}

#[derive(Debug, Serialize)]
struct PlateStlMeta {
    name: String,
    size_mm: [f64; 3],
    height_mm: f64,
    posed_offset: [f64; 3],
    triangle_count: usize,
}

#[pyfunction]
fn export_plate_stl<'py>(
    py: Python<'py>,
    name: &str,
    tris_bytes: &[u8],
) -> PyResult<(String, Bound<'py, PyBytes>)> {
    let mesh = parse_tris_bytes(name, tris_bytes)?;
    let posed = PosedMesh::from_prealigned_mesh(&mesh, true);
    let stl_bytes = export_binary_stl(name, &posed.triangles, &[]);
    let meta = PlateStlMeta {
        name: name.to_string(),
        size_mm: posed.aabb.size(),
        height_mm: posed.height(),
        posed_offset: posed.offset,
        triangle_count: posed.triangles.len(),
    };
    let meta_json =
        serde_json::to_string(&meta).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok((meta_json, PyBytes::new(py, &stl_bytes)))
}

#[derive(Debug, Serialize)]
struct SyncedSliceMeta {
    part_size_mm: [f64; 3],
    fin_tri_count: usize,
    layer_count: usize,
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (name, part_tris_bytes, fin_tris_f32_bytes, slice_zs, scale_per_mm, ref_z = None, ref_orca_center_xy = None))]
fn slice_synced_fins(
    name: &str,
    part_tris_bytes: &[u8],
    fin_tris_f32_bytes: &[u8],
    slice_zs: Vec<f64>,
    scale_per_mm: f64,
    ref_z: Option<f64>,
    ref_orca_center_xy: Option<(f64, f64)>,
) -> PyResult<(String, ScaledLayerSlices)> {
    if !scale_per_mm.is_finite() || scale_per_mm <= 0.0 {
        return Err(PyValueError::new_err("scale_per_mm must be finite and > 0"));
    }
    if !fin_tris_f32_bytes.len().is_multiple_of(36) {
        return Err(PyValueError::new_err(format!(
            "fin_tris_f32_bytes length ({}) must be a multiple of 36 bytes (9 float32 per triangle)",
            fin_tris_f32_bytes.len()
        )));
    }
    let floats: Vec<f32> = fin_tris_f32_bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let fin_tris: Vec<Tri> = floats
        .as_chunks::<9>()
        .0
        .iter()
        .filter_map(|c| {
            let tri: Tri = [
                [c[0] as f64, c[1] as f64, c[2] as f64],
                [c[3] as f64, c[4] as f64, c[5] as f64],
                [c[6] as f64, c[7] as f64, c[8] as f64],
            ];
            let finite = tri.iter().all(|v| v.iter().all(|x| x.is_finite()));
            if finite && vertifins_core::mesh::tri_normal_and_area(&tri).1 > 1e-12 {
                Some(tri)
            } else {
                None
            }
        })
        .collect();

    let mesh = parse_tris_bytes(name, part_tris_bytes)?;
    let posed = PosedMesh::from_prealigned_mesh(&mesh, true);
    let delta_xy = calibrate_xy_delta(&posed, ref_z, ref_orca_center_xy);
    let scaled_layers = if fin_tris.is_empty() || slice_zs.is_empty() {
        Vec::new()
    } else {
        scale_fin_layers(&fin_tris, &slice_zs, delta_xy, scale_per_mm)
    };
    let meta = SyncedSliceMeta {
        part_size_mm: posed.aabb.size(),
        fin_tri_count: fin_tris.len(),
        layer_count: scaled_layers.len(),
    };
    let meta_json =
        serde_json::to_string(&meta).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok((meta_json, scaled_layers))
}

#[pymodule]
fn _core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(core_version, m)?)?;
    m.add_function(wrap_pyfunction!(analyze_and_auto_place, m)?)?;
    m.add_function(wrap_pyfunction!(generate_fin_slices, m)?)?;
    m.add_function(wrap_pyfunction!(export_fins_artifacts, m)?)?;
    m.add_function(wrap_pyfunction!(export_plate_stl, m)?)?;
    m.add_function(wrap_pyfunction!(slice_synced_fins, m)?)?;
    Ok(())
}
