use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::clash::{fin_body_plan, fins_clash, plan_hull, RibLevel};
use crate::config::{DerivedDimensions, FinContactMode, FinGlobalConfig, PrinterConfig, TH_MAX};
use crate::mesh::{
    extrude_prism, loft_quad, ribbon_solid, rounded_polygon, signed_volume, Aabb, PosedMesh, Tri,
};
use crate::patch::{clip_poly, column_patch, face_takes_mode, PartSlab, WallPatch};
use crate::spatial::{inside_part, kiss_ends};

pub const SWAY_MIN_RIB_H: f64 = 20.0;
pub const ANCHOR_MIN_RIB_H: f64 = 5.0;
pub const PROFILE_BAND_MM: f64 = 1.0;
pub const STEEP_RUN_MM: f64 = 4.0;
pub const MIN_TINES: usize = 3;
pub const MIN_GRIP_SHARE: f64 = 0.30;
pub const STILT_MAX_MM: f64 = 40.0;
pub const STILT_MAX_FRAC: f64 = 0.40;
pub const LEVEL_STEP_MM: f64 = 10.0;
pub const CROSS_FOOT_RATIO: f64 = 0.12;
pub const CROSS_RISE_FRAC: f64 = 0.50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FinMode {
    #[default]
    Sway,
    Anchor,
}

