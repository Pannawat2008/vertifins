use crate::mesh::{push_closed_solid, Mesh, Tri};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

const CATALOG: [SampleInfo; 5] = [
    SampleInfo {
        id: "tall-blade",
        label: "Tall Slender Blade",
        description: "180 × 42 × 7 mm tapered vertical blade — classic nozzle-drag sway risk",
    },
    SampleInfo {
        id: "fence-cap",
        label: "Gabled Fence-Post Cap",
        description: "220 mm tall hollow thin-walled architectural cap with gabled top",
    },
    SampleInfo {
        id: "leaning-bracket",
        label: "Leaning 30° Bracket",
        description: "130 mm arm leaning 30° — ideal for Anchor fins on its upward back",
    },
    SampleInfo {
        id: "curved-tower",
        label: "Curved Tapered Tower",
        description: "160 mm S-curved sculptural column — showcases 1 mm Z-banded contouring",
    },
    SampleInfo {
        id: "narrow-obelisk",
        label: "Narrow-Base Obelisk",
        description: "140 mm spire on a tiny 14 × 14 mm foot — base Doorstop + Sway combo",
    },
];

pub fn sample_catalog() -> &'static [SampleInfo] {
    &CATALOG
}

pub fn sample_by_id(id: &str) -> Option<Mesh> {
    let mut mesh = match id {
        "tall-blade" => tall_slender_blade(),
        "fence-cap" => gabled_fence_post_cap(),
        "leaning-bracket" => leaning_bracket(),
        "curved-tower" => curved_tapered_tower(),
        "narrow-obelisk" => narrow_base_obelisk(),
        _ => return None,
    };
    mesh.ensure_outward_winding();
    Some(mesh)
}

fn loft_closed_rings(rings: &[Vec<[f64; 3]>], out: &mut Vec<Tri>) {
    let mut local = Vec::new();
    let m = rings[0].len();
    for pair in rings.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        for i in 0..m {
            let j = (i + 1) % m;
            local.push([a[i], a[j], b[j]]);
            local.push([a[i], b[j], b[i]]);
        }
    }
    // Bottom cap (fan around centroid).
    let bot = &rings[0];
    let bc = centroid(bot);
    for i in 0..m {
        let j = (i + 1) % m;
        local.push([bc, bot[j], bot[i]]);
    }
    // Top cap.
    let top = &rings[rings.len() - 1];
    let tc = centroid(top);
    for i in 0..m {
        let j = (i + 1) % m;
        local.push([tc, top[i], top[j]]);
    }
    push_closed_solid(&mut local, out);
}

fn centroid(pts: &[[f64; 3]]) -> [f64; 3] {
    let n = pts.len() as f64;
    let mut s = [0.0; 3];
    for p in pts {
        s[0] += p[0];
        s[1] += p[1];
        s[2] += p[2];
    }
    [s[0] / n, s[1] / n, s[2] / n]
}

