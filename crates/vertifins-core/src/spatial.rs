use glam::DVec3;

use crate::mesh::{Aabb, PosedMesh, Tri};

#[derive(Debug, Clone, Copy)]
pub struct RayHit {
    pub face_index: usize,
    pub distance: f64,
    pub point: [f64; 3],
    pub normal: [f64; 3],
}

#[derive(Debug, Clone)]
struct BvhNode {
    aabb: Aabb,
    left: usize,
    right: usize,
    start: usize,
    count: usize,
}

#[derive(Debug, Clone)]
pub struct Bvh {
    nodes: Vec<BvhNode>,
    tri_indices: Vec<usize>,
}

const LEAF_MAX: usize = 8;

impl Bvh {
    pub fn build(triangles: &[Tri]) -> Self {
        let n = triangles.len();
        if n == 0 {
            return Self {
                nodes: Vec::new(),
                tri_indices: Vec::new(),
            };
        }
        let tri_aabbs: Vec<Aabb> = triangles.iter().map(Aabb::tri_aabb).collect();
        let tri_centers: Vec<[f64; 3]> = tri_aabbs.iter().map(Aabb::center).collect();
        let mut tri_indices: Vec<usize> = (0..n).collect();
        let mut nodes = Vec::with_capacity(n.max(1) * 2);
        build_node(&mut nodes, &mut tri_indices, &tri_aabbs, &tri_centers, 0, n);
        Self { nodes, tri_indices }
    }

    pub fn query_aabb(&self, box_query: &Aabb, out: &mut Vec<usize>) {
        out.clear();
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let node = &self.nodes[ni];
            if !node.aabb.intersects(box_query) {
                continue;
            }
            if node.count > 0 {
                out.extend_from_slice(&self.tri_indices[node.start..node.start + node.count]);
            } else {
                stack.push(node.left);
                stack.push(node.right);
            }
        }
    }

    pub fn raycast(&self, triangles: &[Tri], origin: [f64; 3], dir: [f64; 3]) -> Option<RayHit> {
        if self.nodes.is_empty() {
            return None;
        }
        let o = DVec3::from_array(origin);
        let d = DVec3::from_array(dir).normalize_or_zero();
        if d.length_squared() < 1e-12 {
            return None;
        }
        let inv = DVec3::new(
            if d.x.abs() > 1e-12 {
                1.0 / d.x
            } else {
                f64::INFINITY
            },
            if d.y.abs() > 1e-12 {
                1.0 / d.y
            } else {
                f64::INFINITY
            },
            if d.z.abs() > 1e-12 {
                1.0 / d.z
            } else {
                f64::INFINITY
            },
        );

        let mut best_t = f64::INFINITY;
        let mut best_face = None;
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let node = &self.nodes[ni];
            if !ray_aabb(&node.aabb, origin, [inv.x, inv.y, inv.z], best_t) {
                continue;
            }
            if node.count > 0 {
                for &fi in &self.tri_indices[node.start..node.start + node.count] {
                    if let Some(t) = ray_triangle(o, d, &triangles[fi]) {
                        if t > 1e-6 && t < best_t {
                            best_t = t;
                            best_face = Some(fi);
                        }
                    }
                }
            } else {
                stack.push(node.left);
                stack.push(node.right);
            }
        }

        best_face.map(|fi| {
            let tri = &triangles[fi];
            let a = DVec3::from_array(tri[0]);
            let b = DVec3::from_array(tri[1]);
            let c = DVec3::from_array(tri[2]);
            let n = (b - a).cross(c - a).normalize_or_zero();
            let hit = o + d * best_t;
            RayHit {
                face_index: fi,
                distance: best_t,
                point: hit.to_array(),
                normal: n.to_array(),
            }
        })
    }

    /// Collect all hit distances `t > 0` along a ray for parity testing.
    fn raycast_all_distances(
        &self,
        triangles: &[Tri],
        origin: [f64; 3],
        dir: DVec3,
        hits: &mut Vec<f64>,
    ) {
        hits.clear();
        if self.nodes.is_empty() {
            return;
        }
        let o = DVec3::from_array(origin);
        let inv = [
            if dir.x.abs() > 1e-12 {
                1.0 / dir.x
            } else {
                f64::INFINITY
            },
            if dir.y.abs() > 1e-12 {
                1.0 / dir.y
            } else {
                f64::INFINITY
            },
            if dir.z.abs() > 1e-12 {
                1.0 / dir.z
            } else {
                f64::INFINITY
            },
        ];
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let node = &self.nodes[ni];
            if !ray_aabb(&node.aabb, origin, inv, f64::INFINITY) {
                continue;
            }
            if node.count > 0 {
                for &fi in &self.tri_indices[node.start..node.start + node.count] {
                    if let Some(t) = ray_triangle_twosided(o, dir, &triangles[fi]) {
                        if t > 1e-7 {
                            hits.push(t);
                        }
                    }
                }
            } else {
                stack.push(node.left);
                stack.push(node.right);
            }
        }
    }
}

