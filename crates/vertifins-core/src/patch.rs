use std::collections::HashSet;

use crate::fin_builder::FinMode;
use crate::mesh::{Aabb, PosedMesh};

pub const MAX_SWAY_LEAN_DEG: f64 = 30.0;
pub const MAX_ANCHOR_BACK_LEAN_DEG: f64 = 45.0;
pub const AUTO_MIN_FACE_H: f64 = 30.0;
pub const AUTO_MIN_TOP_FRAC: f64 = 0.40;
pub const AUTO_FLAT_TOL: f64 = 1.2;
pub const AUTO_PATCH_AGREE_DEG: f64 = 18.0;
pub const COLUMN_HALF_W: f64 = 10.0;
pub const COLUMN_AGREE_DEG: f64 = 50.0;

pub fn sway_lean_cut() -> f64 {
    MAX_SWAY_LEAN_DEG.to_radians().sin()
}

pub fn anchor_back_cut() -> f64 {
    MAX_ANCHOR_BACK_LEAN_DEG.to_radians().sin() + 1e-6
}

pub fn face_takes_mode(nz: f64, mode: FinMode) -> bool {
    match mode {
        FinMode::Sway => nz.abs() <= sway_lean_cut(),
        FinMode::Anchor => nz >= -sway_lean_cut() && nz <= anchor_back_cut(),
    }
}

#[derive(Debug, Clone)]
pub struct WallPatch {
    pub n: [f64; 3],  // unit outward normal
    pub h: f64,       // hypot(n.x, n.y)
    pub nh: [f64; 2], // unit horizontal heading
    pub u: [f64; 2],  // unit horizontal tangent (-nh.y, nh.x)
    pub t: [f64; 3],  // unit uphill tangent n x u (t.z = h > 0)
    pub d: f64,       // plane offset: p . n = d (anchored at max w)
    pub u0: f64,
    pub u1: f64,
    pub z0: f64,
    pub z1: f64,
    pub faces: Vec<usize>,
    /// Projected triangles in `(u, t, w)` coordinates.
    pub tris: Vec<[[f64; 3]; 3]>,
    pub area: f64,
}

impl WallPatch {
    pub fn to_world(&self, s: f64, uu: f64, z: f64) -> [f64; 3] {
        [
            self.nh[0] * s + self.u[0] * uu,
            self.nh[1] * s + self.u[1] * uu,
            z,
        ]
    }

    pub fn s_of(&self, p: [f64; 3]) -> f64 {
        p[0] * self.nh[0] + p[1] * self.nh[1]
    }

    pub fn t_at_z(&self, w: f64, z: f64) -> f64 {
        (z - self.n[2] * (self.d + w)) / self.t[2]
    }

    pub fn z_at(&self, w: f64, t: f64) -> f64 {
        self.n[2] * (self.d + w) + self.t[2] * t
    }

    pub fn s_at(&self, w: f64, z: f64) -> f64 {
        (self.d + w - self.n[2] * z) / self.h
    }

    pub fn patch_point(&self, w: f64, uu: f64, t: f64) -> [f64; 3] {
        [
            self.n[0] * (self.d + w) + self.u[0] * uu + self.t[0] * t,
            self.n[1] * (self.d + w) + self.u[1] * uu + self.t[1] * t,
            self.n[2] * (self.d + w) + self.t[2] * t,
        ]
    }

    /// Return the max `w` (offset from supporting plane) among patch triangles covering `(uc, tc)`.
    pub fn probe(&self, uc: f64, tc: f64) -> Option<f64> {
        let mut best: Option<f64> = None;
        for tri in &self.tris {
            if let Some(w) = bary_w_at(tri, uc, tc) {
                best = Some(best.map_or(w, |b| b.max(w)));
            }
        }
        best
    }
}

