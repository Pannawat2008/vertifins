pub mod obj;
pub mod stl;
pub mod threemf;

use thiserror::Error;

use crate::mesh::Mesh;
use crate::session::VertiFinsSession;

pub use stl::export_binary_stl;
pub use threemf::{export_threemf, Export3mfOptions, MaterialExportFormat, MaterialExportMode};

#[derive(Debug, Error)]
pub enum IoError {
    #[error("Unsupported file format: {0}")]
    UnsupportedFormat(String),
    #[error("Invalid STL data: {0}")]
    InvalidStl(String),
    #[error("Invalid OBJ data: {0}")]
    InvalidObj(String),
    #[error("Invalid 3MF data: {0}")]
    Invalid3mf(String),
    #[error("Mesh contains no valid triangles")]
    EmptyMesh,
    #[error("IO error: {0}")]
    Io(String),
}

#[derive(Debug, Clone)]
pub struct ImportedModel {
    pub mesh: Mesh,
    pub session: Option<VertiFinsSession>,
}

pub fn is_step_filename(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".step") || lower.ends_with(".stp")
}

pub fn is_step_bytes(bytes: &[u8]) -> bool {
    let len = bytes.len().min(128);
    let head = String::from_utf8_lossy(&bytes[..len]);
    let trimmed = head.trim_start_matches('\u{feff}').trim_start();
    trimmed.starts_with("ISO-10303-21") && trimmed.contains(';')
}

pub fn import_model_bytes(filename: &str, bytes: &[u8]) -> Result<ImportedModel, IoError> {
    let lower = filename.to_ascii_lowercase();
    let stem = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .rsplit_once('.')
        .map_or(filename, |(s, _)| s)
        .to_string();

    if lower.ends_with(".stl") {
        let mesh = stl::parse_stl(&stem, bytes)?;
        Ok(ImportedModel {
            mesh,
            session: None,
        })
    } else if lower.ends_with(".obj") {
        let mesh = obj::parse_obj(&stem, bytes)?;
        Ok(ImportedModel {
            mesh,
            session: None,
        })
    } else if lower.ends_with(".3mf") {
        threemf::parse_threemf(&stem, bytes)
    } else {
        Err(IoError::UnsupportedFormat(format!(
            "Expected .stl, .3mf, .obj, .step, or .stp (got {filename})"
        )))
    }
}
