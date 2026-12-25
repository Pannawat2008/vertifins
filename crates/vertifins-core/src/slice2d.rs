use std::collections::HashMap;

use crate::mesh::Tri;

const VERT_QUANT: f64 = 1e5;
const END_QUANT: f64 = 1e4;
const PLANE_EPS: f64 = 1e-7;
const CHAIN_TOL_SQ: f64 = 1e-3 * 1e-3;
const MIN_LOOP_AREA: f64 = 1e-4;

struct UnionFind {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            let p = self.parent[x];
            self.parent[x] = self.parent[p];
            x = p;
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return;
        }
        if self.rank[ra] < self.rank[rb] {
            self.parent[ra] = rb;
        } else if self.rank[ra] > self.rank[rb] {
            self.parent[rb] = ra;
        } else {
            self.parent[rb] = ra;
            self.rank[ra] += 1;
        }
    }
}

#[inline]
fn quant_v3(p: [f64; 3]) -> (i64, i64, i64) {
    (
        (p[0] * VERT_QUANT).round() as i64,
        (p[1] * VERT_QUANT).round() as i64,
        (p[2] * VERT_QUANT).round() as i64,
    )
}

#[inline]
fn quant_v2(p: [f64; 2]) -> (i64, i64) {
    (
        (p[0] * END_QUANT).round() as i64,
        (p[1] * END_QUANT).round() as i64,
    )
}

#[inline]
fn dist_sq_2d(a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

#[inline]
fn signed_area_2d(poly: &[[f64; 2]]) -> f64 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    0.5 * sum
}

fn perturb_z(tris: &[Tri], z: f64) -> f64 {
    let clear = |zv: f64| {
        tris.iter()
            .all(|t| t.iter().all(|v| (v[2] - zv).abs() > PLANE_EPS))
    };
    if clear(z) {
        return z;
    }
    for dz in [3e-7_f64, -3e-7, 7e-7, -7e-7, 1.3e-6, -1.3e-6] {
        let cand = z + dz;
        if clear(cand) {
            return cand;
        }
    }
    z + 3e-7
}

fn intersect_edge(a: [f64; 3], b: [f64; 3], z: f64) -> [f64; 2] {
    let denom = b[2] - a[2];
    let t = if denom.abs() > 1e-15 {
        ((z - a[2]) / denom).clamp(0.0, 1.0)
    } else {
        0.5
    };
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}

fn tri_section_segment(tri: &Tri, z_eval: f64) -> Option<([f64; 2], [f64; 2])> {
    let above = [tri[0][2] > z_eval, tri[1][2] > z_eval, tri[2][2] > z_eval];
    let count = above[0] as u8 + above[1] as u8 + above[2] as u8;
    if count == 0 || count == 3 {
        return None;
    }

    // Pick the two straddling edges.
    let mut pts = [[0.0; 2]; 2];
    let mut found = 0usize;
    for (i, j) in [(0usize, 1usize), (1, 2), (2, 0)] {
        if above[i] != above[j] {
            pts[found] = intersect_edge(tri[i], tri[j], z_eval);
            found += 1;
            if found == 2 {
                break;
            }
        }
    }
    if found < 2 {
        return None;
    }
    let mut a = pts[0];
    let mut b = pts[1];
    if dist_sq_2d(a, b) <= 1e-16 {
        return None;
    }

    // Enforce CCW outer-loop winding using the triangle's outward XY normal.
    let e1 = [
        tri[1][0] - tri[0][0],
        tri[1][1] - tri[0][1],
        tri[1][2] - tri[0][2],
    ];
    let e2 = [
        tri[2][0] - tri[0][0],
        tri[2][1] - tri[0][1],
        tri[2][2] - tri[0][2],
    ];
    let nx = e1[1] * e2[2] - e1[2] * e2[1];
    let ny = e1[2] * e2[0] - e1[0] * e2[2];
    if (b[1] - a[1]) * nx - (b[0] - a[0]) * ny < 0.0 {
        std::mem::swap(&mut a, &mut b);
    }
    Some((a, b))
}