fn bary_w_at(tri: &[[f64; 3]; 3], u: f64, t: f64) -> Option<f64> {
    let a = tri[0];
    let b = tri[1];
    let c = tri[2];
    let u_min = a[0].min(b[0]).min(c[0]) - 1e-6;
    let u_max = a[0].max(b[0]).max(c[0]) + 1e-6;
    let t_min = a[1].min(b[1]).min(c[1]) - 1e-6;
    let t_max = a[1].max(b[1]).max(c[1]) + 1e-6;
    if u < u_min || u > u_max || t < t_min || t > t_max {
        return None;
    }
    let v0u = c[0] - a[0];
    let v0t = c[1] - a[1];
    let v1u = b[0] - a[0];
    let v1t = b[1] - a[1];
    let denom = v0u * v1t - v1u * v0t;
    if denom.abs() < 1e-12 {
        return None;
    }
    let v2u = u - a[0];
    let v2t = t - a[1];
    let r = (v2u * v1t - v1u * v2t) / denom;
    let s = (v0u * v2t - v2u * v0t) / denom;
    if r >= -1e-6 && s >= -1e-6 && r + s <= 1.0 + 1e-6 {
        let w = a[2] + r * (c[2] - a[2]) + s * (b[2] - a[2]);
        Some(w)
    } else {
        None
    }
}

/// Fit an orthonormal patch frame from a connected set of face indices.
/// Plane offset `d` is anchored at `w_max` so every face in the patch lies at `w <= 0`.
pub fn fit_patch(mesh: &PosedMesh, faces: Vec<usize>, area: f64) -> Option<WallPatch> {
    if faces.is_empty() {
        return None;
    }
    let mut nx = 0.0;
    let mut ny = 0.0;
    let mut nz = 0.0;
    for &f in &faces {
        let a = mesh.face_areas[f].max(1e-6);
        let fnrm = mesh.face_normals[f];
        nx += fnrm[0] * a;
        ny += fnrm[1] * a;
        nz += fnrm[2] * a;
    }
    let nlen = (nx * nx + ny * ny + nz * nz).sqrt();
    if nlen < 1e-9 {
        return None;
    }
    let n = [nx / nlen, ny / nlen, nz / nlen];
    let h = n[0].hypot(n[1]);
    if h < 1e-6 {
        return None;
    }
    let nh = [n[0] / h, n[1] / h];
    let u = [-nh[1], nh[0]];
    let t = [-n[2] * nh[0], -n[2] * nh[1], h];

    // First find max projection along n so d anchors at the outermost face point (w <= 0).
    let mut d = f64::NEG_INFINITY;
    for &f in &faces {
        for v in &mesh.triangles[f] {
            let p = v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
            if p > d {
                d = p;
            }
        }
    }
    if !d.is_finite() {
        return None;
    }

    let mut tris = Vec::with_capacity(faces.len());
    let mut u0 = f64::INFINITY;
    let mut u1 = f64::NEG_INFINITY;
    let mut z0 = f64::INFINITY;
    let mut z1 = f64::NEG_INFINITY;
    for &f in &faces {
        let mut ptri = [[0.0; 3]; 3];
        for i in 0..3 {
            let v = mesh.triangles[f][i];
            let uu = v[0] * u[0] + v[1] * u[1];
            let tt = v[0] * t[0] + v[1] * t[1] + v[2] * t[2];
            let ww = v[0] * n[0] + v[1] * n[1] + v[2] * n[2] - d;
            ptri[i] = [uu, tt, ww];
            u0 = u0.min(uu);
            u1 = u1.max(uu);
            z0 = z0.min(v[2]);
            z1 = z1.max(v[2]);
        }
        tris.push(ptri);
    }

    Some(WallPatch {
        n,
        h,
        nh,
        u,
        t,
        d,
        u0,
        u1,
        z0,
        z1,
        faces,
        tris,
        area,
    })
}

/// Find flat/near-flat upright wall patches for Auto-Placement (`|nz| <= sin(30°)`).
pub fn find_wall_patches(mesh: &PosedMesh) -> Vec<WallPatch> {
    let n_faces = mesh.triangles.len();
    let lean_cut = sway_lean_cut();
    let agree_cos = AUTO_PATCH_AGREE_DEG.to_radians().cos();
    let mut seen = vec![false; n_faces];
    let mut patches = Vec::new();

    for seed in 0..n_faces {
        if seen[seed] || mesh.face_areas[seed] < 1e-6 {
            continue;
        }
        let sn = mesh.face_normals[seed];
        if sn[2].abs() > lean_cut {
            continue;
        }
        let sh = sn[0].hypot(sn[1]);
        if sh < 1e-6 {
            continue;
        }
        let seed_d = {
            let v = mesh.triangles[seed][0];
            v[0] * sn[0] + v[1] * sn[1] + v[2] * sn[2]
        };

        let mut faces = vec![seed];
        let mut queue = vec![seed];
        let mut total_area = mesh.face_areas[seed];
        seen[seed] = true;

        while let Some(f) = queue.pop() {
            for &g in mesh.adjacency.neighbors_of(f) {
                if seen[g] || mesh.face_areas[g] < 1e-6 {
                    continue;
                }
                let gn = mesh.face_normals[g];
                if gn[2].abs() > lean_cut {
                    continue;
                }
                let dot = gn[0] * sn[0] + gn[1] * sn[1] + gn[2] * sn[2];
                if dot < agree_cos {
                    continue;
                }
                let mut ok_flat = true;
                for v in &mesh.triangles[g] {
                    let dist = (v[0] * sn[0] + v[1] * sn[1] + v[2] * sn[2] - seed_d).abs();
                    if dist > AUTO_FLAT_TOL {
                        ok_flat = false;
                        break;
                    }
                }
                if !ok_flat {
                    continue;
                }
                seen[g] = true;
                faces.push(g);
                total_area += mesh.face_areas[g];
                queue.push(g);
            }
        }

        if let Some(patch) = fit_patch(mesh, faces, total_area) {
            if patch.u1 - patch.u0 >= 2.0 && patch.z1 - patch.z0 >= 4.0 {
                patches.push(patch);
            }
        }
    }

    patches
}

