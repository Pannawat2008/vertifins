use std::collections::HashMap;

use glam::{DMat3, DQuat, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::spatial::Bvh;

pub type Tri = [[f64; 3]; 3];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    pub fn empty() -> Self {
        Self {
            min: [f64::INFINITY; 3],
            max: [f64::NEG_INFINITY; 3],
        }
    }

    pub fn from_points(pts: &[[f64; 3]]) -> Self {
        let mut b = Self::empty();
        for p in pts {
            b.include(*p);
        }
        b
    }

    pub fn include(&mut self, p: [f64; 3]) {
        for i in 0..3 {
            if p[i] < self.min[i] {
                self.min[i] = p[i];
            }
            if p[i] > self.max[i] {
                self.max[i] = p[i];
            }
        }
    }

    pub fn include_aabb(&mut self, other: &Aabb) {
        self.include(other.min);
        self.include(other.max);
    }

    pub fn tri_aabb(t: &Tri) -> Self {
        let mut b = Self::empty();
        b.include(t[0]);
        b.include(t[1]);
        b.include(t[2]);
        b
    }

    pub fn size(&self) -> [f64; 3] {
        if !self.is_valid() {
            return [0.0; 3];
        }
        [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ]
    }

    pub fn center(&self) -> [f64; 3] {
        [
            0.5 * (self.min[0] + self.max[0]),
            0.5 * (self.min[1] + self.max[1]),
            0.5 * (self.min[2] + self.max[2]),
        ]
    }

    pub fn is_valid(&self) -> bool {
        self.min[0].is_finite() && self.max[0].is_finite()
    }

    pub fn intersects(&self, other: &Aabb) -> bool {
        self.min[0] <= other.max[0]
            && self.max[0] >= other.min[0]
            && self.min[1] <= other.max[1]
            && self.max[1] >= other.min[1]
            && self.min[2] <= other.max[2]
            && self.max[2] >= other.min[2]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mesh {
    pub name: String,
    pub triangles: Vec<Tri>,
}

impl Mesh {
    pub fn new(name: impl Into<String>, triangles: Vec<Tri>) -> Self {
        Self {
            name: name.into(),
            triangles,
        }
    }

    pub fn from_flat_f32(
        name: impl Into<String>,
        positions: &[f32],
    ) -> Result<Self, crate::io::IoError> {
        let mut triangles = Vec::with_capacity(positions.len() / 9);
        for chunk in positions.as_chunks::<9>().0 {
            let tri: Tri = [
                [chunk[0] as f64, chunk[1] as f64, chunk[2] as f64],
                [chunk[3] as f64, chunk[4] as f64, chunk[5] as f64],
                [chunk[6] as f64, chunk[7] as f64, chunk[8] as f64],
            ];
            let finite = tri.iter().all(|v| v.iter().all(|c| c.is_finite()));
            if finite && tri_normal_and_area(&tri).1 > 1e-12 {
                triangles.push(tri);
            }
        }
        if triangles.is_empty() {
            return Err(crate::io::IoError::EmptyMesh);
        }
        let mut mesh = Self::new(name, triangles);
        mesh.ensure_outward_winding();
        Ok(mesh)
    }

    pub fn from_flat_f64(
        name: impl Into<String>,
        positions: &[f64],
    ) -> Result<Self, crate::io::IoError> {
        let mut triangles = Vec::with_capacity(positions.len() / 9);
        for chunk in positions.as_chunks::<9>().0 {
            let tri: Tri = [
                [chunk[0], chunk[1], chunk[2]],
                [chunk[3], chunk[4], chunk[5]],
                [chunk[6], chunk[7], chunk[8]],
            ];
            let finite = tri.iter().all(|v| v.iter().all(|c| c.is_finite()));
            if finite && tri_normal_and_area(&tri).1 > 1e-12 {
                triangles.push(tri);
            }
        }
        if triangles.is_empty() {
            return Err(crate::io::IoError::EmptyMesh);
        }
        let mut mesh = Self::new(name, triangles);
        mesh.ensure_outward_winding();
        Ok(mesh)
    }

    pub fn ensure_outward_winding(&mut self) {
        if signed_volume(&self.triangles) < 0.0 {
            for t in &mut self.triangles {
                t.swap(1, 2);
            }
        }
    }

    pub fn aabb(&self) -> Aabb {
        let mut b = Aabb::empty();
        for t in &self.triangles {
            b.include(t[0]);
            b.include(t[1]);
            b.include(t[2]);
        }
        b
    }

    pub fn face_count(&self) -> usize {
        self.triangles.len()
    }
}

/// Orientation pose relative to the imported mesh frame.
/// `base_quat` stores any lay-flat alignment; `rot_deg` applies incremental X/Y/Z Euler rotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransformPose {
    pub rot_deg: [f64; 3],
    pub base_quat: [f64; 4],
}

impl Default for TransformPose {
    fn default() -> Self {
        Self {
            rot_deg: [0.0, 0.0, 0.0],
            base_quat: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

impl TransformPose {
    pub fn rotation_matrix(&self) -> DMat3 {
        let bq = DQuat::from_xyzw(
            self.base_quat[0],
            self.base_quat[1],
            self.base_quat[2],
            self.base_quat[3],
        )
        .normalize();
        let eq = DQuat::from_euler(
            EulerRot::XYZ,
            self.rot_deg[0].to_radians(),
            self.rot_deg[1].to_radians(),
            self.rot_deg[2].to_radians(),
        );
        DMat3::from_quat((eq * bq).normalize())
    }

    pub fn rotate_axis_90(&mut self, axis: usize, sign: f64) {
        self.rot_deg[axis] = wrap_deg(self.rot_deg[axis] + sign * 90.0);
    }

    /// Orient the pose so the given *posed* face normal points straight down `(0, 0, -1)`.
    pub fn lay_flat_on_posed_normal(&mut self, posed_normal: [f64; 3]) {
        let n = DVec3::from_array(posed_normal).normalize_or_zero();
        if n.length_squared() < 1e-6 {
            return;
        }
        let target = DVec3::new(0.0, 0.0, -1.0);
        let delta = DQuat::from_rotation_arc(n, target);
        let current = DQuat::from_mat3(&self.rotation_matrix());
        let combined = (delta * current).normalize();
        self.base_quat = combined.to_array();
        self.rot_deg = [0.0, 0.0, 0.0];
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

fn wrap_deg(a: f64) -> f64 {
    let mut v = a % 360.0;
    if v > 180.0 {
        v -= 360.0;
    } else if v < -180.0 {
        v += 360.0;
    }
    if v.abs() < 1e-9 {
        0.0
    } else {
        v
    }
}

/// Vertex-welded face adjacency graph (CSR format) for non-indexed triangle soups.
#[derive(Debug, Clone)]
pub struct FaceAdjacency {
    pub starts: Vec<usize>,
    pub neighbors: Vec<usize>,
}

impl FaceAdjacency {
    pub fn build(triangles: &[Tri]) -> Self {
        let n = triangles.len();
        let quantize = |p: [f64; 3]| -> (i64, i64, i64) {
            (
                (p[0] * 1e5).round() as i64,
                (p[1] * 1e5).round() as i64,
                (p[2] * 1e5).round() as i64,
            )
        };
        let mut vid_map: HashMap<(i64, i64, i64), u32> = HashMap::with_capacity(n);
        let mut next_vid: u32 = 0;
        let mut edge_faces: HashMap<(u32, u32), Vec<usize>> = HashMap::with_capacity(n * 2);

        let mut get_vid = |p: [f64; 3]| -> u32 {
            let k = quantize(p);
            if let Some(&id) = vid_map.get(&k) {
                id
            } else {
                let id = next_vid;
                next_vid += 1;
                vid_map.insert(k, id);
                id
            }
        };

        for (fi, tri) in triangles.iter().enumerate() {
            let v0 = get_vid(tri[0]);
            let v1 = get_vid(tri[1]);
            let v2 = get_vid(tri[2]);
            for (a, b) in [(v0, v1), (v1, v2), (v2, v0)] {
                if a == b {
                    continue;
                }
                let key = if a < b { (a, b) } else { (b, a) };
                edge_faces.entry(key).or_default().push(fi);
            }
        }

        let mut adj_lists: Vec<Vec<usize>> = vec![Vec::new(); n];
        for faces in edge_faces.values() {
            if faces.len() < 2 {
                continue;
            }
            for &a in faces {
                for &b in faces {
                    if a != b && !adj_lists[a].contains(&b) {
                        adj_lists[a].push(b);
                    }
                }
            }
        }

        let mut starts = Vec::with_capacity(n + 1);
        let mut neighbors = Vec::new();
        starts.push(0);
        for list in adj_lists {
            neighbors.extend(list);
            starts.push(neighbors.len());
        }
        Self { starts, neighbors }
    }

    pub fn neighbors_of(&self, face: usize) -> &[usize] {
        &self.neighbors[self.starts[face]..self.starts[face + 1]]
    }
}

/// Posed, bed-seated Z-up millimeter mesh with cached normals, areas, adjacency, and BVH.
#[derive(Debug, Clone)]
pub struct PosedMesh {
    pub name: String,
    pub triangles: Vec<Tri>,
    pub face_normals: Vec<[f64; 3]>,
    pub face_areas: Vec<f64>,
    pub aabb: Aabb,
    pub offset: [f64; 3],
    pub adjacency: FaceAdjacency,
    pub bvh: Bvh,
}

impl PosedMesh {
    pub fn from_mesh(mesh: &Mesh, pose: &TransformPose) -> Self {
        let rot = pose.rotation_matrix();
        let mut rotated = Vec::with_capacity(mesh.triangles.len());
        let mut raw_aabb = Aabb::empty();

        for t in &mesh.triangles {
            let mut rt = [[0.0; 3]; 3];
            for i in 0..3 {
                let v = rot * DVec3::from_array(t[i]);
                let arr = v.to_array();
                rt[i] = arr;
                raw_aabb.include(arr);
            }
            rotated.push(rt);
        }

        let offset = if raw_aabb.is_valid() {
            [
                -0.5 * (raw_aabb.min[0] + raw_aabb.max[0]),
                -0.5 * (raw_aabb.min[1] + raw_aabb.max[1]),
                -raw_aabb.min[2],
            ]
        } else {
            [0.0; 3]
        };

        let mut triangles = Vec::with_capacity(rotated.len());
        let mut face_normals = Vec::with_capacity(rotated.len());
        let mut face_areas = Vec::with_capacity(rotated.len());
        let mut aabb = Aabb::empty();

        for rt in rotated {
            let t = [
                [
                    rt[0][0] + offset[0],
                    rt[0][1] + offset[1],
                    rt[0][2] + offset[2],
                ],
                [
                    rt[1][0] + offset[0],
                    rt[1][1] + offset[1],
                    rt[1][2] + offset[2],
                ],
                [
                    rt[2][0] + offset[0],
                    rt[2][1] + offset[1],
                    rt[2][2] + offset[2],
                ],
            ];
            let (n, area) = tri_normal_and_area(&t);
            aabb.include(t[0]);
            aabb.include(t[1]);
            aabb.include(t[2]);
            triangles.push(t);
            face_normals.push(n);
            face_areas.push(area);
        }

        let adjacency = FaceAdjacency::build(&triangles);
        let bvh = Bvh::build(&triangles);

        Self {
            name: mesh.name.clone(),
            triangles,
            face_normals,
            face_areas,
            aabb,
            offset,
            adjacency,
            bvh,
        }
    }

    /// Build a posed mesh from triangles already transformed into OrcaSlicer's print/world frame.
    /// Centers XY at `(0, 0)` and keeps bed-relative Z when `keep_z_if_on_bed && min_z <= 0.05`.
    pub fn from_prealigned_mesh(mesh: &Mesh, keep_z_if_on_bed: bool) -> Self {
        let raw_aabb = mesh.aabb();
        let offset = if raw_aabb.is_valid() {
            let oz = if keep_z_if_on_bed && raw_aabb.min[2] <= 0.05 {
                0.0
            } else {
                -raw_aabb.min[2]
            };
            [
                -0.5 * (raw_aabb.min[0] + raw_aabb.max[0]),
                -0.5 * (raw_aabb.min[1] + raw_aabb.max[1]),
                oz,
            ]
        } else {
            [0.0; 3]
        };

        let triangles = shift_tris(&mesh.triangles, offset);
        let mut face_normals = Vec::with_capacity(triangles.len());
        let mut face_areas = Vec::with_capacity(triangles.len());
        let mut aabb = Aabb::empty();
        for t in &triangles {
            let (n, area) = tri_normal_and_area(t);
            aabb.include(t[0]);
            aabb.include(t[1]);
            aabb.include(t[2]);
            face_normals.push(n);
            face_areas.push(area);
        }

        let adjacency = FaceAdjacency::build(&triangles);
        let bvh = Bvh::build(&triangles);

        Self {
            name: mesh.name.clone(),
            triangles,
            face_normals,
            face_areas,
            aabb,
            offset,
            adjacency,
            bvh,
        }
    }

    pub fn height(&self) -> f64 {
        if self.aabb.is_valid() {
            self.aabb.max[2]
        } else {
            0.0
        }
    }

    pub fn flat_positions_f32(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.triangles.len() * 9);
        for t in &self.triangles {
            for v in t {
                out.push(v[0] as f32);
                out.push(v[1] as f32);
                out.push(v[2] as f32);
            }
        }
        out
    }

    /// Wall-eligibility vertex colors (RGB f32 per vertex) for visual inspection:
    /// upright `<= 30°` gets subtle teal-cyan, upward leaning `30°..45°` gets indigo-violet.
    pub fn wall_overlay_colors_f32(&self) -> Vec<f32> {
        let upright_cut = 30.0_f64.to_radians().sin();
        let back_cut = 45.0_f64.to_radians().sin() + 1e-6;
        let mut out = Vec::with_capacity(self.triangles.len() * 9);
        for n in &self.face_normals {
            let nz = n[2];
            let rgb = if nz.abs() <= upright_cut {
                [0.18_f32, 0.72, 0.68] // teal upright wall (Sway & Anchor eligible)
            } else if nz > upright_cut && nz <= back_cut {
                [0.44_f32, 0.48, 0.92] // indigo leaning back (Anchor eligible)
            } else if nz < -upright_cut {
                [0.72_f32, 0.32, 0.28] // muted overhang underside
            } else {
                [0.54_f32, 0.58, 0.64] // neutral top face
            };
            for _ in 0..3 {
                out.extend_from_slice(&rgb);
            }
        }
        out
    }
}

/// Translate every vertex of `tris` by `delta`.
pub fn shift_tris(tris: &[Tri], delta: [f64; 3]) -> Vec<Tri> {
    tris.iter()
        .map(|t| {
            [
                [t[0][0] + delta[0], t[0][1] + delta[1], t[0][2] + delta[2]],
                [t[1][0] + delta[0], t[1][1] + delta[1], t[1][2] + delta[2]],
                [t[2][0] + delta[0], t[2][1] + delta[1], t[2][2] + delta[2]],
            ]
        })
        .collect()
}

pub fn tri_normal_and_area(t: &Tri) -> ([f64; 3], f64) {
    let a = DVec3::from_array(t[0]);
    let b = DVec3::from_array(t[1]);
    let c = DVec3::from_array(t[2]);
    let cross = (b - a).cross(c - a);
    let len = cross.length();
    if len <= 1e-12 {
        ([0.0, 0.0, 0.0], 0.0)
    } else {
        ((cross / len).to_array(), 0.5 * len)
    }
}

pub fn signed_volume(tris: &[Tri]) -> f64 {
    let mut sum = 0.0;
    for t in tris {
        let a = t[0];
        let b = t[1];
        let c = t[2];
        sum += a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
    sum / 6.0
}

pub fn push_closed_solid(local: &mut Vec<Tri>, out: &mut Vec<Tri>) {
    if signed_volume(local) < 0.0 {
        for t in local.iter_mut() {
            t.swap(1, 2);
        }
    }
    out.append(local);
}

/// Extrude a convex 2D polygon `poly` from `c = lo` to `c = hi` through mapping `map(a, b, c)`.
pub fn extrude_prism<F>(poly: &[[f64; 2]], lo: f64, hi: f64, map: F, out: &mut Vec<Tri>)
where
    F: Fn(f64, f64, f64) -> [f64; 3],
{
    let n = poly.len();
    if n < 3 {
        return;
    }
    let low: Vec<[f64; 3]> = poly.iter().map(|p| map(p[0], p[1], lo)).collect();
    let high: Vec<[f64; 3]> = poly.iter().map(|p| map(p[0], p[1], hi)).collect();
    let mut local = Vec::with_capacity(n * 4 - 4);
    for i in 0..n {
        let j = (i + 1) % n;
        local.push([low[i], low[j], high[j]]);
        local.push([low[i], high[j], high[i]]);
    }
    for i in 1..(n - 1) {
        local.push([high[0], high[i], high[i + 1]]);
        local.push([low[0], low[i + 1], low[i]]);
    }
    push_closed_solid(&mut local, out);
}

/// Closed loft through a stack of 4-vertex quad rings (e.g. banded vertical rib body).
pub fn ribbon_solid(rings: &[[[f64; 3]; 4]], out: &mut Vec<Tri>) {
    if rings.len() < 2 {
        return;
    }
    let mut local = Vec::with_capacity((rings.len() - 1) * 8 + 4);
    for w in rings.windows(2) {
        let a = &w[0];
        let b = &w[1];
        for i in 0..4 {
            let j = (i + 1) % 4;
            local.push([a[i], a[j], b[j]]);
            local.push([a[i], b[j], b[i]]);
        }
    }
    let bot = &rings[0];
    let top = &rings[rings.len() - 1];
    local.push([bot[0], bot[2], bot[1]]);
    local.push([bot[0], bot[3], bot[2]]);
    local.push([top[0], top[1], top[2]]);
    local.push([top[0], top[2], top[3]]);
    push_closed_solid(&mut local, out);
}

/// Loft a 4-vertex bottom outline to a 4-vertex top outline between `zb` and `zt`.
pub fn loft_quad<F>(
    bot: &[[f64; 2]; 4],
    top: &[[f64; 2]; 4],
    zb: f64,
    zt: f64,
    map: F,
    out: &mut Vec<Tri>,
) where
    F: Fn(f64, f64, f64) -> [f64; 3],
{
    let b: [[f64; 3]; 4] = [
        map(bot[0][0], bot[0][1], zb),
        map(bot[1][0], bot[1][1], zb),
        map(bot[2][0], bot[2][1], zb),
        map(bot[3][0], bot[3][1], zb),
    ];
    let t: [[f64; 3]; 4] = [
        map(top[0][0], top[0][1], zt),
        map(top[1][0], top[1][1], zt),
        map(top[2][0], top[2][1], zt),
        map(top[3][0], top[3][1], zt),
    ];
    ribbon_solid(&[b, t], out);
}

/// Round corners of a convex 2D polygon strictly inside its original envelope.
pub fn rounded_polygon(poly: &[[f64; 2]], radius: f64) -> Vec<[f64; 2]> {
    let n = poly.len();
    if n < 3 || radius <= 0.05 {
        return poly.to_vec();
    }
    let segs_per_corner = 5usize;
    let mut out = Vec::with_capacity(n * (segs_per_corner + 1));
    for i in 0..n {
        let prev = poly[(i + n - 1) % n];
        let curr = poly[i];
        let next = poly[(i + 1) % n];
        let d1x = prev[0] - curr[0];
        let d1y = prev[1] - curr[1];
        let d2x = next[0] - curr[0];
        let d2y = next[1] - curr[1];
        let l1 = d1x.hypot(d1y);
        let l2 = d2x.hypot(d2y);
        if l1 < 1e-6 || l2 < 1e-6 {
            out.push(curr);
            continue;
        }
        let u1 = [d1x / l1, d1y / l1];
        let u2 = [d2x / l2, d2y / l2];
        let dot = (u1[0] * u2[0] + u1[1] * u2[1]).clamp(-0.999, 0.999);
        let half_ang = 0.5 * dot.acos();
        let tan_half = half_ang.tan();
        if tan_half <= 1e-6 {
            out.push(curr);
            continue;
        }
        let max_trim = 0.45 * l1.min(l2);
        let trim = (radius / tan_half).min(max_trim);
        let r = trim * tan_half;
        let bis_x = u1[0] + u2[0];
        let bis_y = u1[1] + u2[1];
        let bis_len = bis_x.hypot(bis_y);
        if bis_len < 1e-6 {
            out.push(curr);
            continue;
        }
        let center_dist = r / half_ang.sin().max(1e-6);
        let cx = curr[0] + bis_x / bis_len * center_dist;
        let cy = curr[1] + bis_y / bis_len * center_dist;
        let p1 = [curr[0] + u1[0] * trim, curr[1] + u1[1] * trim];
        let p2 = [curr[0] + u2[0] * trim, curr[1] + u2[1] * trim];
        let a1 = (p1[1] - cy).atan2(p1[0] - cx);
        let a2 = (p2[1] - cy).atan2(p2[0] - cx);
        let mut da = a2 - a1;
        while da > std::f64::consts::PI {
            da -= 2.0 * std::f64::consts::PI;
        }
        while da < -std::f64::consts::PI {
            da += 2.0 * std::f64::consts::PI;
        }
        for s in 0..=segs_per_corner {
            let ang = a1 + da * (s as f64 / segs_per_corner as f64);
            out.push([cx + r * ang.cos(), cy + r * ang.sin()]);
        }
    }
    out
}

pub fn tris_to_flat_f32(tris: &[Tri]) -> Vec<f32> {
    let mut out = Vec::with_capacity(tris.len() * 9);
    for t in tris {
        for v in t {
            out.push(v[0] as f32);
            out.push(v[1] as f32);
            out.push(v[2] as f32);
        }
    }
    out
}