fn add_box(min: [f64; 3], max: [f64; 3], out: &mut Vec<Tri>) {
    let p = [
        [min[0], min[1], min[2]],
        [max[0], min[1], min[2]],
        [max[0], max[1], min[2]],
        [min[0], max[1], min[2]],
        [min[0], min[1], max[2]],
        [max[0], min[1], max[2]],
        [max[0], max[1], max[2]],
        [min[0], max[1], max[2]],
    ];
    let faces = [
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    let mut local: Vec<Tri> = faces.iter().map(|f| [p[f[0]], p[f[1]], p[f[2]]]).collect();
    push_closed_solid(&mut local, out);
}

/// 180 mm tall × 42 mm wide × 7 mm thin blade with gentle bevelled edges and wide flat faces.
fn tall_slender_blade() -> Mesh {
    let h = 180.0;
    let half_w = 21.0;
    let half_t = 3.5;
    let levels = 18usize;
    let mut rings = Vec::with_capacity(levels + 1);
    for i in 0..=levels {
        let f = i as f64 / levels as f64;
        let z = f * h;
        let taper = 1.0 - 0.14 * f;
        let w = half_w * taper;
        let t = half_t * (1.0 - 0.10 * f);
        let bev = 1.2;
        rings.push(vec![
            [-w + bev, -t, z],
            [w - bev, -t, z],
            [w, -t + bev, z],
            [w, t - bev, z],
            [w - bev, t, z],
            [-w + bev, t, z],
            [-w, t - bev, z],
            [-w, -t + bev, z],
        ]);
    }
    let mut tris = Vec::new();
    loft_closed_rings(&rings, &mut tris);
    // Subtle reinforcing top cap rail (flat-topped).
    Mesh::new("Tall Slender Blade", tris)
}

/// 220 mm tall hollow architectural fence-post cap with 4 upright walls and gabled roof.
fn gabled_fence_post_cap() -> Mesh {
    let outer = 34.0; // 68 mm wide
    let wall_t = 4.0;
    let inner = outer - wall_t;
    let wall_h = 190.0;
    let peak_h = 220.0;
    let mut tris = Vec::new();

    // Four upright perimeter walls forming a sturdy hollow shell.
    add_box([-outer, -outer, 0.0], [outer, -inner, wall_h], &mut tris);
    add_box([-outer, inner, 0.0], [outer, outer, wall_h], &mut tris);
    add_box([-outer, -inner, 0.0], [-inner, inner, wall_h], &mut tris);
    add_box([inner, -inner, 0.0], [outer, inner, wall_h], &mut tris);

    // Subtle horizontal collar trim near base.
    add_box([-outer - 0.0, -outer, 0.0], [outer, outer, 4.0], &mut tris);

    // Gabled pyramidal roof seated squarely on top of the 4 walls.
    let mut roof_rings = Vec::new();
    for step in 0..=6 {
        let f = step as f64 / 6.0;
        let z = wall_h + f * (peak_h - wall_h);
        let s = outer * (1.0 - 0.88 * f);
        roof_rings.push(vec![[-s, -s, z], [s, -s, z], [s, s, z], [-s, s, z]]);
    }
    loft_closed_rings(&roof_rings, &mut tris);
    Mesh::new("Gabled Fence-Post Cap", tris)
}

/// 130 mm tall arm leaning 30° toward +X on a compact flat foot flush with the rear face.
/// Its upward-facing back (-X side) leans at ~30°, ideal for Anchor fins.
fn leaning_bracket() -> Mesh {
    let mut tris = Vec::new();
    // Base pad sits flush with the arm's rear edge so Anchor fins reach the leaning back cleanly.
    add_box([-10.0, -15.0, 0.0], [20.0, 15.0, 6.0], &mut tris);

    let levels = 24usize;
    let h = 130.0;
    let slope = 30.0_f64.to_radians().tan(); // dx / dz
    let mut rings = Vec::with_capacity(levels + 1);
    for i in 0..=levels {
        let f = i as f64 / levels as f64;
        let z = f * h;
        let cx = slope * (z - 6.0).max(0.0);
        let hx = 10.0 * (1.0 - 0.25 * f);
        let hy = 15.0 * (1.0 - 0.20 * f);
        rings.push(vec![
            [cx - hx, -hy, z],
            [cx + hx, -hy, z],
            [cx + hx, hy, z],
            [cx - hx, hy, z],
        ]);
    }
    loft_closed_rings(&rings, &mut tris);
    Mesh::new("Leaning 30° Bracket", tris)
}

/// 160 mm tall S-curved sculptural column — showcases 1 mm Z-banded contouring.
fn curved_tapered_tower() -> Mesh {
    let h = 160.0;
    let levels = 48usize;
    let sides = 28usize;
    let mut rings = Vec::with_capacity(levels + 1);
    for i in 0..=levels {
        let f = i as f64 / levels as f64;
        let z = f * h;
        let cx = 7.5 * (f * std::f64::consts::PI * 1.45).sin();
        let r = 16.0 - 5.0 * f + 3.5 * (f * std::f64::consts::PI * 2.0).cos();
        let mut ring = Vec::with_capacity(sides);
        for s in 0..sides {
            let ang = 2.0 * std::f64::consts::PI * (s as f64) / (sides as f64);
            let rx = r * 1.05;
            let ry = r * 0.85;
            ring.push([cx + rx * ang.cos(), ry * ang.sin(), z]);
        }
        rings.push(ring);
    }
    let mut tris = Vec::new();
    loft_closed_rings(&rings, &mut tris);
    Mesh::new("Curved Tapered Tower", tris)
}

/// 140 mm tall obelisk perched on a tiny 14 × 14 mm base — great for short base Doorstops.
fn narrow_base_obelisk() -> Mesh {
    let h = 140.0;
    let levels = 20usize;
    let mut rings = Vec::with_capacity(levels + 1);
    for i in 0..=levels {
        let f = i as f64 / levels as f64;
        let z = f * h;
        // Narrow 14×14 mm foot flares gently out to 28×28 mm mid-section, then tapers to flat apex.
        let half = if f < 0.35 {
            7.0 + (f / 0.35) * 7.0
        } else if f < 0.82 {
            14.0 - ((f - 0.35) / 0.47) * 5.0
        } else {
            9.0 - ((f - 0.82) / 0.18) * 5.5
        };
        rings.push(vec![
            [-half, -half, z],
            [half, -half, z],
            [half, half, z],
            [-half, half, z],
        ]);
    }
    let mut tris = Vec::new();
    loft_closed_rings(&rings, &mut tris);
    Mesh::new("Narrow-Base Obelisk", tris)
}
