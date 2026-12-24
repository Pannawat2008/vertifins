use serde::{Deserialize, Serialize};

use crate::clash::fins_clash;
use crate::config::{DerivedDimensions, FinGlobalConfig, PrinterConfig};
use crate::fin_builder::{build_vertical_fin, BuiltFin, FinMode, FinOverride, FinPlacement};
use crate::mesh::PosedMesh;
use crate::patch::{
    find_wall_patches, sway_lean_cut, WallPatch, AUTO_MIN_FACE_H, AUTO_MIN_TOP_FRAC,
};

pub const AUTO_MIN_PART_H: f64 = 30.0;
pub const AUTO_MAX_FACES: usize = 4;
pub const AUTO_MIN_BEARING_SEP_DEG: f64 = 60.0;
pub const AUTO_PITCH_MM: f64 = 100.0;
pub const AUTO_MAX_PER_FACE: usize = 4;
pub const AUTO_END_INSET_MM: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiskLevel {
    Low,
    Moderate,
    High,
    Critical,
}

impl RiskLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Moderate => "Moderate",
            Self::High => "High",
            Self::Critical => "Critical",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StabilityReport {
    pub size_mm: [f64; 3],
    pub height_mm: f64,
    pub bed_contact_area_mm2: f64,
    pub bed_radius_mm: f64,
    pub center_of_mass: [f64; 3],
    pub slenderness_ratio: f64,
    pub risk_level: RiskLevel,
    pub fin_count: usize,
    pub tine_count: usize,
    pub support_volume_cm3: f64,
    pub support_mass_g: f64,
    pub advice: String,
    pub out_of_bounds: bool,
}