/// Trace a connected curved vertical strip around `click_point` on `face_index`,
/// kept within `±10 mm` of `uc` and `<= 50°` heading deviation, with NO flatness limit.
pub fn column_patch(
    mesh: &PosedMesh,
    face_index: usize,
    click_point: [f64; 3],
    mode: FinMode,
) -> Option<WallPatch> {
    if face_index >= mesh.triangles.len() {
        return None;
    }
    let sn = mesh.face_normals[face_index];
    let sh = sn[0].hypot(sn[1]);
    if sh < 1e-6 || !face_takes_mode(sn[2], mode) {
        return None;
    }
    let hx = sn[0] / sh;
    let hy = sn[1] / sh;
    let ux = -hy;
    let uy = hx;
    let uc = click_point[0] * ux + click_point[1] * uy;
    let agree_cut = COLUMN_AGREE_DEG.to_radians().cos();

    let n_faces = mesh.triangles.len();
    let mut seen = vec![false; n_faces];
    let mut faces = vec![face_index];
    let mut queue = vec![face_index];
    let mut total_area = mesh.face_areas[face_index];
    seen[face_index] = true;

    while let Some(f) = queue.pop() {
        for &g in mesh.adjacency.neighbors_of(f) {
            if seen[g] {
                continue;
            }
            seen[g] = true;
            let gn = mesh.face_normals[g];
            let gh = gn[0].hypot(gn[1]);
            if gh < 1e-6 || !face_takes_mode(gn[2], mode) {
                continue;
            }
            if (gn[0] * hx + gn[1] * hy) / gh < agree_cut {
                continue;
            }
            let tri = &mesh.triangles[g];
            let mut u_lo = f64::INFINITY;
            let mut u_hi = f64::NEG_INFINITY;
            for v in tri {
                let u = v[0] * ux + v[1] * uy;
                u_lo = u_lo.min(u);
                u_hi = u_hi.max(u);
            }
            if u_hi < uc - COLUMN_HALF_W || u_lo > uc + COLUMN_HALF_W {
                continue;
            }
            faces.push(g);
            total_area += mesh.face_areas[g];
            queue.push(g);
        }
    }

    fit_patch(mesh, faces, total_area)
}

/// Sutherland-Hodgman convex polygon clip against half-plane `f(p) >= 0`.
pub fn clip_poly<F>(poly: &[[f64; 3]], f: F) -> Vec<[f64; 3]>
where
    F: Fn([f64; 3]) -> f64,
{
    let n = poly.len();
    if n == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(n + 1);
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let da = f(a);
        let db = f(b);
        let a_in = da >= -1e-9;
        let b_in = db >= -1e-9;
        if a_in {
            out.push(a);
        }
        if a_in != b_in {
            let denom = da - db;
            if denom.abs() > 1e-12 {
                let t = (da / denom).clamp(0.0, 1.0);
                out.push([
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t,
                    a[2] + (b[2] - a[2]) * t,
                ]);
            }
        }
    }
    out
}

/// Part geometry near a manual fin's slab, bucketed in 1 mm Z bands (port of `swaycolumn.js` `partSlab`).
pub struct PartSlab {
    tris: Vec<[[f64; 3]; 3]>, // (u, z, w)
    buckets: Vec<Vec<usize>>,
    z_top: f64,
    reach: f64,
}

