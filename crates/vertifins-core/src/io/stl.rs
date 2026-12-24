use crate::io::IoError;
use crate::mesh::{tri_normal_and_area, Mesh, Tri};

pub fn parse_stl(name: &str, bytes: &[u8]) -> Result<Mesh, IoError> {
    if bytes.len() >= 84 {
        let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        let expected = 84usize.saturating_add(count.saturating_mul(50));
        if expected == bytes.len() && count > 0 {
            return parse_binary_stl(name, bytes, count);
        }
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        if text.trim_start().starts_with("solid") && text.contains("facet") {
            return parse_ascii_stl(name, text);
        }
    }
    if bytes.len() >= 84 {
        let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        if count > 0 && 84 + count * 50 <= bytes.len() {
            return parse_binary_stl(name, bytes, count);
        }
    }
    Err(IoError::InvalidStl(
        "Unrecognized binary or ASCII STL payload".into(),
    ))
}

fn parse_binary_stl(name: &str, bytes: &[u8], count: usize) -> Result<Mesh, IoError> {
    let mut tris = Vec::with_capacity(count);
    let mut off = 84;
    for _ in 0..count {
        if off + 50 > bytes.len() {
            break;
        }
        let read_v = |p: usize| -> [f64; 3] {
            let x = f32::from_le_bytes([bytes[p], bytes[p + 1], bytes[p + 2], bytes[p + 3]]) as f64;
            let y =
                f32::from_le_bytes([bytes[p + 4], bytes[p + 5], bytes[p + 6], bytes[p + 7]]) as f64;
            let z = f32::from_le_bytes([bytes[p + 8], bytes[p + 9], bytes[p + 10], bytes[p + 11]])
                as f64;
            [x, y, z]
        };
        let t = [read_v(off + 12), read_v(off + 24), read_v(off + 36)];
        off += 50;
        if is_finite_tri(&t) {
            tris.push(t);
        }
    }
    if tris.is_empty() {
        return Err(IoError::EmptyMesh);
    }
    Ok(Mesh::new(name, tris))
}

fn parse_ascii_stl(name: &str, text: &str) -> Result<Mesh, IoError> {
    let mut tris = Vec::new();
    let mut verts: Vec<[f64; 3]> = Vec::with_capacity(3);
    for line in text.lines() {
        let mut it = line.split_whitespace();
        if matches!(it.next(), Some("vertex")) {
            let (Some(xs), Some(ys), Some(zs)) = (it.next(), it.next(), it.next()) else {
                continue;
            };
            let (Ok(x), Ok(y), Ok(z)) = (xs.parse::<f64>(), ys.parse::<f64>(), zs.parse::<f64>())
            else {
                continue;
            };
            verts.push([x, y, z]);
            if verts.len() == 3 {
                let t = [verts[0], verts[1], verts[2]];
                verts.clear();
                if is_finite_tri(&t) {
                    tris.push(t);
                }
            }
        }
    }
    if tris.is_empty() {
        return Err(IoError::EmptyMesh);
    }
    Ok(Mesh::new(name, tris))
}

fn is_finite_tri(t: &Tri) -> bool {
    t.iter().all(|v| v.iter().all(|c| c.is_finite()))
}

/// Export posed model + support fin triangles into a compact Binary STL byte vector.
pub fn export_binary_stl(title: &str, model_tris: &[Tri], support_tris: &[Tri]) -> Vec<u8> {
    let count = (model_tris.len() + support_tris.len()) as u32;
    let mut out = Vec::with_capacity(84 + count as usize * 50);

    let mut header = [0u8; 80];
    let banner = format!("VertiFins STL - {}", title);
    let src = banner.as_bytes();
    let len = src.len().min(80);
    header[..len].copy_from_slice(&src[..len]);
    out.extend_from_slice(&header);
    out.extend_from_slice(&count.to_le_bytes());

    for t in model_tris.iter().chain(support_tris.iter()) {
        let (n, _) = tri_normal_and_area(t);
        for c in n {
            out.extend_from_slice(&(c as f32).to_le_bytes());
        }
        for v in t {
            for c in v {
                out.extend_from_slice(&(*c as f32).to_le_bytes());
            }
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}