/// Analyze model height, bed contact, center of mass, wobble/tip risk, and active support mass.
pub fn analyze_stability(
    mesh: &PosedMesh,
    printer: &PrinterConfig,
    fins: &[BuiltFin],
) -> StabilityReport {
    let size = mesh.aabb.size();
    let height = mesh.height();

    // Exact tetrahedral volume-weighted center of mass.
    let mut vol_sum = 0.0;
    let mut com_x = 0.0;
    let mut com_y = 0.0;
    let mut com_z = 0.0;
    for t in &mesh.triangles {
        let a = t[0];
        let b = t[1];
        let c = t[2];
        let v = (a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.0;
        vol_sum += v;
        com_x += v * (a[0] + b[0] + c[0]) * 0.25;
        com_y += v * (a[1] + b[1] + c[1]) * 0.25;
        com_z += v * (a[2] + b[2] + c[2]) * 0.25;
    }
    let com = if vol_sum.abs() > 1e-6 {
        [com_x / vol_sum, com_y / vol_sum, com_z / vol_sum]
    } else {
        mesh.aabb.center()
    };

    // Bed contact area from triangles lying within 0.15 mm of the plate (z = 0).
    let mut bed_area = 0.0;
    let mut bed_min_x = f64::INFINITY;
    let mut bed_max_x = f64::NEG_INFINITY;
    let mut bed_min_y = f64::INFINITY;
    let mut bed_max_y = f64::NEG_INFINITY;
    for (i, t) in mesh.triangles.iter().enumerate() {
        let z_max = t[0][2].max(t[1][2]).max(t[2][2]);
        if z_max <= 0.15 {
            bed_area += mesh.face_areas[i];
            for v in t {
                bed_min_x = bed_min_x.min(v[0]);
                bed_max_x = bed_max_x.max(v[0]);
                bed_min_y = bed_min_y.min(v[1]);
                bed_max_y = bed_max_y.max(v[1]);
            }
        }
    }
    let equiv_radius = if bed_area > 1e-3 {
        (bed_area / std::f64::consts::PI).sqrt()
    } else {
        0.5 * size[0].min(size[1]).max(1.0)
    };
    let min_span = if bed_min_x.is_finite() {
        (bed_max_x - bed_min_x).min(bed_max_y - bed_min_y).max(1.0)
    } else {
        1.0
    };
    let slenderness = height / min_span.max(equiv_radius * 0.5).max(1.0);

    let com_offset = if bed_min_x.is_finite() {
        let bx = 0.5 * (bed_min_x + bed_max_x);
        let by = 0.5 * (bed_min_y + bed_max_y);
        (com[0] - bx).hypot(com[1] - by)
    } else {
        0.0
    };
    let leaning = com_offset > equiv_radius * 0.55;

    let risk_level = if height < 30.0 && !leaning {
        RiskLevel::Low
    } else if slenderness >= 9.0
        || (leaning && height > 60.0)
        || (bed_area < 250.0 && height > 80.0)
    {
        RiskLevel::Critical
    } else if slenderness >= 5.0 || leaning || (bed_area < 500.0 && height > 60.0) {
        RiskLevel::High
    } else if slenderness >= 2.8 || height >= 100.0 {
        RiskLevel::Moderate
    } else {
        RiskLevel::Low
    };

    let fin_count = fins.len();
    let tine_count: usize = fins.iter().map(|f| f.tine_count).sum();
    let support_volume_mm3: f64 = if fins.is_empty() {
        0.0
    } else {
        let sum: f64 = fins.iter().map(|f| f.volume_mm3).sum();
        if sum <= 0.0 {
            0.0
        } else {
            sum
        }
    };
    let support_volume_cm3 = support_volume_mm3 / 1000.0;
    let support_mass_g = support_volume_cm3 * printer.density_g_cm3;

    let out_of_bounds = size[0] > printer.bed_x
        || size[1] > printer.bed_y
        || height > printer.bed_z
        || fins.iter().any(|f| {
            f.foot
                .iter()
                .any(|p| p[0].abs() > printer.bed_x * 0.5 || p[1].abs() > printer.bed_y * 0.5)
        });

    let advice = if out_of_bounds {
        "Part or fin feet extend outside the build volume — check plate size or depth %.".into()
    } else if fin_count > 0 {
        format!(
            "{fin_count} vertical fin{} ({tine_count} tines, ~{support_mass_g:.1} g) active. Inspect a tine layer in the Z-clipper before export.",
            if fin_count == 1 { "" } else { "s" }
        )
    } else if leaning {
        "Center of mass overhangs the base — try Auto-Place or add an Anchor fin on the leaning back.".into()
    } else {
        match risk_level {
            RiskLevel::Critical => "Very high wobble/tip risk — run Auto-Place plus base Doorstops if the footprint is narrow.".into(),
            RiskLevel::High => "High nozzle-drag sway risk — Auto-Place opposing sway braces across X and Y axes.".into(),
            RiskLevel::Moderate => "Moderate sway risk on tall layers — 2–4 opposing sway braces recommended.".into(),
            RiskLevel::Low => "Stable footprint in this pose. Add optional Doorstops only if bed adhesion is weak.".into(),
        }
    };

    StabilityReport {
        size_mm: size,
        height_mm: height,
        bed_contact_area_mm2: bed_area,
        bed_radius_mm: equiv_radius,
        center_of_mass: com,
        slenderness_ratio: slenderness,
        risk_level,
        fin_count,
        tine_count,
        support_volume_cm3,
        support_mass_g,
        advice,
        out_of_bounds,
    }
}

pub struct AutoPlaceResult {
    pub placements: Vec<FinPlacement>,
    pub built: Vec<BuiltFin>,
    pub skipped: usize,
    pub message: String,
}

/// Automatically place up to 4 opposing sway braces on the tallest upright sides
/// (bearing separation >= 60° so both X and Y axes are stabilized).
pub fn auto_place_fins(
    mesh: &PosedMesh,
    printer: &PrinterConfig,
    global: &FinGlobalConfig,
    next_id: &mut u64,
) -> AutoPlaceResult {
    let part_top = mesh.height();
    if part_top < AUTO_MIN_PART_H {
        return AutoPlaceResult {
            placements: Vec::new(),
            built: Vec::new(),
            skipped: 0,
            message: format!("Part is only {part_top:.0} mm tall — too short to sway (min 30 mm)"),
        };
    }

    let lean_cut = sway_lean_cut();
    let mut cands: Vec<(WallPatch, f64, f64)> = find_wall_patches(mesh)
        .into_iter()
        .filter(|p| {
            p.n[2].abs() <= lean_cut
                && (p.z1 - p.z0.max(0.0)) >= AUTO_MIN_FACE_H
                && p.z1 >= AUTO_MIN_TOP_FRAC * part_top
        })
        .map(|p| {
            let score = (p.z1 - p.z0.max(0.0)) * (p.u1 - p.u0);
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
            message: "No flat upright sides tall enough for auto sway braces — try manual Anchor / Sway placement".into(),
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
    let mut built_fins = Vec::new();
    let mut skipped = 0usize;

    for (patch, _) in &chosen {
        for u in columns_for(patch) {
            let mut placed: Option<(f64, BuiltFin)> = None;
            for du in [0.0_f64, 3.0, -3.0, 6.0, -6.0, 10.0, -10.0] {
                let uc = u + du;
                if uc < patch.u0 || uc > patch.u1 {
                    continue;
                }
                let id = *next_id;
                if let Ok(fin) = build_vertical_fin(
                    id,
                    FinMode::Sway,
                    true,
                    patch,
                    uc,
                    mesh,
                    printer,
                    global,
                    &FinOverride::default(),
                    false,
                    false,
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
                    mode: FinMode::Sway,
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
        "Upright sides were blocked by geometry or stilts — try manual Anchor / Doorstop placement"
            .into()
    } else {
        let total_tines: usize = built_fins.iter().map(|f| f.tine_count).sum();
        format!(
            "Auto-placed {} sway brace{} ({total_tines} tines){}",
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

fn column_top(p: &WallPatch, u: f64) -> f64 {
    let mut top = f64::NEG_INFINITY;
    let mut z = p.z0.max(0.0);
    while z <= p.z1 + 1e-6 {
        if p.probe(u, p.t_at_z(0.0, z)).is_some() {
            top = z;
        }
        z += 2.0;
    }
    top
}

fn columns_for(p: &WallPatch) -> Vec<f64> {
    let w = p.u1 - p.u0;
    let n = (w / AUTO_PITCH_MM)
        .round()
        .clamp(1.0, AUTO_MAX_PER_FACE as f64) as usize;
    let inset = AUTO_END_INSET_MM.min(w * 0.25);
    let a = p.u0 + inset;
    let b = p.u1 - inset;
    let steps = ((b - a) / 5.0).round().clamp(1.0, 24.0) as usize;
    let mid = 0.5 * (a + b);

    let mut samples: Vec<(f64, f64, f64)> = (0..=steps)
        .map(|k| {
            let u = a + (b - a) * (k as f64 / steps as f64);
            (u, column_top(p, u), (u - mid).abs())
        })
        .collect();
    samples.sort_by(|x, y| {
        y.1.partial_cmp(&x.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| y.2.partial_cmp(&x.2).unwrap_or(std::cmp::Ordering::Equal))
    });

    let apart = (AUTO_PITCH_MM * 0.5).max(w / (n as f64 + 1.0));
    let mut cols = Vec::new();
    for (u, top, _) in samples {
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