fn build_node(
    nodes: &mut Vec<BvhNode>,
    tri_indices: &mut [usize],
    tri_aabbs: &[Aabb],
    tri_centers: &[[f64; 3]],
    start: usize,
    end: usize,
) -> usize {
    let node_idx = nodes.len();
    let mut aabb = Aabb::empty();
    let mut center_aabb = Aabb::empty();
    for &ti in &tri_indices[start..end] {
        aabb.include_aabb(&tri_aabbs[ti]);
        center_aabb.include(tri_centers[ti]);
    }
    let count = end - start;
    nodes.push(BvhNode {
        aabb,
        left: 0,
        right: 0,
        start,
        count,
    });
    if count <= LEAF_MAX {
        return node_idx;
    }

    let csize = center_aabb.size();
    let axis = if csize[0] >= csize[1] && csize[0] >= csize[2] {
        0
    } else if csize[1] >= csize[2] {
        1
    } else {
        2
    };
    if csize[axis] <= 1e-9 {
        return node_idx;
    }
    let mid = start + count / 2;
    tri_indices[start..end].select_nth_unstable_by(mid - start, |&a, &b| {
        tri_centers[a][axis]
            .partial_cmp(&tri_centers[b][axis])
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let left = build_node(nodes, tri_indices, tri_aabbs, tri_centers, start, mid);
    let right = build_node(nodes, tri_indices, tri_aabbs, tri_centers, mid, end);
    nodes[node_idx].left = left;
    nodes[node_idx].right = right;
    nodes[node_idx].count = 0;
    node_idx
}

#[inline]
fn ray_aabb(aabb: &Aabb, origin: [f64; 3], inv: [f64; 3], max_t: f64) -> bool {
    let mut tmin = 0.0_f64;
    let mut tmax = max_t;
    for i in 0..3 {
        if inv[i].is_finite() {
            let t0 = (aabb.min[i] - origin[i]) * inv[i];
            let t1 = (aabb.max[i] - origin[i]) * inv[i];
            let (lo, hi) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
            tmin = tmin.max(lo);
            tmax = tmax.min(hi);
            if tmin > tmax {
                return false;
            }
        } else if origin[i] < aabb.min[i] || origin[i] > aabb.max[i] {
            return false;
        }
    }
    tmax >= 0.0
}

#[inline]
fn ray_triangle(origin: DVec3, dir: DVec3, tri: &Tri) -> Option<f64> {
    ray_triangle_twosided(origin, dir, tri)
}

#[inline]
fn ray_triangle_twosided(origin: DVec3, dir: DVec3, tri: &Tri) -> Option<f64> {
    let v0 = DVec3::from_array(tri[0]);
    let v1 = DVec3::from_array(tri[1]);
    let v2 = DVec3::from_array(tri[2]);
    let e1 = v1 - v0;
    let e2 = v2 - v0;
    let h = dir.cross(e2);
    let a = e1.dot(h);
    if a.abs() < 1e-12 {
        return None;
    }
    let f = 1.0 / a;
    let s = origin - v0;
    let u = f * s.dot(h);
    if !(-1e-9..=1.0 + 1e-9).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = f * dir.dot(q);
    if v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    let t = f * e2.dot(q);
    if t > 1e-7 {
        Some(t)
    } else {
        None
    }
}

/// Multi-ray parity containment test with coincident hit deduplication
/// so rays grazing tessellation seams never produce false inside/outside flips.
pub fn inside_part(mesh: &PosedMesh, pt: [f64; 3]) -> bool {
    let b = &mesh.aabb;
    if !b.is_valid()
        || pt[0] < b.min[0] - 1e-6
        || pt[0] > b.max[0] + 1e-6
        || pt[1] < b.min[1] - 1e-6
        || pt[1] > b.max[1] + 1e-6
        || pt[2] < b.min[2] - 1e-6
        || pt[2] > b.max[2] + 1e-6
    {
        return false;
    }
    let dirs = [
        DVec3::new(0.8671, 0.3127, 0.3881).normalize(),
        DVec3::new(-0.4139, 0.8513, 0.3226).normalize(),
        DVec3::new(0.2417, -0.5261, 0.8154).normalize(),
    ];
    let mut hits = Vec::with_capacity(16);
    let mut inside_votes = 0usize;
    for dir in dirs {
        mesh.bvh
            .raycast_all_distances(&mesh.triangles, pt, dir, &mut hits);
        hits.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut unique = 0usize;
        let mut last = -1.0_f64;
        for &d in &hits {
            if last < 0.0 || (d - last) > 1e-5 {
                unique += 1;
                last = d;
            }
        }
        if unique % 2 == 1 {
            inside_votes += 1;
        }
    }
    inside_votes >= 2
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KissResult {
    pub bot: [f64; 2], // [left, right]
    pub top: [f64; 2], // [left, right]
}

/// Port of support-fins `kissEnds` (web/kiss.js): finds where each of the 4 tine corners
/// first hits solid part geometry along `(ax, ay)` so the tine stops at the surface minus
/// `contact_offset` (-0.01 mm overlap) instead of piercing through thin walls.
#[allow(clippy::too_many_arguments)]
pub fn kiss_ends(
    mesh: &PosedMesh,
    ox: f64,
    oy: f64,
    ax: f64,
    ay: f64,
    zb: f64,
    zt: f64,
    half: f64,
    back: f64,
    reach: f64,
    contact_offset: f64,
) -> KissResult {
    const TRIM_MIN: f64 = 0.05;
    const TRIM_Z: f64 = 0.01;
    const STEP: f64 = 0.1;

    let contact = contact_offset.clamp(-1.0, 0.5);
    let lo0 = -back + TRIM_MIN;
    let far = (2.0 * reach).max(-contact + 0.5);

    let probe = |s: f64, z: f64| -> f64 {
        let px = ox - ay * s;
        let py = oy + ax * s;
        let is_in = |d: f64| inside_part(mesh, [px + ax * d, py + ay * d, z]);
        let bisect = |mut lo: f64, mut hi: f64, n: usize| -> f64 {
            for _ in 0..n {
                let mid = 0.5 * (lo + hi);
                if is_in(mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            hi
        };
        let clamp_into_wall = |entry: f64| -> f64 {
            let target = entry - contact;
            if contact >= 0.0 || is_in(target) {
                return target;
            }
            // Wall is thinner than requested inward overlap: bisect to wall exit and stop at 45%.
            let mut lo = entry;
            let mut hi = target;
            for _ in 0..10 {
                let mid = 0.5 * (lo + hi);
                if is_in(mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let wall_t = (lo - entry).max(0.0);
            entry + (wall_t * 0.45).clamp(0.02, -contact)
        };

        let hi = if is_in(far) {
            Some(far)
        } else if is_in(reach) {
            Some(reach)
        } else {
            None
        };
        if hi.is_some() && is_in(lo0) {
            return lo0;
        }
        let e = hi.map_or(reach, |h| bisect(lo0, h, 14));
        let mut prev = lo0;
        let mut d = lo0 + STEP;
        while d < e - STEP * 0.5 {
            if is_in(d) {
                return if prev == lo0 && is_in(lo0) {
                    lo0
                } else {
                    clamp_into_wall(bisect(prev, d, 10))
                };
            }
            prev = d;
            d += STEP;
        }
        match hi {
            Some(_) => clamp_into_wall(e),
            None => reach,
        }
    };

    let dz_inner = (zt - zb - 2.0 * TRIM_Z).max(1e-4);
    let k = TRIM_Z / dz_inner;
    let side = |s: f64| -> [f64; 2] {
        let b = probe(s, zb + TRIM_Z);
        let t = probe(s, zt - TRIM_Z);
        let clamp = |e: f64| e.clamp(lo0, far);
        [clamp(b + (b - t) * k), clamp(t + (t - b) * k)]
    };

    let l = side(-half);
    let r = side(half);
    KissResult {
        bot: [l[0], r[0]],
        top: [l[1], r[1]],
    }
}