impl FinMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sway => "Sway Brace",
            Self::Anchor => "Anchor / Doorstop",
        }
    }

    pub fn min_height(self) -> f64 {
        match self {
            Self::Sway => SWAY_MIN_RIB_H,
            Self::Anchor => ANCHOR_MIN_RIB_H,
        }
    }

    pub fn max_depth_pct(self) -> f64 {
        match self {
            Self::Sway => 50.0,
            Self::Anchor => 200.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FinOverride {
    pub max_height: Option<f64>,
    pub depth_pct: Option<f64>,
    pub tine_spacing: Option<f64>,
    pub grip_from_z: Option<f64>,
    pub fin_thickness_mm: Option<f64>,
    pub contact_mode: Option<FinContactMode>,
    pub round_feet: Option<bool>,
    pub tines_enabled: Option<bool>,
    pub uncapped_depth: Option<bool>,
    pub cross_ribs_enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FinPlacement {
    pub id: u64,
    pub mode: FinMode,
    pub auto_placed: bool,
    pub face_index: usize,
    pub click_point: [f64; 3],
    pub full_height: bool,
    pub overrides: FinOverride,
}

#[derive(Debug, Clone, Error)]
#[error("{reason}")]
pub struct FinRefusal {
    pub reason: String,
}

impl FinRefusal {
    fn new(msg: impl Into<String>) -> Self {
        Self { reason: msg.into() }
    }
}

#[derive(Debug, Clone)]
pub struct BuiltFin {
    pub id: u64,
    pub mode: FinMode,
    pub contact_mode: FinContactMode,
    pub auto_placed: bool,
    pub body_tris: Vec<Tri>,
    pub tine_tris: Vec<Tri>,
    pub tine_count: usize,
    pub tine_z_levels: Vec<f64>,
    pub height: f64,
    pub depth: f64,
    pub thickness: f64,
    pub stilt_mm: f64,
    pub cross_ribs: usize,
    pub foot: [[f64; 2]; 2],
    pub foot_half_w: f64,
    pub levels: Vec<RibLevel>,
    pub cross_arm_plans: Vec<Vec<[f64; 2]>>,
    pub warning: Option<String>,
    pub volume_mm3: f64,
    pub inner_gap_min: f64,
}

impl BuiltFin {
    pub fn all_tris(&self) -> Vec<Tri> {
        let mut out = Vec::with_capacity(self.body_tris.len() + self.tine_tris.len());
        out.extend_from_slice(&self.body_tris);
        out.extend_from_slice(&self.tine_tris);
        out
    }
}

#[derive(Debug, Clone)]
struct ResolvedFinSettings {
    contact_mode: FinContactMode,
    fin_thickness_mm: Option<f64>,
    seam_overlap_mm: f64,
    tines: bool,
    layer_h: f64,
    gap: f64,
    tine_contact_offset: f64,
    grip_from: f64,
    spacing: f64,
    reach_frac: f64,
    anchor: bool,
    uncapped_depth: bool,
    round_feet: bool,
    allow_stilt: bool,
    max_height: Option<f64>,
    cross_ribs_enabled: bool,
    cross_rib_above: f64,
}

impl ResolvedFinSettings {
    fn from(
        printer: &PrinterConfig,
        global: &FinGlobalConfig,
        mode: FinMode,
        ov: &FinOverride,
        allow_stilt: bool,
        cap_override: Option<f64>,
    ) -> Self {
        let p = printer.sanitized();
        let g = global.sanitized();
        let anchor = mode == FinMode::Anchor;
        let max_pct = mode.max_depth_pct();
        let depth_pct = ov
            .depth_pct
            .unwrap_or(g.brace_depth_pct)
            .clamp(5.0, max_pct);
        Self {
            contact_mode: ov.contact_mode.unwrap_or(g.contact_mode),
            fin_thickness_mm: ov
                .fin_thickness_mm
                .filter(|&v| v > 0.0 && v.is_finite())
                .map(|v| v.clamp(0.30, TH_MAX)),
            seam_overlap_mm: g.seam_overlap_mm,
            tines: ov.tines_enabled.unwrap_or(g.tines_enabled),
            layer_h: p.layer_height,
            gap: g.breakaway_gap,
            tine_contact_offset: g.tine_contact_offset,
            grip_from: ov.grip_from_z.unwrap_or(g.grip_from_z).max(0.0),
            spacing: ov.tine_spacing.unwrap_or(g.tine_spacing).clamp(1.0, 40.0),
            reach_frac: depth_pct / 100.0,
            anchor,
            uncapped_depth: ov.uncapped_depth.unwrap_or(g.uncapped_depth),
            round_feet: ov.round_feet.unwrap_or(g.round_feet),
            allow_stilt,
            max_height: ov.max_height.or(cap_override),
            cross_ribs_enabled: ov.cross_ribs_enabled.unwrap_or(g.cross_ribs_enabled),
            cross_rib_above: g.cross_rib_above_mm,
        }
    }
}

/// Evaluate `s_in(z)` linearly along banded knots.
fn eval_banded(
    s_in0: f64,
    s_in_slope: f64,
    heights: &[f64],
    insets: &[f64],
    h: f64,
    z: f64,
) -> f64 {
    let base = s_in0 + s_in_slope * z;
    if insets.is_empty() || heights.len() < 2 {
        return base;
    }
    let t = (z / h).clamp(0.0, 1.0) * (insets.len() - 1) as f64;
    let i = (t.floor() as usize).min(insets.len() - 2);
    let f = t - i as f64;
    base + insets[i] + (insets[i + 1] - insets[i]) * f
}

/// Build a single vertical support fin against `patch` at horizontal coordinate `uc`.
#[allow(clippy::too_many_arguments)]
pub fn build_vertical_fin(
    id: u64,
    mode: FinMode,
    auto_placed: bool,
    patch: &WallPatch,
    uc: f64,
    mesh: &PosedMesh,
    printer: &PrinterConfig,
    global: &FinGlobalConfig,
    overrides: &FinOverride,
    profiled: bool,
    allow_stilt: bool,
    cap_height: Option<f64>,
    existing: &[BuiltFin],
) -> Result<BuiltFin, FinRefusal> {
    if !face_takes_mode(patch.n[2], mode) {
        return Err(FinRefusal::new(match mode {
            FinMode::Sway => {
                "Face leans too far for a Sway Brace (limit ±30°) — try Anchor mode or an upright side"
            }
            FinMode::Anchor => {
                "Face leans too far to stand a fin against (limit 30° overhang / 45° back)"
            }
        }));
    }

    let dim = DerivedDimensions::compute(printer, global);
    let s = ResolvedFinSettings::from(printer, global, mode, overrides, allow_stilt, cap_height);
    let sched = printer.layer_schedule();
    let banded = profiled || s.max_height.is_some();

    // Filter triangles that span `uc` for fast column probing.
    let line_tris: Vec<[[f64; 3]; 3]> = if profiled {
        patch
            .tris
            .iter()
            .copied()
            .filter(|tri| {
                let u_lo = tri[0][0].min(tri[1][0]).min(tri[2][0]);
                let u_hi = tri[0][0].max(tri[1][0]).max(tri[2][0]);
                u_lo <= uc + 1e-6 && u_hi >= uc - 1e-6
            })
            .collect()
    } else {
        patch.tris.clone()
    };

    let probe_line = WallPatch {
        tris: line_tris,
        ..patch.clone()
    };

    let probe_at = |z: f64| -> Option<f64> {
        let mut dev = probe_line.probe(uc, patch.t_at_z(0.0, z))?;
        let iters = if profiled { 4 } else { 1 };
        for _ in 0..iters {
            match probe_line.probe(uc, patch.t_at_z(dev, z)) {
                Some(next) => dev = next,
                None => break,
            }
        }
        Some(dev)
    };

    // Measure vertical extent of the face along column `uc` (1 mm step).
    let mut fz0 = f64::INFINITY;
    let mut fz1 = f64::NEG_INFINITY;
    let mut z_scan = patch.z0.max(0.0);
    while z_scan <= patch.z1 + 1e-6 {
        let hit = if profiled {
            probe_at(z_scan).is_some()
        } else {
            patch.probe(uc, patch.t_at_z(0.0, z_scan)).is_some()
        };
        if hit {
            fz0 = fz0.min(z_scan);
            fz1 = fz1.max(z_scan);
        }
        z_scan += 1.0;
    }
    if !fz1.is_finite() {
        return Err(FinRefusal::new("No surface found directly under that spot"));
    }

    let min_h = mode.min_height();
    let mut height = fz1 - dim.top_clear;
    if height < min_h {
        return Err(FinRefusal::new(format!(
            "Side only reaches {fz1:.1} mm up — minimum height is {min_h:.0} mm in {} mode",
            mode.label()
        )));
    }
    if let Some(cap) = s.max_height {
        height = height.min(cap);
        if height < min_h {
            return Err(FinRefusal::new(format!(
                "Too low ({height:.1} mm) — minimum height is {min_h:.0} mm; click higher up"
            )));
        }
    }

    // Build height buckets for fast band clipping on curved strips.
    let bucket_count = (patch.z1.ceil().max(1.0) as usize) + 2;
    let mut strip_buckets: Vec<Vec<usize>> = if profiled {
        vec![Vec::new(); bucket_count]
    } else {
        Vec::new()
    };
    if profiled {
        for (idx, tri) in patch.tris.iter().enumerate() {
            let mut z_lo = f64::INFINITY;
            let mut z_hi = f64::NEG_INFINITY;
            for v in tri {
                let z = patch.z_at(v[2], v[1]);
                z_lo = z_lo.min(z);
                z_hi = z_hi.max(z);
            }
            let b0 = z_lo.floor().max(0.0) as usize;
            let b1 = (z_hi.floor().max(0.0) as usize).min(bucket_count - 1);
            for b in &mut strip_buckets[b0..=b1] {
                b.push(idx);
            }
        }
    }

    let shift_in = |half: f64, z_lo: f64, z_hi: f64| -> Option<f64> {
        let mut best = f64::NEG_INFINITY;
        let check_tri = |tri: &[[f64; 3]; 3]| -> f64 {
            let mut poly = vec![tri[0], tri[1], tri[2]];
            poly = clip_poly(&poly, |q| q[0] - (uc - half));
            poly = clip_poly(&poly, |q| (uc + half) - q[0]);
            if banded {
                poly = clip_poly(&poly, |q| patch.z_at(q[2], q[1]) - z_lo);
                poly = clip_poly(&poly, |q| z_hi - patch.z_at(q[2], q[1]));
            }
            let mut m = f64::NEG_INFINITY;
            for q in poly {
                if q[2] > m {
                    m = q[2];
                }
            }
            m
        };
        if profiled && z_hi - z_lo <= 16.0 {
            let b0 = z_lo.floor().max(0.0) as usize;
            let b1 = (z_hi.floor().max(0.0) as usize).min(strip_buckets.len() - 1);
            let mut seen = std::collections::HashSet::new();
            for bucket in &strip_buckets[b0..=b1] {
                for &ti in bucket {
                    if seen.insert(ti) {
                        best = best.max(check_tri(&patch.tris[ti]));
                    }
                }
            }
        } else {
            for tri in &patch.tris {
                best = best.max(check_tri(tri));
            }
        }
        if best.is_finite() {
            Some(best)
        } else if profiled {
            None
        } else {
            Some(0.0)
        }
    };

    let mut slab: Option<PartSlab> = None;
    let mut th = s
        .fin_thickness_mm
        .unwrap_or_else(|| dim.thickness_for_height(height));
    let mut s_in0 = 0.0;
    let mut s_in_slope = 0.0;
    let mut d0 = 0.0;
    let mut o_base = 0.0;
    let mut o_slope = 0.0;
    let mut heights = vec![0.0, height];
    let mut insets: Vec<f64> = Vec::new();
    let mut raw_insets: Vec<f64> = Vec::new();

    let mut hit = f64::INFINITY;
    let mut steep_idx: Option<usize> = None;
    let max_iters = if profiled { 12 } else { 6 };

    for _ in 0..max_iters {
        th = s
            .fin_thickness_mm
            .unwrap_or_else(|| dim.thickness_for_height(height));
        let half = th * 0.5 + dim.tine_w;
        insets.clear();
        raw_insets.clear();
        heights = vec![0.0, height];
        let mut bands_w: Vec<f64> = Vec::new();

        if banded {
            let step = if profiled { PROFILE_BAND_MM } else { 8.0 };
            let n = ((height / step) - 1e-6).ceil().max(1.0) as usize;
            heights = (0..=n).map(|i| height * (i as f64) / (n as f64)).collect();
            let mut raw_bands: Vec<Option<f64>> = (0..n)
                .map(|i| shift_in(half, heights[i], heights[i + 1]))
                .collect();

            if profiled {
                let s_ref = slab.get_or_insert_with(|| {
                    PartSlab::build(mesh, patch, uc, dim.th_max * 0.5 + dim.tine_w, height)
                });
                for (i, w_opt) in raw_bands.iter_mut().enumerate() {
                    let sw = s_ref.band_max_w(uc, half, heights[i], heights[i + 1]);
                    match (*w_opt, sw) {
                        (None, Some(v)) => *w_opt = Some(v),
                        (Some(w), Some(v)) if v > w && v <= w + s.gap => *w_opt = Some(v),
                        _ => {}
                    }
                }
                let filled = raw_bands.clone();
                for (i, w_opt) in raw_bands.iter_mut().enumerate() {
                    if w_opt.is_none() {
                        for d in 1..n {
                            if i >= d {
                                if let Some(v) = filled[i - d] {
                                    *w_opt = Some(v);
                                    break;
                                }
                            }
                            if i + d < n {
                                if let Some(v) = filled[i + d] {
                                    *w_opt = Some(v);
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            bands_w = raw_bands
                .into_iter()
                .map(|w| w.unwrap_or(0.0) + s.gap)
                .collect();
        }

        let w_in = if profiled {
            bands_w.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        } else {
            shift_in(half, 0.0, height).unwrap_or(0.0) + s.gap
        };
        s_in0 = patch.s_at(w_in, 0.0);
        s_in_slope = patch.s_at(w_in, 1.0) - s_in0;

        let min_d = if s.anchor {
            dim.min_depth.min(height)
        } else {
            dim.min_depth
        };
        let target_d = if s.uncapped_depth {
            s.reach_frac * height
        } else {
            (s.reach_frac * height).min(dim.max_depth)
        };
        d0 = min_d.max(target_d);

        if banded {
            let n = bands_w.len();
            insets = (0..heights.len())
                .map(|i| {
                    let b_lo = bands_w[i.saturating_sub(1)];
                    let b_hi = bands_w[i.min(n - 1)];
                    (b_lo.max(b_hi) - w_in) / patch.h
                })
                .collect();

            if profiled {
                raw_insets = insets.clone();
                // Lift any inner-edge jog that falls steeper than 45° away from the part.
                for i in 1..heights.len() {
                    let dz = heights[i] - heights[i - 1];
                    let floor = insets[i - 1] - dz - s_in_slope * dz;
                    if insets[i] < floor {
                        insets[i] = floor;
                    }
                }
                let at = |i: usize| s_in0 + s_in_slope * heights[i] + insets[i];
                let last = heights.len() - 1;
                o_slope = ((at(last) + dim.top_depth - at(0) - d0) / height).min(1.0);
                o_base = at(0) + d0;
                for (i, &h_val) in heights.iter().enumerate().take(last + 1) {
                    o_base = o_base.max(at(i) + dim.top_depth - o_slope * h_val);
                }
            }
        }

        // Check for > 45° back rollover on profiled strips over a 4 mm run.
        steep_idx = None;
        if profiled {
            let step_k = (STEEP_RUN_MM / PROFILE_BAND_MM).round().max(1.0) as usize;
            for i in 0..(heights.len() - 1) {
                let j = (heights.len() - 1).min(i + step_k);
                let dz = heights[j] - heights[i];
                if dz < STEEP_RUN_MM.min(height) - 1e-6 {
                    break;
                }
                let s_i = s_in0 + s_in_slope * heights[i] + raw_insets[i];
                let s_j = s_in0 + s_in_slope * heights[j] + raw_insets[j];
                if (s_j - s_i) / dz < -1.0 - 1e-6 {
                    steep_idx = Some(i);
                    break;
                }
            }
            if let Some(si) = steep_idx {
                height = heights[si];
                if height < min_h {
                    break;
                }
                continue;
            }
        }

        let s_in_eval = |z: f64| eval_banded(s_in0, s_in_slope, &heights, &insets, height, z);
        let s_out_eval = |z: f64| {
            if profiled {
                o_base + o_slope * z
            } else {
                let depth = d0 + (dim.top_depth - d0) * (z / height).clamp(0.0, 1.0);
                s_in0 + s_in_slope * z + depth
            }
        };

        // Check rib body against overhanging model geometry via clipped triangles.
        let rib_guard = if s.gap <= 0.05 {
            -(0.05 - s.gap).max(0.02)
        } else if profiled {
            0.05_f64.min(s.gap - 0.02)
        } else {
            (s.gap - 0.02).max(0.02)
        };
        hit = f64::INFINITY;
        for i in 0..(heights.len() - 1) {
            let lo = heights[i];
            let hi = heights[i + 1];
            let a = s_in_eval(lo);
            let slope = (s_in_eval(hi) - a) / (hi - lo).max(1e-6);
            let z_a = if i == 0 { -0.1 } else { lo };
            let z_b = if i == heights.len() - 2 {
                height + 0.3
            } else {
                hi
            };
            let s_lo = (a + slope * (z_a - lo) - rib_guard).min(a + slope * (z_b - lo) - rib_guard);
            let mut s_hi = s_out_eval(z_a).max(s_out_eval(z_b));
            for &zh in &heights {
                if zh > z_a && zh < z_b {
                    s_hi = s_hi.max(s_out_eval(zh));
                }
            }
            let band_hit = lowest_hit_in_prism(
                mesh,
                patch,
                uc - th * 0.5 - 0.3,
                uc + th * 0.5 + 0.3,
                s_lo,
                s_hi + 0.1,
                z_a,
                z_b,
                |q| q[2] - z_a,
                |q| z_b - q[2],
                |q| q[0] - (a + slope * (q[2] - lo) - rib_guard),
                |q| (s_out_eval(q[2]) + 0.1) - q[0],
            );
            hit = hit.min(band_hit);
        }
        if !hit.is_finite() {
            break;
        }
        height = hit - 1.0;
        if height < min_h {
            break;
        }
    }

    if steep_idx.is_some() {
        return Err(FinRefusal::new(
            "Face rolls over past 45° near the plate — try a steeper section of the side",
        ));
    }
    if hit.is_finite() {
        return Err(FinRefusal::new(
            "Part protrudes over this spot, blocking a bed-standing vertical fin",
        ));
    }

    let s_in = |z: f64| eval_banded(s_in0, s_in_slope, &heights, &insets, height, z);
    let s_out = |z: f64| {
        if profiled {
            o_base + o_slope * z
        } else {
            let depth = d0 + (dim.top_depth - d0) * (z / height).clamp(0.0, 1.0);
            s_in0 + s_in_slope * z + depth
        }
    };

    // Bed foot clearance check against flared bases.
    let s_foot_out = s_out(0.0) + dim.foot_pad;
    let foot_half_w = th * 0.5 + dim.foot_half;
    let foot_part_s = max_s_in_box(
        mesh,
        patch,
        uc - foot_half_w - 0.2,
        uc + foot_half_w + 0.2,
        s_in(0.0) - s.gap + 0.02,
        s_foot_out + 0.1,
        -0.1,
        dim.foot_h + 0.2,
    );
    let s_foot_in = if foot_part_s.is_finite() {
        s_in(0.0).max(foot_part_s + s.gap)
    } else {
        s_in(0.0)
    };
    if s_foot_in > s_out(0.0) - dim.top_depth.min(d0 * 0.5) || s_foot_in > s_in(0.0) + d0 * 0.5 {
        return Err(FinRefusal::new(
            "Base flares out under this face — no room on the plate for the fin foot",
        ));
    }

    // Emit body triangles (rib + foot).
    let mut body_tris = Vec::new();
    let map_rib = |sv: f64, z: f64, uu: f64| patch.to_world(sv, uu, z);
    if !insets.is_empty() {
        let rings: Vec<[[f64; 3]; 4]> = heights
            .iter()
            .map(|&z| {
                [
                    map_rib(s_in(z), z, uc - th * 0.5),
                    map_rib(s_out(z), z, uc - th * 0.5),
                    map_rib(s_out(z), z, uc + th * 0.5),
                    map_rib(s_in(z), z, uc + th * 0.5),
                ]
            })
            .collect();
        ribbon_solid(&rings, &mut body_tris);
    } else {
        let outline = [
            [s_in(0.0), 0.0],
            [s_out(0.0), 0.0],
            [s_out(height), height],
            [s_in(height), height],
        ];
        extrude_prism(
            &outline,
            uc - th * 0.5,
            uc + th * 0.5,
            |sv, z, uu| patch.to_world(sv, uu, z),
            &mut body_tris,
        );
    }

    let foot_poly_raw = [
        [s_foot_in, uc - foot_half_w],
        [s_foot_out, uc - foot_half_w],
        [s_foot_out, uc + foot_half_w],
        [s_foot_in, uc + foot_half_w],
    ];
    let foot_poly = if s.round_feet {
        rounded_polygon(
            &foot_poly_raw,
            foot_half_w.min((s_foot_out - s_foot_in) * 0.45),
        )
    } else {
        foot_poly_raw.to_vec()
    };
    extrude_prism(
        &foot_poly,
        0.0,
        dim.foot_h,
        |sv, uu, z| patch.to_world(sv, uu, z),
        &mut body_tris,
    );

    // Build contact geometry: continuous extruded-line seam (default) or discrete 1-layer tines.
    let mut tine_tris = Vec::new();
    let mut tine_z_levels = Vec::new();
    let mut tine_count = 0usize;
    let mut first_grip = f64::INFINITY;
    let mut stilt_mm = 0.0;
    let mut warning = None;

    match s.contact_mode {
        FinContactMode::Continuous => {
            let seam_w = dim.tine_w.min(th).max(0.25);
            let half = seam_w * 0.5;
            let z_start = if s.grip_from > 0.0 {
                fz0.max(s.grip_from)
            } else {
                fz0.max(0.0)
            };
            let z_end = fz1.min(height);
            if s.anchor && s.grip_from > 0.0 && s.grip_from >= z_end {
                return Err(FinRefusal::new(
                    "Grip-from Z is above this anchor's top — lower it or click higher",
                ));
            }
            let span = (z_end - z_start).max(0.0);
            let step = if profiled { 1.5 } else { 2.0 };
            let n_steps = ((span / step).ceil() as usize).max(2);
            let z_lo_probe = (fz0.max(0.0) + 0.15).min(fz1.min(height));
            let z_hi_probe = (fz1.min(height) - 0.15).max(z_lo_probe);

            let mut current_run: Vec<(f64, [[f64; 3]; 4])> = Vec::new();
            let mut covered_h = 0.0_f64;
            let flush_run = |run: &mut Vec<(f64, [[f64; 3]; 4])>,
                             tris: &mut Vec<Tri>,
                             cov: &mut f64,
                             fg: &mut f64| {
                if run.len() >= 2 {
                    let rings: Vec<[[f64; 3]; 4]> = run.iter().map(|&(_, r)| r).collect();
                    ribbon_solid(&rings, tris);
                    *cov += run.last().unwrap().0 - run.first().unwrap().0;
                    *fg = fg.min(run.first().unwrap().0);
                }
                run.clear();
            };

            for k in 0..=n_steps {
                let z = if k == n_steps {
                    z_end
                } else {
                    (z_start + span * (k as f64) / (n_steps as f64)).min(z_end)
                };
                let z_probe = z.clamp(z_lo_probe, z_hi_probe);
                let Some(dev) = probe_at(z_probe) else {
                    flush_run(
                        &mut current_run,
                        &mut tine_tris,
                        &mut covered_h,
                        &mut first_grip,
                    );
                    continue;
                };
                let s_part = patch.s_of(patch.patch_point(dev, uc, patch.t_at_z(dev, z_probe)));
                let s_wall = s_in(z);
                if s_wall - s_part > dim.tine_span_max {
                    flush_run(
                        &mut current_run,
                        &mut tine_tris,
                        &mut covered_h,
                        &mut first_grip,
                    );
                    continue;
                }
                let probe_pt = patch.to_world(s_part - dim.tine_reach * 0.5, uc, z_probe);
                if !inside_part(mesh, probe_pt) {
                    flush_run(
                        &mut current_run,
                        &mut tine_tris,
                        &mut covered_h,
                        &mut first_grip,
                    );
                    continue;
                }
                let o = patch.to_world(s_part, uc, 0.0);
                let ax = -patch.nh[0];
                let ay = -patch.nh[1];
                let zb_p = (z_probe - 0.05).max(0.02);
                let zt_p = (z_probe + 0.05).max(zb_p + 0.04);
                let kiss = kiss_ends(
                    mesh,
                    o[0],
                    o[1],
                    ax,
                    ay,
                    zb_p,
                    zt_p,
                    half,
                    dim.tine_overlap,
                    dim.tine_reach,
                    -s.seam_overlap_mm,
                );
                let d_l = 0.5 * (kiss.bot[0] + kiss.top[0]);
                let d_r = 0.5 * (kiss.bot[1] + kiss.top[1]);
                let s_back = (s_wall + dim.tine_overlap).min(s_out(z) - 0.05).max(s_wall);
                let ov = -(s_back - s_part);
                let map_pt =
                    |a: f64, b: f64, zz: f64| [o[0] + ax * a - ay * b, o[1] + ay * a + ax * b, zz];
                let ring = [
                    map_pt(ov, -half, z),
                    map_pt(d_l, -half, z),
                    map_pt(d_r, half, z),
                    map_pt(ov, half, z),
                ];
                current_run.push((z, ring));
            }
            flush_run(
                &mut current_run,
                &mut tine_tris,
                &mut covered_h,
                &mut first_grip,
            );

            if covered_h < min_h * 0.25 {
                return Err(FinRefusal::new(
                    "Continuous seam could not reach enough of this face — pick a flatter section",
                ));
            }
            tine_count = ((covered_h / s.layer_h).round() as usize).max(1);
            for frac in [0.25_f64, 0.50, 0.75] {
                let (_, b, t) = sched.snap_z(z_start + span * frac);
                tine_z_levels.push(0.5 * (b + t));
            }
            stilt_mm = (first_grip - s.grip_from.max(0.0)).max(0.0);
        }
        FinContactMode::Tines if s.tines => {
            let z_start = (fz0 + 0.5).max(s.grip_from).max(dim.foot_h + 0.5);
            let z_end = fz1.min(height) - 0.5;
            if s.anchor && s.grip_from > 0.0 && s.grip_from >= z_end {
                return Err(FinRefusal::new(
                    "Grip-from Z is above this anchor's top — lower it or click higher",
                ));
            }
            let spacing = if s.anchor && z_end > z_start {
                (2.0 * s.layer_h).max(s.spacing.min((z_end - z_start) / (MIN_TINES as f64 - 1.0)))
            } else {
                s.spacing
            };
            let mut last_layer_idx: Option<u32> = None;
            let mut z = z_start;
            while z <= z_end + 1e-6 {
                let (layer_idx, bot, top) = sched.snap_z(z);
                z += spacing;
                if Some(layer_idx) == last_layer_idx {
                    continue;
                }
                if top > height || bot < dim.foot_h - 1e-6 {
                    if top > height {
                        break;
                    }
                    continue;
                }
                last_layer_idx = Some(layer_idx);
                let z_mid = 0.5 * (bot + top);
                let Some(dev) = probe_at(z_mid) else {
                    continue;
                };
                let s_part = patch.s_of(patch.patch_point(dev, uc, patch.t_at_z(dev, z_mid)));
                let mut s_wall = s_in(bot).max(s_in(top));
                for &zh in &heights {
                    if zh > bot && zh < top {
                        s_wall = s_wall.max(s_in(zh));
                    }
                }
                if s_wall - s_part > dim.tine_span_max {
                    continue;
                }
                let probe_pt = patch.to_world(s_part - dim.tine_reach * 0.5, uc, z_mid);
                if !inside_part(mesh, probe_pt) {
                    continue;
                }
                let o = patch.to_world(s_part, uc, 0.0);
                let ax = -patch.nh[0];
                let ay = -patch.nh[1];
                let half = dim.tine_w * 0.5;
                let kiss = kiss_ends(
                    mesh,
                    o[0],
                    o[1],
                    ax,
                    ay,
                    bot,
                    top,
                    half,
                    dim.tine_overlap,
                    dim.tine_reach,
                    s.tine_contact_offset,
                );
                let ov = -(s_wall + dim.tine_overlap - s_part);
                let bot_outline = [
                    [ov, -half],
                    [kiss.bot[0], -half],
                    [kiss.bot[1], half],
                    [ov, half],
                ];
                let top_outline = [
                    [ov, -half],
                    [kiss.top[0], -half],
                    [kiss.top[1], half],
                    [ov, half],
                ];
                loft_quad(
                    &bot_outline,
                    &top_outline,
                    bot,
                    top,
                    |a, b, zz| [o[0] + ax * a - ay * b, o[1] + ay * a + ax * b, zz],
                    &mut tine_tris,
                );
                tine_count += 1;
                tine_z_levels.push(z_mid);
                first_grip = first_grip.min(bot);
            }

            let span = (z_end - z_start).max(0.0);
            let wanted = MIN_TINES.max((MIN_GRIP_SHARE * span / spacing).floor() as usize);
            if tine_count < wanted {
                return Err(FinRefusal::new(format!(
                    "Too few tines grip this face ({tine_count} of {wanted} needed) — pick a flatter section"
                )));
            }

            stilt_mm = (first_grip - dim.foot_h.max(s.grip_from)).max(0.0);
            let max_stilt = STILT_MAX_MM.min(STILT_MAX_FRAC * height);
            if stilt_mm > max_stilt {
                if !s.allow_stilt {
                    return Err(FinRefusal::new(format!(
                        "Fin would stand {stilt_mm:.0} mm before gripping (max {max_stilt:.0} mm)"
                    )));
                }
                warning = Some(format!(
                    "Advisory: stands {stilt_mm:.0} mm unsupported before its first tine"
                ));
            }
        }
        FinContactMode::Tines => {}
    }

    // Build level ladder every 10 mm for accurate level-by-level clash checks.
    let mut level_zs = BTreeSet::new();
    if !insets.is_empty() {
        for &z in &heights {
            level_zs.insert((z * 100.0).round() as i64);
        }
    }
    let mut lz = 0.0_f64;
    loop {
        level_zs.insert((lz * 100.0).round() as i64);
        if lz >= height {
            break;
        }
        lz = (lz + LEVEL_STEP_MM).min(height);
    }
    let levels: Vec<RibLevel> = level_zs
        .into_iter()
        .map(|k| {
            let z = k as f64 / 100.0;
            let pa = patch.to_world(s_in(z), uc, z);
            let pb = patch.to_world(s_out(z), uc, z);
            RibLevel {
                z,
                a: [pa[0], pa[1]],
                b: [pb[0], pb[1]],
            }
        })
        .collect();

    // Optional sheared outer cross-ribs for tall fins (> cross_rib_above_mm).
    let mut cross_ribs = 0usize;
    let mut cross_arm_plans = Vec::new();
    if s.cross_ribs_enabled && height > s.cross_rib_above {
        let slope = if profiled {
            o_slope
        } else {
            s_in_slope + (dim.top_depth - d0) / height
        };
        if slope.abs() <= 1.0 + 1e-6 {
            let inset = th * 0.5 + 0.1;
            let origin = patch.to_world(s_out(0.0) - inset, uc, 0.0);
            let lean = [patch.nh[0] * slope, patch.nh[1] * slope];
            let rise = (height * CROSS_RISE_FRAC).min(height - 2.0);
            let initial_reach = (height * CROSS_FOOT_RATIO).max(d0 * 0.45).min(24.0);
            let rib_th = th.max(dim.base_wall_th);
            let foot_w = rib_th * 0.5 + dim.rib_foot_min;

            for sgn in [1.0_f64, -1.0_f64] {
                let d_dir = [patch.u[0] * sgn, patch.u[1] * sgn];
                let perp = [-d_dir[1], d_dir[0]];
                let mut reach = initial_reach;
                while reach >= dim.rib_min_reach {
                    let mut arm_tris = Vec::new();
                    emit_cross_rib(
                        origin,
                        d_dir,
                        perp,
                        lean,
                        reach,
                        rise,
                        rib_th,
                        foot_w,
                        dim.foot_h,
                        &mut arm_tris,
                    );
                    let pts_2d: Vec<[f64; 2]> = arm_tris
                        .iter()
                        .flat_map(|t| t.iter().map(|v| [v[0], v[1]]))
                        .collect();
                    let arm_plan = plan_hull(&pts_2d);
                    let clear_part = !cross_rib_hits_part(mesh, &arm_tris, dim.side_clear);
                    let clear_fins = existing.iter().all(|other| {
                        let op = fin_body_plan(other);
                        crate::clash::plan_dist(&arm_plan, &op) >= dim.clearance
                            && other
                                .cross_arm_plans
                                .iter()
                                .all(|oa| crate::clash::plan_dist(&arm_plan, oa) >= dim.clearance)
                    });
                    if clear_part && clear_fins {
                        body_tris.extend(arm_tris);
                        cross_arm_plans.push(arm_plan);
                        cross_ribs += 1;
                        break;
                    }
                    reach *= 0.5;
                }
            }
        }
    }

    let volume_mm3 = signed_volume(&body_tris).abs() + signed_volume(&tine_tris).abs();
    let foot_a = patch.to_world(s_foot_in, uc, 0.0);
    let foot_b = patch.to_world(s_foot_out, uc, 0.0);

    Ok(BuiltFin {
        id,
        mode,
        contact_mode: s.contact_mode,
        auto_placed,
        body_tris,
        tine_tris,
        tine_count,
        tine_z_levels,
        height,
        depth: d0,
        thickness: th,
        stilt_mm,
        cross_ribs,
        foot: [[foot_a[0], foot_a[1]], [foot_b[0], foot_b[1]]],
        foot_half_w,
        levels,
        cross_arm_plans,
        warning,
        volume_mm3,
        inner_gap_min: s.gap,
    })
}

#[allow(clippy::too_many_arguments)]
fn emit_cross_rib(
    origin: [f64; 3],
    d_dir: [f64; 2],
    perp: [f64; 2],
    lean: [f64; 2],
    reach: f64,
    rise: f64,
    th: f64,
    foot_half: f64,
    foot_h: f64,
    out: &mut Vec<Tri>,
) {
    let pt = |r: f64, w: f64, z: f64| -> [f64; 3] {
        [
            origin[0] + d_dir[0] * r + perp[0] * w + lean[0] * z,
            origin[1] + d_dir[1] * r + perp[1] * w + lean[1] * z,
            z,
        ]
    };
    let tri_profile = [
        [0.0, 0.0],
        [reach, 0.0],
        [reach, foot_h.min(0.8)],
        [0.0, rise],
    ];
    extrude_prism(
        &tri_profile,
        -th * 0.5,
        th * 0.5,
        |r, z, w| pt(r, w, z),
        out,
    );
    let foot_profile = [
        [0.0, -foot_half],
        [reach + 1.5, -foot_half],
        [reach + 1.5, foot_half],
        [0.0, foot_half],
    ];
    extrude_prism(&foot_profile, 0.0, foot_h, pt, out);
}

fn cross_rib_hits_part(mesh: &PosedMesh, arm_tris: &[Tri], side_clear: f64) -> bool {
    let mut box_q = Aabb::empty();
    for t in arm_tris {
        for v in t {
            box_q.include(*v);
        }
    }
    box_q.min[0] -= side_clear;
    box_q.min[1] -= side_clear;
    box_q.min[2] = 0.0;
    box_q.max[0] += side_clear;
    box_q.max[1] += side_clear;
    box_q.max[2] += side_clear;

    let mut cands = Vec::new();
    mesh.bvh.query_aabb(&box_q, &mut cands);
    if cands.is_empty() {
        return false;
    }
    // Sample arm vertices and edge midpoints against inside_part and tight AABB checks.
    for t in arm_tris {
        let centroid = [
            (t[0][0] + t[1][0] + t[2][0]) / 3.0,
            (t[0][1] + t[1][1] + t[2][1]) / 3.0,
            (t[0][2] + t[1][2] + t[2][2]) / 3.0,
        ];
        if centroid[2] > 0.15 && inside_part(mesh, centroid) {
            return true;
        }
        for v in t {
            if v[2] > 0.15 && inside_part(mesh, *v) {
                return true;
            }
        }
    }
    false
}

/// Interactive manual placement helper: traces curved column strip and tries nudges `[0, ±2, ±4]`.
#[allow(clippy::too_many_arguments)]
pub fn place_fin_at_face(
    id: u64,
    mode: FinMode,
    mesh: &PosedMesh,
    face_index: usize,
    click_point: [f64; 3],
    full_height: bool,
    printer: &PrinterConfig,
    global: &FinGlobalConfig,
    overrides: &FinOverride,
    existing: &[BuiltFin],
) -> Result<BuiltFin, FinRefusal> {
    if face_index >= mesh.triangles.len() {
        return Err(FinRefusal::new("Invalid model face"));
    }
    let patch = column_patch(mesh, face_index, click_point, mode).ok_or_else(|| {
        FinRefusal::new(match mode {
            FinMode::Sway => {
                "Face leans too far for a Sway Brace (limit ±30°) — switch to Anchor mode or pick an upright side"
            }
            FinMode::Anchor => {
                "Face is too steep or too small to stand a fin against (limit 30° overhang / 45° back)"
            }
        })
    })?;

    let u_click = click_point[0] * patch.u[0] + click_point[1] * patch.u[1];
    let cap = if full_height {
        None
    } else {
        Some(click_point[2].max(mode.min_height()))
    };
    let dim = DerivedDimensions::compute(printer, global);
    let mut first_err = None;
    let mut hit_clash = false;

    for du in [0.0_f64, 2.0, -2.0, 4.0, -4.0] {
        let uc = (u_click + du).clamp(patch.u0, patch.u1);
        match build_vertical_fin(
            id, mode, false, &patch, uc, mesh, printer, global, overrides, true, true, cap,
            existing,
        ) {
            Ok(built) => {
                if fins_clash(&built, existing, dim.clearance) {
                    hit_clash = true;
                    continue;
                }
                return Ok(built);
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }

    if hit_clash {
        return Err(FinRefusal::new(
            "Too close to another fin (< 1.0 mm air gap) — pick a staggered spot",
        ));
    }
    Err(first_err.unwrap_or_else(|| FinRefusal::new("Could not build a fin at this spot")))
}

/// Rebuild a saved `FinPlacement` (e.g. after calibration or per-fin override changes).
pub fn rebuild_fin_placement(
    placement: &FinPlacement,
    mesh: &PosedMesh,
    printer: &PrinterConfig,
    global: &FinGlobalConfig,
    existing: &[BuiltFin],
) -> Result<BuiltFin, FinRefusal> {
    if placement.auto_placed {
        let patch = column_patch(
            mesh,
            placement.face_index,
            placement.click_point,
            placement.mode,
        )
        .ok_or_else(|| FinRefusal::new("Stored face no longer supports a fin in this pose"))?;
        let uc = placement.click_point[0] * patch.u[0] + placement.click_point[1] * patch.u[1];
        let cap_h = if placement.full_height {
            None
        } else {
            Some(placement.click_point[2])
        };
        let mut built = build_vertical_fin(
            placement.id,
            placement.mode,
            true,
            &patch,
            uc,
            mesh,
            printer,
            global,
            &placement.overrides,
            true,
            true,
            cap_h,
            existing,
        )
        .or_else(|_| {
            build_vertical_fin(
                placement.id,
                placement.mode,
                true,
                &patch,
                uc,
                mesh,
                printer,
                global,
                &placement.overrides,
                false,
                true,
                cap_h,
                existing,
            )
        })?;
        built.auto_placed = true;
        Ok(built)
    } else {
        place_fin_at_face(
            placement.id,
            placement.mode,
            mesh,
            placement.face_index,
            placement.click_point,
            placement.full_height,
            printer,
            global,
            &placement.overrides,
            existing,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn lowest_hit_in_prism<F0, F1, F2, F3>(
    mesh: &PosedMesh,
    patch: &WallPatch,
    u_lo: f64,
    u_hi: f64,
    s_lo: f64,
    s_hi: f64,
    z_lo: f64,
    z_hi: f64,
    c0: F0,
    c1: F1,
    c2: F2,
    c3: F3,
) -> f64
where
    F0: Fn([f64; 3]) -> f64,
    F1: Fn([f64; 3]) -> f64,
    F2: Fn([f64; 3]) -> f64,
    F3: Fn([f64; 3]) -> f64,
{
    let mut query = Aabb::empty();
    for &u in &[u_lo, u_hi] {
        for &s in &[s_lo, s_hi] {
            for &z in &[z_lo, z_hi] {
                query.include(patch.to_world(s, u, z));
            }
        }
    }
    let mut cands = Vec::new();
    mesh.bvh.query_aabb(&query, &mut cands);

    let mut lowest = f64::INFINITY;
    for fi in cands {
        let tri = &mesh.triangles[fi];
        let mut poly = Vec::with_capacity(3);
        for v in tri {
            let s = patch.s_of(*v);
            let u = v[0] * patch.u[0] + v[1] * patch.u[1];
            poly.push([s, u, v[2]]);
        }
        poly = clip_poly(&poly, |q| q[1] - u_lo);
        poly = clip_poly(&poly, |q| u_hi - q[1]);
        poly = clip_poly(&poly, &c0);
        poly = clip_poly(&poly, &c1);
        poly = clip_poly(&poly, &c2);
        poly = clip_poly(&poly, &c3);
        for q in poly {
            if q[2] < lowest {
                lowest = q[2];
            }
        }
    }
    lowest
}

#[allow(clippy::too_many_arguments)]
fn max_s_in_box(
    mesh: &PosedMesh,
    patch: &WallPatch,
    u_lo: f64,
    u_hi: f64,
    s_lo: f64,
    s_hi: f64,
    z_lo: f64,
    z_hi: f64,
) -> f64 {
    let mut query = Aabb::empty();
    for &u in &[u_lo, u_hi] {
        for &s in &[s_lo, s_hi] {
            for &z in &[z_lo, z_hi] {
                query.include(patch.to_world(s, u, z));
            }
        }
    }
    let mut cands = Vec::new();
    mesh.bvh.query_aabb(&query, &mut cands);

    let mut best = f64::NEG_INFINITY;
    for fi in cands {
        let tri = &mesh.triangles[fi];
        let mut poly: Vec<[f64; 3]> = tri
            .iter()
            .map(|v| [patch.s_of(*v), v[0] * patch.u[0] + v[1] * patch.u[1], v[2]])
            .collect();
        poly = clip_poly(&poly, |q| q[1] - u_lo);
        poly = clip_poly(&poly, |q| u_hi - q[1]);
        poly = clip_poly(&poly, |q| q[2] - z_lo);
        poly = clip_poly(&poly, |q| z_hi - q[2]);
        poly = clip_poly(&poly, |q| q[0] - s_lo);
        poly = clip_poly(&poly, |q| s_hi - q[0]);
        for q in poly {
            if q[0] > best {
                best = q[0];
            }
        }
    }
    best
}
