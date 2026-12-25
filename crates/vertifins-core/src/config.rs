use serde::{Deserialize, Serialize};

pub const NOZZLE_REF: f64 = 0.4;
pub const NOZZLE_MIN: f64 = 0.2;
pub const NOZZLE_MAX: f64 = 2.0;
pub const TH_MAX: f64 = 6.0;
pub const WALL_LINES_OPTIONS: [u32; 6] = [1, 2, 3, 4, 6, 8];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FinContactMode {
    #[default]
    Continuous,
    Tines,
}

impl FinContactMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Continuous => "Connected Line",
            Self::Tines => "Breakaway Tines",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Continuous => "continuous",
            Self::Tines => "tines",
        }
    }

    pub fn all() -> [Self; 2] {
        [Self::Continuous, Self::Tines]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MaterialPreset {
    #[default]
    Pla,
    Petg,
    Asa,
}

impl MaterialPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pla => "PLA",
            Self::Petg => "PETG",
            Self::Asa => "ASA",
        }
    }

    pub fn default_gap(self) -> f64 {
        match self {
            Self::Pla => 0.20,
            Self::Petg => 0.25,
            Self::Asa => 0.20,
        }
    }

    pub fn default_density(self) -> f64 {
        match self {
            Self::Pla => 1.24,
            Self::Petg => 1.27,
            Self::Asa => 1.07,
        }
    }

    pub fn all() -> [Self; 3] {
        [Self::Pla, Self::Petg, Self::Asa]
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrinterConfig {
    pub material: MaterialPreset,
    pub nozzle_mm: f64,
    pub wall_lines: u32,
    pub layer_height: f64,
    pub first_layer_height: f64,
    pub bed_x: f64,
    pub bed_y: f64,
    pub bed_z: f64,
    pub density_g_cm3: f64,
}

impl Default for PrinterConfig {
    fn default() -> Self {
        Self {
            material: MaterialPreset::Pla,
            nozzle_mm: 0.4,
            wall_lines: 2,
            layer_height: 0.2,
            first_layer_height: 0.2,
            bed_x: 256.0,
            bed_y: 256.0,
            bed_z: 256.0,
            density_g_cm3: 1.24,
        }
    }
}

impl PrinterConfig {
    pub fn apply_material(&mut self, mat: MaterialPreset, fins: &mut FinGlobalConfig) {
        self.material = mat;
        self.density_g_cm3 = mat.default_density();
        fins.breakaway_gap = mat.default_gap();
    }

    pub fn sanitized(&self) -> Self {
        let mut s = self.clone();
        s.nozzle_mm = s.nozzle_mm.clamp(NOZZLE_MIN, NOZZLE_MAX);
        if !WALL_LINES_OPTIONS.contains(&s.wall_lines) {
            s.wall_lines = 2;
        }
        s.layer_height = s.layer_height.clamp(0.04, 0.8);
        s.first_layer_height = s.first_layer_height.clamp(0.08, 0.8);
        s.bed_x = s.bed_x.clamp(80.0, 1000.0);
        s.bed_y = s.bed_y.clamp(80.0, 1000.0);
        s.bed_z = s.bed_z.clamp(80.0, 1500.0);
        s.density_g_cm3 = s.density_g_cm3.clamp(0.5, 3.0);
        s
    }

    pub fn layer_schedule(&self) -> LayerSchedule {
        let s = self.sanitized();
        LayerSchedule {
            first_layer_h: s.first_layer_height,
            layer_h: s.layer_height,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FinGlobalConfig {
    pub contact_mode: FinContactMode,
    pub fin_thickness_mm: f64,
    pub seam_overlap_mm: f64,
    pub breakaway_gap: f64,
    pub tines_enabled: bool,
    pub tine_spacing: f64,
    pub grip_from_z: f64,
    pub brace_depth_pct: f64,
    pub uncapped_depth: bool,
    pub round_feet: bool,
    pub cross_ribs_enabled: bool,
    pub cross_rib_above_mm: f64,
    pub tine_contact_offset: f64,
}

impl Default for FinGlobalConfig {
    fn default() -> Self {
        Self {
            contact_mode: FinContactMode::Continuous,
            fin_thickness_mm: 0.0,
            seam_overlap_mm: 0.20,
            breakaway_gap: 0.20,
            tines_enabled: true,
            tine_spacing: 6.0,
            grip_from_z: 0.0,
            brace_depth_pct: 15.0,
            uncapped_depth: false,
            round_feet: false,
            cross_ribs_enabled: true,
            cross_rib_above_mm: 100.0,
            tine_contact_offset: -0.08,
        }
    }
}

impl FinGlobalConfig {
    pub fn sanitized(&self) -> Self {
        let mut s = self.clone();
        s.fin_thickness_mm = if s.fin_thickness_mm <= 0.0 || !s.fin_thickness_mm.is_finite() {
            0.0
        } else {
            s.fin_thickness_mm.clamp(0.30, TH_MAX)
        };
        s.seam_overlap_mm = if s.seam_overlap_mm.is_finite() {
            s.seam_overlap_mm.clamp(0.0, 1.0)
        } else {
            0.20
        };
        s.breakaway_gap = s.breakaway_gap.clamp(0.0, 0.8);
        s.tine_spacing = s.tine_spacing.clamp(1.0, 40.0);
        s.grip_from_z = s.grip_from_z.max(0.0);
        s.brace_depth_pct = s.brace_depth_pct.clamp(5.0, 200.0);
        s.cross_rib_above_mm = s.cross_rib_above_mm.clamp(25.0, 500.0);
        s.tine_contact_offset = s.tine_contact_offset.clamp(-0.6, 0.2);
        s
    }
}

/// Nozzle- and wall-line-scaled dimensions tuned for slim single/multi-wall fins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DerivedDimensions {
    pub nozzle_mm: f64,
    pub nominal_line_width: f64,
    pub base_wall_th: f64,
    pub th_min: f64,
    pub th_max: f64,
    pub th_per_mm: f64,
    pub tine_w: f64,
    pub foot_h: f64,
    pub foot_half: f64,
    pub foot_pad: f64,
    pub top_depth: f64,
    pub min_depth: f64,
    pub max_depth: f64,
    pub top_clear: f64,
    pub tine_reach: f64,
    pub tine_overlap: f64,
    pub tine_span_max: f64,
    pub clearance: f64,
    pub side_clear: f64,
    pub rib_foot_min: f64,
    pub rib_min_reach: f64,
}

impl DerivedDimensions {
    pub fn compute(printer: &PrinterConfig, fins: &FinGlobalConfig) -> Self {
        let p = printer.sanitized();
        let g = fins.sanitized();
        let grow = (p.nozzle_mm / NOZZLE_REF).max(1.0);
        let nominal_line_width = p.nozzle_mm * 1.05;
        let auto_th = if p.wall_lines == 1 {
            (p.nozzle_mm * 1.15).clamp(0.25, TH_MAX)
        } else {
            (p.wall_lines as f64 * nominal_line_width).clamp(0.25, TH_MAX)
        };
        let base_wall_th = if g.fin_thickness_mm > 0.0 {
            g.fin_thickness_mm.clamp(0.30, TH_MAX)
        } else {
            auto_th
        };
        let tine_w = (p.nozzle_mm * 1.15).clamp(0.25, 2.0);
        let foot_half = (base_wall_th * 1.8).clamp(1.2, 3.0);
        let foot_pad = (base_wall_th * 2.0).clamp(1.5, 3.0);
        let rib_foot_min = (base_wall_th * 1.4).clamp(1.0, 2.6);

        Self {
            nozzle_mm: p.nozzle_mm,
            nominal_line_width,
            base_wall_th,
            th_min: base_wall_th,
            th_max: base_wall_th,
            th_per_mm: 0.0,
            tine_w,
            foot_h: 0.6,
            foot_half,
            foot_pad,
            top_depth: 4.0,
            min_depth: 8.0,
            max_depth: 60.0,
            top_clear: 1.0,
            tine_reach: 0.3 * grow,
            tine_overlap: 0.3 * grow,
            tine_span_max: 1.5 * grow,
            clearance: 1.0,
            side_clear: 0.35,
            rib_foot_min,
            rib_min_reach: 1.5,
        }
    }

    pub fn thickness_for_height(&self, height: f64) -> f64 {
        (self.th_min + self.th_per_mm * height).min(self.th_max)
    }

    /// True if selecting `wall_lines` at `nozzle_mm` fits within `TH_MAX`.
    pub fn wall_lines_fit(wall_lines: u32, nozzle_mm: f64) -> bool {
        let th = if wall_lines == 1 {
            nozzle_mm * 1.15
        } else {
            wall_lines as f64 * nozzle_mm * 1.05
        };
        th <= TH_MAX + 1e-9
    }
}

/// Exact slicer layer boundaries: layer 0 is `[0, first_layer_h]`,
/// layer k >= 1 is `[first_layer_h + (k - 1) * layer_h, first_layer_h + k * layer_h]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerSchedule {
    pub first_layer_h: f64,
    pub layer_h: f64,
}

impl LayerSchedule {
    pub fn layer_bounds(&self, index: u32) -> (f64, f64) {
        if index == 0 {
            (0.0, self.first_layer_h)
        } else {
            let bot = self.first_layer_h + (index as f64 - 1.0) * self.layer_h;
            (bot, bot + self.layer_h)
        }
    }

    /// Snap an arbitrary height `z` to the print layer whose bottom is nearest `z`,
    /// never returning layer 0 (which is reserved for the bed/foot).
    pub fn snap_z(&self, z: f64) -> (u32, f64, f64) {
        if z <= self.first_layer_h + self.layer_h * 0.5 {
            let (b, t) = self.layer_bounds(1);
            return (1, b, t);
        }
        let k = ((z - self.first_layer_h) / self.layer_h).round().max(0.0) as u32 + 1;
        let (b, t) = self.layer_bounds(k);
        (k, b, t)
    }

    pub fn layer_count_for_height(&self, height: f64) -> u32 {
        if height <= self.first_layer_h {
            1
        } else {
            1 + ((height - self.first_layer_h) / self.layer_h).ceil() as u32
        }
    }

    pub fn layer_mid_z(&self, index: u32) -> f64 {
        let (b, t) = self.layer_bounds(index);
        0.5 * (b + t)
    }
}