/// Group triangles sharing any quantized vertex (`1e-5 mm`) into connected sub-solids.
/// This separates overlapping bodies emitted for a fin (blade, foot pad, cross-ribs, tines)
/// so horizontal slicing has no T-junction chaining ambiguity.
pub fn split_connected_components(tris: &[Tri]) -> Vec<Vec<Tri>> {
    let n = tris.len();
    if n == 0 {
        return Vec::new();
    }
    let mut uf = UnionFind::new(n);
    let mut first_owner: HashMap<(i64, i64, i64), usize> = HashMap::with_capacity(n);

    for (ti, tri) in tris.iter().enumerate() {
        for v in tri {
            let key = quant_v3(*v);
            if let Some(&owner) = first_owner.get(&key) {
                uf.union(ti, owner);
            } else {
                first_owner.insert(key, ti);
            }
        }
    }

    let mut groups: HashMap<usize, Vec<Tri>> = HashMap::new();
    for (ti, tri) in tris.iter().enumerate() {
        let root = uf.find(ti);
        groups.entry(root).or_default().push(*tri);
    }
    groups.into_values().collect()
}

fn simplify_loop(raw: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut dedup: Vec<[f64; 2]> = Vec::with_capacity(raw.len());
    for &p in raw {
        if dedup.last().is_none_or(|&prev| dist_sq_2d(prev, p) > 1e-12) {
            dedup.push(p);
        }
    }
    if dedup.len() >= 2 && dist_sq_2d(*dedup.first().unwrap(), *dedup.last().unwrap()) <= 1e-12 {
        dedup.pop();
    }
    if dedup.len() < 3 {
        return Vec::new();
    }

    let mut out: Vec<[f64; 2]> = Vec::with_capacity(dedup.len());
    let len = dedup.len();
    for i in 0..len {
        let prev = dedup[(i + len - 1) % len];
        let curr = dedup[i];
        let next = dedup[(i + 1) % len];
        let ax = curr[0] - prev[0];
        let ay = curr[1] - prev[1];
        let bx = next[0] - curr[0];
        let by = next[1] - curr[1];
        let cross = (ax * by - ay * bx).abs();
        let ref_len = ax.hypot(ay).max(bx.hypot(by));
        let dot = ax * bx + ay * by;
        if ref_len > 1e-12 && cross / ref_len < 1e-7 && dot > 0.0 {
            continue;
        }
        out.push(curr);
    }
    out
}

/// Slice a single closed connected component mesh at horizontal height `z`.
/// Returns CCW outer polygon loops in XY millimeters.
pub fn slice_component_at_z(tris: &[Tri], z: f64) -> Vec<Vec<[f64; 2]>> {
    if tris.is_empty() {
        return Vec::new();
    }
    let z_eval = perturb_z(tris, z);
    let mut segs: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for tri in tris {
        if let Some(seg) = tri_section_segment(tri, z_eval) {
            segs.push(seg);
        }
    }
    if segs.len() < 3 {
        return Vec::new();
    }

    let mut buckets: HashMap<(i64, i64), Vec<usize>> = HashMap::with_capacity(segs.len());
    for (idx, &(a, _)) in segs.iter().enumerate() {
        buckets.entry(quant_v2(a)).or_default().push(idx);
    }

    let mut used = vec![false; segs.len()];
    let mut loops: Vec<Vec<[f64; 2]>> = Vec::new();

    for start_idx in 0..segs.len() {
        if used[start_idx] {
            continue;
        }
        used[start_idx] = true;
        let (start_pt, mut cur) = segs[start_idx];
        let mut raw = vec![start_pt, cur];
        let mut closed = false;

        for _ in 0..=segs.len() {
            if raw.len() >= 3 && dist_sq_2d(cur, start_pt) <= CHAIN_TOL_SQ {
                closed = true;
                break;
            }
            let key = quant_v2(cur);
            let mut best_next: Option<(usize, f64)> = None;

            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(list) = buckets.get(&(key.0 + dx, key.1 + dy)) {
                        for &cand in list {
                            if used[cand] {
                                continue;
                            }
                            let d2 = dist_sq_2d(cur, segs[cand].0);
                            if d2 <= CHAIN_TOL_SQ && best_next.is_none_or(|(_, bd)| d2 < bd) {
                                best_next = Some((cand, d2));
                            }
                        }
                    }
                }
            }

            if best_next.is_none() {
                for (cand, &(a, _)) in segs.iter().enumerate() {
                    if used[cand] {
                        continue;
                    }
                    let d2 = dist_sq_2d(cur, a);
                    if d2 <= CHAIN_TOL_SQ && best_next.is_none_or(|(_, bd)| d2 < bd) {
                        best_next = Some((cand, d2));
                    }
                }
            }

            let Some((next_idx, _)) = best_next else {
                break;
            };
            used[next_idx] = true;
            cur = segs[next_idx].1;
            raw.push(cur);
        }

        if !closed {
            continue;
        }
        let mut poly = simplify_loop(&raw);
        if poly.len() < 3 {
            continue;
        }
        let area = signed_area_2d(&poly);
        if area.abs() < MIN_LOOP_AREA {
            continue;
        }
        if area < 0.0 {
            poly.reverse();
        }
        loops.push(poly);
    }

    loops
}

