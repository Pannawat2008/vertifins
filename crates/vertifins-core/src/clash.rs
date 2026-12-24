use std::collections::BTreeSet;

use crate::fin_builder::BuiltFin;

/// 2D convex hull using Andrew's monotone chain algorithm.
pub fn plan_hull(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| {
        a[0].partial_cmp(&b[0])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a[1].partial_cmp(&b[1]).unwrap_or(std::cmp::Ordering::Equal))
    });
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    if pts.len() < 3 {
        return pts;
    }

    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| -> f64 {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };

    let mut lower = Vec::with_capacity(pts.len());
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper = Vec::with_capacity(pts.len());
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

pub fn seg_dist(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> f64 {
    let pt_seg = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| -> f64 {
        let dx = r[0] - q[0];
        let dy = r[1] - q[1];
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 1e-12 {
            (((p[0] - q[0]) * dx + (p[1] - q[1]) * dy) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (p[0] - q[0] - dx * t).hypot(p[1] - q[1] - dy * t)
    };
    let cross = |o: [f64; 2], p: [f64; 2], q: [f64; 2]| -> f64 {
        (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0])
    };
    let d1 = cross(a, b, c);
    let d2 = cross(a, b, d);
    let d3 = cross(c, d, a);
    let d4 = cross(c, d, b);
    if ((d1 > 0.0) != (d2 > 0.0)) && ((d3 > 0.0) != (d4 > 0.0)) {
        return 0.0;
    }
    pt_seg(a, c, d)
        .min(pt_seg(b, c, d))
        .min(pt_seg(c, a, b))
        .min(pt_seg(d, a, b))
}

fn point_in_convex(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    for i in 0..poly.len() {
        let v = poly[i];
        let w = poly[(i + 1) % poly.len()];
        let c = (w[0] - v[0]) * (p[1] - v[1]) - (w[1] - v[1]) * (p[0] - v[0]);
        if c < -1e-9 {
            return false;
        }
    }
    true
}

pub fn plan_dist(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return f64::INFINITY;
    }
    if point_in_convex(a[0], b) || point_in_convex(b[0], a) {
        return 0.0;
    }
    let mut best = f64::INFINITY;
    for i in 0..a.len() {
        let a0 = a[i];
        let a1 = a[(i + 1) % a.len()];
        for j in 0..b.len() {
            let b0 = b[j];
            let b1 = b[(j + 1) % b.len()];
            let d = seg_dist(a0, a1, b0, b1);
            if d < best {
                best = d;
            }
        }
    }
    best
}

/// Square-ended rectangular footprint of a segment `[a, b]` with half-width `half`.
pub fn strip_plan(a: [f64; 2], b: [f64; 2], half: f64) -> Vec<[f64; 2]> {
    let dx_raw = b[0] - a[0];
    let dy_raw = b[1] - a[1];
    let len = dx_raw.hypot(dy_raw);
    if len < 1e-9 {
        return plan_hull(&[
            [a[0] - half, a[1] - half],
            [a[0] + half, a[1] - half],
            [a[0] + half, a[1] + half],
            [a[0] - half, a[1] + half],
        ]);
    }
    let nx = -dy_raw / len;
    let ny = dx_raw / len;
    plan_hull(&[
        [a[0] + nx * half, a[1] + ny * half],
        [a[0] - nx * half, a[1] - ny * half],
        [b[0] + nx * half, b[1] + ny * half],
        [b[0] - nx * half, b[1] - ny * half],
    ])
}

#[derive(Debug, Clone)]
pub struct RibLevel {
    pub z: f64,
    pub a: [f64; 2],
    pub b: [f64; 2],
}

pub fn level_at(levels: &[RibLevel], z: f64) -> ([f64; 2], [f64; 2]) {
    if levels.is_empty() {
        return ([0.0, 0.0], [0.0, 0.0]);
    }
    let mut k = 0usize;
    while k + 1 < levels.len() && levels[k + 1].z < z {
        k += 1;
    }
    let a = &levels[k];
    let b = &levels[(k + 1).min(levels.len() - 1)];
    let f = if b.z > a.z + 1e-9 {
        ((z - a.z) / (b.z - a.z)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let lerp = |p: [f64; 2], q: [f64; 2]| [p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f];
    (lerp(a.a, b.a), lerp(a.b, b.b))
}

pub fn fin_body_plan(fin: &BuiltFin) -> Vec<[f64; 2]> {
    let mut pts = strip_plan(fin.foot[0], fin.foot[1], fin.foot_half_w);
    for l in &fin.levels {
        pts.extend(strip_plan(l.a, l.b, fin.thickness * 0.5));
    }
    plan_hull(&pts)
}

/// Checks whether `candidate` comes closer than `clearance` (1.0 mm) to any existing fin.
/// Uses square-ended feet and level-by-level rib checks so opposing fins on a thin wall
/// do NOT trigger false clashes.
pub fn fins_clash(candidate: &BuiltFin, existing: &[BuiltFin], clearance: f64) -> bool {
    let c_foot = strip_plan(candidate.foot[0], candidate.foot[1], candidate.foot_half_w);
    let c_body = if candidate.cross_ribs > 0 || existing.iter().any(|r| r.cross_ribs > 0) {
        Some(fin_body_plan(candidate))
    } else {
        None
    };

    for r in existing {
        let r_foot = strip_plan(r.foot[0], r.foot[1], r.foot_half_w);
        if plan_dist(&c_foot, &r_foot) < clearance {
            return true;
        }
        let top = candidate.height.min(r.height);
        let mut zs = BTreeSet::new();
        for l in candidate.levels.iter().chain(r.levels.iter()) {
            if l.z <= top + 1e-6 {
                zs.insert((l.z * 100.0).round() as i64);
            }
        }
        zs.insert((top * 100.0).round() as i64);
        for z_key in zs {
            let z = z_key as f64 / 100.0;
            let (ca, cb) = level_at(&candidate.levels, z);
            let (ra, rb) = level_at(&r.levels, z);
            let cp = strip_plan(ca, cb, candidate.thickness * 0.5);
            let rp = strip_plan(ra, rb, r.thickness * 0.5);
            if plan_dist(&cp, &rp) < clearance {
                return true;
            }
        }

        if let Some(ref cb) = c_body {
            if !r.cross_arm_plans.is_empty() {
                for arm in &r.cross_arm_plans {
                    if plan_dist(cb, arm) < clearance {
                        return true;
                    }
                }
            }
            if !candidate.cross_arm_plans.is_empty() {
                let rb = fin_body_plan(r);
                for arm in &candidate.cross_arm_plans {
                    if plan_dist(arm, &rb) < clearance {
                        return true;
                    }
                    for other in &r.cross_arm_plans {
                        if plan_dist(arm, other) < clearance {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}