impl PartSlab {
    pub fn build(mesh: &PosedMesh, p: &WallPatch, uc: f64, half_max: f64, z_top: f64) -> Self {
        let reach = 80.0_f64;
        let mut xa = f64::INFINITY;
        let mut xb = f64::NEG_INFINITY;
        let mut ya = f64::INFINITY;
        let mut yb = f64::NEG_INFINITY;
        for &z in &[0.0, z_top] {
            let t = p.t_at_z(0.0, z);
            let cx = p.n[0] * p.d + p.u[0] * uc + p.t[0] * t;
            let cy = p.n[1] * p.d + p.u[1] * uc + p.t[1] * t;
            for &sg in &[-reach / p.h, reach / p.h] {
                for &uu in &[-half_max, half_max] {
                    let x = cx + p.nh[0] * sg + p.u[0] * uu;
                    let y = cy + p.nh[1] * sg + p.u[1] * uu;
                    xa = xa.min(x);
                    xb = xb.max(x);
                    ya = ya.min(y);
                    yb = yb.max(y);
                }
            }
        }

        let query = Aabb {
            min: [xa, ya, -0.5],
            max: [xb, yb, z_top + 0.5],
        };
        let mut candidates = Vec::new();
        mesh.bvh.query_aabb(&query, &mut candidates);

        let num_buckets = (z_top.floor().max(0.0) as usize) + 2;
        let mut buckets = vec![Vec::new(); num_buckets];
        let mut tris = Vec::new();

        for fi in candidates {
            let src = &mesh.triangles[fi];
            let mut q = [[0.0; 3]; 3];
            let mut u_lo = f64::INFINITY;
            let mut u_hi = f64::NEG_INFINITY;
            let mut z_lo = f64::INFINITY;
            let mut z_hi = f64::NEG_INFINITY;
            let mut w_lo = f64::INFINITY;
            let mut w_hi = f64::NEG_INFINITY;
            for i in 0..3 {
                let v = src[i];
                let uu = v[0] * p.u[0] + v[1] * p.u[1];
                let ww = v[0] * p.n[0] + v[1] * p.n[1] + v[2] * p.n[2] - p.d;
                q[i] = [uu, v[2], ww];
                u_lo = u_lo.min(uu);
                u_hi = u_hi.max(uu);
                z_lo = z_lo.min(v[2]);
                z_hi = z_hi.max(v[2]);
                w_lo = w_lo.min(ww);
                w_hi = w_hi.max(ww);
            }
            if u_hi < uc - half_max
                || u_lo > uc + half_max
                || w_hi < -reach
                || w_lo > reach
                || z_lo > z_top
            {
                continue;
            }
            let id = tris.len();
            tris.push(q);
            let b0 = z_lo.floor().max(0.0) as usize;
            let b1 = (z_hi.floor().max(0.0) as usize).min(num_buckets - 1);
            for bucket in &mut buckets[b0..=b1] {
                bucket.push(id);
            }
        }

        Self {
            tris,
            buckets,
            z_top,
            reach,
        }
    }

    /// Maximum `w` reached by any part triangle inside `[uc - half, uc + half] × [z_lo, z_hi]`.
    pub fn band_max_w(&self, uc: f64, half: f64, z_lo: f64, z_hi: f64) -> Option<f64> {
        if z_lo > self.z_top {
            return None;
        }
        let b0 = z_lo.floor().max(0.0) as usize;
        let b1 = (z_hi.floor().max(0.0) as usize).min(self.buckets.len() - 1);
        let mut seen = HashSet::new();
        let mut best = f64::NEG_INFINITY;
        for b in b0..=b1 {
            for &id in &self.buckets[b] {
                if !seen.insert(id) {
                    continue;
                }
                let t = &self.tris[id];
                let mut poly = vec![t[0], t[1], t[2]];
                poly = clip_poly(&poly, |q| q[0] - (uc - half));
                poly = clip_poly(&poly, |q| (uc + half) - q[0]);
                poly = clip_poly(&poly, |q| q[1] - z_lo);
                poly = clip_poly(&poly, |q| z_hi - q[1]);
                poly = clip_poly(&poly, |q| self.reach - q[2].abs());
                for q in poly {
                    if q[2] > best {
                        best = q[2];
                    }
                }
            }
        }
        if best.is_finite() {
            Some(best)
        } else {
            None
        }
    }
}
