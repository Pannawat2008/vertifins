use crate::io::IoError;
use crate::mesh::Mesh;

pub fn parse_obj(name: &str, bytes: &[u8]) -> Result<Mesh, IoError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| IoError::InvalidObj("File is not valid UTF-8".into()))?;
    let mut verts: Vec<[f64; 3]> = Vec::new();
    let mut tris = Vec::new();

    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("v") => {
                let (Some(xs), Some(ys), Some(zs)) = (parts.next(), parts.next(), parts.next())
                else {
                    continue;
                };
                let (Ok(x), Ok(y), Ok(z)) =
                    (xs.parse::<f64>(), ys.parse::<f64>(), zs.parse::<f64>())
                else {
                    continue;
                };
                if x.is_finite() && y.is_finite() && z.is_finite() {
                    verts.push([x, y, z]);
                }
            }
            Some("f") => {
                let mut face_idx = Vec::with_capacity(4);
                for tok in parts {
                    let vtok = tok.split('/').next().unwrap_or("");
                    let Ok(raw_i) = vtok.parse::<i64>() else {
                        continue;
                    };
                    let idx = if raw_i > 0 {
                        (raw_i - 1) as usize
                    } else if raw_i < 0 {
                        let resolved = verts.len() as i64 + raw_i;
                        if resolved < 0 {
                            continue;
                        }
                        resolved as usize
                    } else {
                        continue;
                    };
                    if idx < verts.len() {
                        face_idx.push(idx);
                    }
                }
                if face_idx.len() >= 3 {
                    let a = verts[face_idx[0]];
                    for k in 1..(face_idx.len() - 1) {
                        let b = verts[face_idx[k]];
                        let c = verts[face_idx[k + 1]];
                        tris.push([a, b, c]);
                    }
                }
            }
            _ => {}
        }
    }

    if tris.is_empty() {
        return Err(IoError::EmptyMesh);
    }
    Ok(Mesh::new(name, tris))
}