/// Slice a triangle soup containing one or more disjoint/overlapping closed sub-solids at `z`.
pub fn slice_tris_at_z(tris: &[Tri], z: f64) -> Vec<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    for comp in split_connected_components(tris) {
        out.extend(slice_component_at_z(&comp, z));
    }
    out
}

/// Split `tris` into connected components once and slice across all requested `zs`.
/// Returns `(layer_idx, polygons)` only for layers that contain at least one polygon.
pub fn slice_tris_at_zs(tris: &[Tri], zs: &[f64]) -> Vec<(usize, Vec<Vec<[f64; 2]>>)> {
    if tris.is_empty() || zs.is_empty() {
        return Vec::new();
    }
    let comps: Vec<(Vec<Tri>, f64, f64)> = split_connected_components(tris)
        .into_iter()
        .map(|comp| {
            let mut z_min = f64::INFINITY;
            let mut z_max = f64::NEG_INFINITY;
            for t in &comp {
                for v in t {
                    if v[2] < z_min {
                        z_min = v[2];
                    }
                    if v[2] > z_max {
                        z_max = v[2];
                    }
                }
            }
            (comp, z_min, z_max)
        })
        .collect();

    let mut out = Vec::new();
    for (idx, &z) in zs.iter().enumerate() {
        let mut layer_polys = Vec::new();
        for (comp, z_min, z_max) in &comps {
            if *z_min < z && z < *z_max {
                layer_polys.extend(slice_component_at_z(comp, z));
            }
        }
        if !layer_polys.is_empty() {
            out.push((idx, layer_polys));
        }
    }
    out
}

/// Return the XY `(min, max)` bounding box of all horizontal mesh-plane intersections at `z`.
pub fn slice_aabb_at_z(tris: &[Tri], z: f64) -> Option<([f64; 2], [f64; 2])> {
    if tris.is_empty() {
        return None;
    }
    let z_eval = perturb_z(tris, z);
    let mut min_xy = [f64::INFINITY; 2];
    let mut max_xy = [f64::NEG_INFINITY; 2];
    let mut hit = false;

    for tri in tris {
        if let Some((a, b)) = tri_section_segment(tri, z_eval) {
            hit = true;
            for p in [a, b] {
                if p[0] < min_xy[0] {
                    min_xy[0] = p[0];
                }
                if p[1] < min_xy[1] {
                    min_xy[1] = p[1];
                }
                if p[0] > max_xy[0] {
                    max_xy[0] = p[0];
                }
                if p[1] > max_xy[1] {
                    max_xy[1] = p[1];
                }
            }
        }
    }

    if hit {
        Some((min_xy, max_xy))
    } else {
        None
    }
}
