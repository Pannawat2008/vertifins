pub mod clash;
pub mod config;
pub mod fin_builder;
pub mod io;
pub mod mesh;
pub mod patch;
pub mod samples;
pub mod session;
pub mod slice2d;
pub mod spatial;
pub mod stability;

pub use config::{
    DerivedDimensions, FinContactMode, FinGlobalConfig, LayerSchedule, MaterialPreset,
    PrinterConfig,
};
pub use fin_builder::{
    build_vertical_fin, place_fin_at_face, rebuild_fin_placement, BuiltFin, FinMode, FinOverride,
    FinPlacement, FinRefusal,
};
pub use io::{
    export_binary_stl, export_threemf, import_model_bytes, is_step_bytes, is_step_filename,
    Export3mfOptions, ImportedModel, IoError, MaterialExportFormat, MaterialExportMode,
};
pub use mesh::{shift_tris, Aabb, FaceAdjacency, Mesh, PosedMesh, TransformPose, Tri};
pub use patch::{column_patch, find_wall_patches, WallPatch};
pub use samples::{sample_by_id, sample_catalog, SampleInfo};
pub use session::{HistoryStack, VertiFinsSession};
pub use slice2d::{slice_aabb_at_z, slice_tris_at_z, slice_tris_at_zs};
pub use stability::{
    analyze_stability, auto_place_fins, AutoPlaceResult, RiskLevel, StabilityReport,
};
