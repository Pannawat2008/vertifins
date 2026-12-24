use std::io::{Cursor, Read};

use vertifins_core::clash::fins_clash;
use vertifins_core::config::{DerivedDimensions, FinGlobalConfig, MaterialPreset, PrinterConfig};
use vertifins_core::fin_builder::{place_fin_at_face, FinMode, FinOverride};
use vertifins_core::io::{
    export_binary_stl, export_threemf, import_model_bytes, Export3mfOptions, MaterialExportFormat,
    MaterialExportMode,
};
use vertifins_core::mesh::{signed_volume, PosedMesh, TransformPose};
use vertifins_core::samples::{sample_by_id, sample_catalog};
use vertifins_core::session::VertiFinsSession;
use vertifins_core::spatial::{inside_part, kiss_ends};
use vertifins_core::stability::{analyze_stability, auto_place_fins, RiskLevel};
use zip::ZipArchive;

fn sample_posed(id: &str) -> PosedMesh {
    let mesh = sample_by_id(id).expect("sample must exist");
    PosedMesh::from_mesh(&mesh, &TransformPose::default())
}

#[test]
fn all_demo_samples_are_valid_outward_solids() {
    let catalog = sample_catalog();
    assert_eq!(catalog.len(), 5);
    for info in catalog {
        let posed = sample_posed(info.id);
        assert!(posed.triangles.len() >= 12, "{} too few tris", info.id);
        assert!(
            posed.aabb.min[2].abs() < 1e-6,
            "{} not seated on z=0",
            info.id
        );
        assert!(
            signed_volume(&posed.triangles) > 100.0,
            "{} has non-positive volume",
            info.id
        );
    }
}

#[test]
fn inside_part_and_kiss_ends_stop_on_near_wall_of_thin_blade() {
    let blade = sample_posed("tall-blade");
    assert!(inside_part(&blade, [0.0, 0.0, 50.0]));
    assert!(!inside_part(&blade, [0.0, 10.0, 50.0]));
    assert!(!inside_part(&blade, [0.0, -10.0, 50.0]));

    // Cast a ray toward the +Y face near z=40 mm to locate the exact surface.
    let hit = blade
        .bvh
        .raycast(&blade.triangles, [0.0, 20.0, 40.0], [0.0, -1.0, 0.0])
        .expect("should hit +Y wall");
    let kiss = kiss_ends(
        &blade,
        hit.point[0],
        hit.point[1],
        0.0,
        -1.0,
        39.9,
        40.1,
        0.25,
        0.3,
        0.3,
        -0.01,
    );
    // Tine ends should land right at the near wall (~0.01 mm inside), never piercing far wall (~7 mm away).
    for d in [kiss.bot[0], kiss.bot[1], kiss.top[0], kiss.top[1]] {
        assert!(
            d > -0.25 && d < 0.15,
            "kiss_ends distance {d} pierced or missed thin wall"
        );
    }
}

#[test]
fn auto_place_on_tall_blade_has_positive_volume_clear_gap_and_exact_layers() {
    let blade = sample_posed("tall-blade");
    let printer = PrinterConfig {
        first_layer_height: 0.28,
        layer_height: 0.16,
        ..PrinterConfig::default()
    };
    let fin_cfg = FinGlobalConfig::default();
    let mut next_id = 1;
    let res = auto_place_fins(&blade, &printer, &fin_cfg, &mut next_id);

    assert!(
        res.built.len() >= 2,
        "expected >=2 opposing fins, got {}",
        res.built.len()
    );

    let report = analyze_stability(&blade, &printer, &res.built);
    assert!(matches!(
        report.risk_level,
        RiskLevel::High | RiskLevel::Critical
    ));
    assert!(report.support_mass_g > 0.5);

    for fin in &res.built {
        assert!(
            signed_volume(&fin.body_tris) > 10.0,
            "fin body volume must be positive"
        );
        assert!(
            signed_volume(&fin.tine_tris) > 0.01,
            "fin tine volume must be positive"
        );
        assert!(fin.tine_count >= 3);
        assert!(
            fin.cross_ribs > 0,
            "180 mm blade fin should get outer cross-ribs"
        );

        // Verify rib body never penetrates the part.
        for tri in &fin.body_tris {
            for v in tri {
                if v[2] > 0.2 {
                    assert!(
                        !inside_part(&blade, *v),
                        "fin body vertex {v:?} penetrated model"
                    );
                }
            }
        }

        // Verify every tine mid-Z aligns exactly to a layer plane of (first=0.28, layer=0.16).
        for &z_mid in &fin.tine_z_levels {
            let k = ((z_mid - printer.first_layer_height - 0.5 * printer.layer_height)
                / printer.layer_height)
                .round();
            let expected = printer.first_layer_height + (k + 0.5) * printer.layer_height;
            assert!(
                (z_mid - expected).abs() < 1e-6,
                "tine z_mid {z_mid} misaligned vs expected {expected}"
            );
        }
    }

    // Check opposing fins on thin blade do not falsely clash with each other.
    for i in 0..res.built.len() {
        for j in (i + 1)..res.built.len() {
            assert!(
                !fins_clash(&res.built[i], &[res.built[j].clone()], 1.0),
                "auto-placed fins {i} and {j} clash"
            );
        }
    }
}

#[test]
fn fence_cap_auto_places_multiple_axes() {
    let cap = sample_posed("fence-cap");
    let printer = PrinterConfig::default();
    let fin_cfg = FinGlobalConfig::default();
    let mut next_id = 1;
    let res = auto_place_fins(&cap, &printer, &fin_cfg, &mut next_id);
    assert!(
        res.built.len() >= 3,
        "expected >=3 fins across faces of 220 mm cap, got {}",
        res.built.len()
    );
    for fin in &res.built {
        assert!(signed_volume(&fin.body_tris) > 10.0);
        assert!(fin.tine_count >= 5);
    }
}

#[test]
fn leaning_bracket_gates_sway_and_allows_anchor_on_upward_back() {
    let bracket = sample_posed("leaning-bracket");
    let printer = PrinterConfig::default();
    let fin_cfg = FinGlobalConfig::default();

    // First verify the built-in Leaning 30° Bracket accepts an Anchor fin on its upward back.
    let bracket_back = (0..bracket.triangles.len())
        .find(|&fi| {
            let n = bracket.face_normals[fi];
            let tri = &bracket.triangles[fi];
            let cz = (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0;
            n[0] < -0.6 && n[2] > 0.35 && cz > 50.0 && cz < 90.0
        })
        .expect("should find 30° leaning back face on bracket");
    let bt = &bracket.triangles[bracket_back];
    let bpt = [
        (bt[0][0] + bt[1][0] + bt[2][0]) / 3.0,
        (bt[0][1] + bt[1][1] + bt[2][1]) / 3.0,
        (bt[0][2] + bt[1][2] + bt[2][2]) / 3.0,
    ];
    let bracket_anchor = place_fin_at_face(
        1,
        FinMode::Anchor,
        &bracket,
        bracket_back,
        bpt,
        false,
        &printer,
        &fin_cfg,
        &FinOverride {
            depth_pct: Some(50.0),
            ..Default::default()
        },
        &[],
    );
    assert!(
        bracket_anchor.is_ok(),
        "Leaning 30° Bracket should accept Anchor fin, got {:?}",
        bracket_anchor.err()
    );

    // Build a 40° leaning prism seated squarely on z = 0 (no lifted base edge blocking the plate).
    let h = 90.0_f64;
    let dx = h * 40.0_f64.to_radians().tan();
    let w = 24.0_f64;
    let hy = 15.0_f64;
    let b = [[0.0, -hy, 0.0], [w, -hy, 0.0], [w, hy, 0.0], [0.0, hy, 0.0]];
    let t = [[dx, -hy, h], [dx + w, -hy, h], [dx + w, hy, h], [dx, hy, h]];
    let mut tris = vec![
        [b[0], b[2], b[1]],
        [b[0], b[3], b[2]],
        [t[0], t[1], t[2]],
        [t[0], t[2], t[3]],
    ];
    for i in 0..4 {
        let j = (i + 1) % 4;
        tris.push([b[i], b[j], t[j]]);
        tris.push([b[i], t[j], t[i]]);
    }
    let mut mesh40 = vertifins_core::mesh::Mesh::new("Lean40", tris);
    mesh40.ensure_outward_winding();
    let posed40 = PosedMesh::from_mesh(&mesh40, &TransformPose::default());

    let back_face = (0..posed40.triangles.len())
        .find(|&fi| {
            let n = posed40.face_normals[fi];
            n[0] < -0.5 && n[2] > 0.55 && n[2] < 0.72
        })
        .expect("should find ~40° leaning back face");
    let tri = &posed40.triangles[back_face];
    let pt = [
        (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
        (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
        55.0,
    ];

    let sway_res = place_fin_at_face(
        2,
        FinMode::Sway,
        &posed40,
        back_face,
        pt,
        false,
        &printer,
        &fin_cfg,
        &FinOverride::default(),
        &[],
    );
    assert!(sway_res.is_err(), "Sway mode must refuse ~40° leaning back");

    let anchor_res = place_fin_at_face(
        3,
        FinMode::Anchor,
        &posed40,
        back_face,
        pt,
        false,
        &printer,
        &fin_cfg,
        &FinOverride {
            depth_pct: Some(60.0),
            ..Default::default()
        },
        &[],
    );
    assert!(
        anchor_res.is_ok(),
        "Anchor mode must accept ~40° leaning back seated on plate, got {:?}",
        anchor_res.err()
    );
    let anchor = anchor_res.unwrap();
    assert!(anchor.tine_count >= 3);
    assert!(signed_volume(&anchor.body_tris) > 10.0);
}

#[test]
fn curved_tower_contours_smoothly_and_short_obelisk_doorstop_squeezes_tines() {
    let tower = sample_posed("curved-tower");
    let printer = PrinterConfig::default();
    let fin_cfg = FinGlobalConfig::default();

    let side_face = (0..tower.triangles.len())
        .find(|&fi| {
            let n = tower.face_normals[fi];
            let tri = &tower.triangles[fi];
            let cz = (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0;
            n[0] > 0.8 && n[2].abs() < 0.25 && cz > 90.0 && cz < 120.0
        })
        .expect("should find upright face on curved tower");
    let t = &tower.triangles[side_face];
    let pt = [
        (t[0][0] + t[1][0] + t[2][0]) / 3.0,
        (t[0][1] + t[1][1] + t[2][1]) / 3.0,
        (t[0][2] + t[1][2] + t[2][2]) / 3.0,
    ];
    let fin = place_fin_at_face(
        1,
        FinMode::Anchor,
        &tower,
        side_face,
        pt,
        false,
        &printer,
        &fin_cfg,
        &FinOverride::default(),
        &[],
    )
    .expect("curved tower should accept contoured fin");
    assert!(fin.tine_count >= 3);
    assert!(
        fin.levels.len() > 10,
        "profiled fin should have banded levels"
    );

    // Narrow-base obelisk short 10 mm doorstop.
    let obelisk = sample_posed("narrow-obelisk");
    let base_face = (0..obelisk.triangles.len())
        .find(|&fi| {
            let n = obelisk.face_normals[fi];
            let tri = &obelisk.triangles[fi];
            let cz = (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0;
            n[0] > 0.8 && cz > 6.0 && cz < 12.0
        })
        .expect("should find base face on obelisk");
    let bt = &obelisk.triangles[base_face];
    let bpt = [
        (bt[0][0] + bt[1][0] + bt[2][0]) / 3.0,
        (bt[0][1] + bt[1][1] + bt[2][1]) / 3.0,
        10.0,
    ];
    let doorstop = place_fin_at_face(
        2,
        FinMode::Anchor,
        &obelisk,
        base_face,
        bpt,
        false,
        &printer,
        &fin_cfg,
        &FinOverride {
            depth_pct: Some(150.0),
            ..Default::default()
        },
        &[],
    )
    .expect("short 10 mm doorstop should succeed in Anchor mode");
    assert!(
        doorstop.tine_count >= 3,
        "doorstop must squeeze spacing to keep >=3 tines, got {}",
        doorstop.tine_count
    );
    assert!(doorstop.depth >= 12.0, "150% depth should exceed 12 mm");
}

#[test]
fn nozzle_wall_line_scaling_and_rounded_feet_work() {
    let mut p04 = PrinterConfig::default();
    let cfg = FinGlobalConfig::default();
    let d04 = DerivedDimensions::compute(&p04, &cfg);
    assert!((d04.tine_w - 0.5).abs() < 1e-6);
    assert!((d04.th_min - 1.2).abs() < 1e-6);

    p04.nozzle_mm = 0.8;
    p04.wall_lines = 4;
    let d08 = DerivedDimensions::compute(&p04, &cfg);
    assert!((d08.tine_w - 1.0).abs() < 1e-6);
    assert!((d08.base_wall_th - 4.0).abs() < 1e-6);
    assert!(d08.th_min >= 4.0);

    // Extreme nozzle + wall_lines capped at 6.0 mm.
    p04.nozzle_mm = 2.0;
    p04.wall_lines = 8;
    let dmax = DerivedDimensions::compute(&p04, &cfg);
    assert!((dmax.base_wall_th - 6.0).abs() < 1e-6);

    // Rounded feet option emits more vertices than rectangular feet and stays valid.
    let blade = sample_posed("tall-blade");
    let mut next_id = 1;
    let rect = auto_place_fins(&blade, &PrinterConfig::default(), &cfg, &mut next_id);
    let mut rounded_cfg = cfg.clone();
    rounded_cfg.round_feet = true;
    let rnd = auto_place_fins(
        &blade,
        &PrinterConfig::default(),
        &rounded_cfg,
        &mut next_id,
    );
    assert!(rnd.built[0].body_tris.len() > rect.built[0].body_tris.len());
    assert!(signed_volume(&rnd.built[0].body_tris) > 10.0);
}

#[test]
fn clash_refuses_overlapping_fin_on_same_spot() {
    let blade = sample_posed("tall-blade");
    let printer = PrinterConfig::default();
    let cfg = FinGlobalConfig::default();
    let face = (0..blade.triangles.len())
        .find(|&fi| {
            let n = blade.face_normals[fi];
            let tri = &blade.triangles[fi];
            let cz = (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0;
            n[1] > 0.9 && cz > 90.0 && cz < 130.0
        })
        .expect("should find +Y face");
    let tri = &blade.triangles[face];
    let pt = [
        (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
        (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
        (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0,
    ];
    let first = place_fin_at_face(
        1,
        FinMode::Sway,
        &blade,
        face,
        pt,
        true,
        &printer,
        &cfg,
        &FinOverride::default(),
        &[],
    )
    .expect("first fin should succeed");
    let second = place_fin_at_face(
        2,
        FinMode::Sway,
        &blade,
        face,
        pt,
        true,
        &printer,
        &cfg,
        &FinOverride::default(),
        &[first],
    );
    assert!(second.is_err(), "overlapping duplicate fin must be refused");
}

#[test]
fn stl_obj_and_multibody_3mf_session_roundtrip() {
    let blade = sample_posed("tall-blade");
    let mut printer = PrinterConfig::default();
    let mut fin_cfg = FinGlobalConfig::default();
    printer.apply_material(MaterialPreset::Petg, &mut fin_cfg);
    let mut next_id = 1;
    let auto = auto_place_fins(&blade, &printer, &fin_cfg, &mut next_id);
    assert!(!auto.built.is_empty());

    let body_tris: Vec<_> = auto
        .built
        .iter()
        .flat_map(|f| f.body_tris.clone())
        .collect();
    let tine_tris: Vec<_> = auto
        .built
        .iter()
        .flat_map(|f| f.tine_tris.clone())
        .collect();
    let mut all_sup = body_tris.clone();
    all_sup.extend_from_slice(&tine_tris);

    // Binary STL round-trip.
    let stl_bytes = export_binary_stl("Tall Slender Blade", &blade.triangles, &all_sup);
    let imported_stl = import_model_bytes("blade.stl", &stl_bytes).expect("STL re-import");
    assert_eq!(
        imported_stl.mesh.triangles.len(),
        blade.triangles.len() + all_sup.len()
    );

    // ASCII STL import.
    let ascii = "solid tri\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 10 0 0\nvertex 0 10 0\nendloop\nendfacet\nendsolid tri\n";
    let imported_ascii = import_model_bytes("tri.stl", ascii.as_bytes()).expect("ASCII STL");
    assert_eq!(imported_ascii.mesh.triangles.len(), 1);

    // OBJ import with quad and negative indices.
    let obj = "v 0 0 0\nv 10 0 0\nv 10 10 0\nv 0 10 0\nf 1/1/1 2/2/1 3/3/1 4/4/1\nf -4 -3 -2\n";
    let imported_obj = import_model_bytes("quad.obj", obj.as_bytes()).expect("OBJ parse");
    assert_eq!(imported_obj.mesh.triangles.len(), 3);

    // 3MF Bambu/Orca/Prusa3 separate-tines + session round-trip.
    let session = VertiFinsSession {
        version: 1,
        model_name: "Tall Slender Blade".into(),
        pose: TransformPose::default(),
        printer: printer.clone(),
        fin_config: fin_cfg.clone(),
        placements: auto.placements.clone(),
        next_fin_id: next_id,
    };
    let opts_bambu = Export3mfOptions {
        separate_objects: true,
        material_mode: MaterialExportMode::SeparateTines,
        material_format: MaterialExportFormat::BambuOrcaPrusa3,
        embed_session: true,
        bed_x: 256.0,
        bed_y: 256.0,
    };
    let bytes_bambu = export_threemf(
        "Tall Slender Blade",
        &blade.triangles,
        &body_tris,
        &tine_tris,
        &opts_bambu,
        Some(&session),
    )
    .expect("3MF Bambu export");

    let mut zip = ZipArchive::new(Cursor::new(&bytes_bambu)).expect("valid ZIP");
    let mut model_xml = String::new();
    zip.by_name("3D/3dmodel.model")
        .unwrap()
        .read_to_string(&mut model_xml)
        .unwrap();
    assert!(model_xml.contains("unit=\"millimeter\""));
    assert!(model_xml.contains("transform=\"1 0 0 0 1 0 0 0 1 128 128 0\""));
    assert!(zip.by_name("Metadata/model_settings.config").is_ok());
    assert!(zip.by_name("Metadata/PrusaSlicer3_project.json").is_ok());
    assert!(zip.by_name("Metadata/vertifins_session.json").is_ok());

    let reimported = import_model_bytes("blade.3mf", &bytes_bambu).expect("3MF re-import");
    let restored = reimported.session.expect("session restored");
    assert_eq!(restored.placements.len(), auto.placements.len());
    assert_eq!(restored.printer.material, MaterialPreset::Petg);
    assert_eq!(reimported.mesh.triangles.len(), blade.triangles.len());

    // 3MF PrusaSlicer 2 named ranges format.
    let opts_p2 = Export3mfOptions {
        material_format: MaterialExportFormat::PrusaSlicer2,
        ..opts_bambu
    };
    let bytes_p2 = export_threemf(
        "Tall Slender Blade",
        &blade.triangles,
        &body_tris,
        &tine_tris,
        &opts_p2,
        None,
    )
    .expect("3MF Prusa2 export");
    let mut zip2 = ZipArchive::new(Cursor::new(&bytes_p2)).expect("valid ZIP2");
    let mut p2_cfg = String::new();
    zip2.by_name("Metadata/Slic3r_PE_model.config")
        .unwrap()
        .read_to_string(&mut p2_cfg)
        .unwrap();
    assert!(p2_cfg.contains("support bodies"));
    assert!(p2_cfg.contains("tines"));
}

#[test]
fn step_magic_detection_handles_bom_and_whitespace() {
    use vertifins_core::{is_step_bytes, is_step_filename};

    assert!(is_step_filename("part.step"));
    assert!(is_step_filename("BRACKET.STP"));
    assert!(!is_step_filename("part.stl"));
    assert!(!is_step_filename("part.3mf"));

    assert!(is_step_bytes(b"ISO-10303-21;\nHEADER;\nENDSEC;\n"));
    assert!(is_step_bytes("\u{feff}   \nISO-10303-21;".as_bytes()));
    assert!(!is_step_bytes(b"solid foo\nfacet normal 0 0 1"));
    assert!(!is_step_bytes(b"ISO-10303-21 without semicolon"));
    assert!(!is_step_bytes(b""));
}

#[test]
fn mesh_from_flat_f32_normalizes_winding_and_skips_degenerate() {
    use vertifins_core::mesh::Mesh;
    use vertifins_core::IoError;

    // Empty / degenerate only must return EmptyMesh.
    assert!(matches!(
        Mesh::from_flat_f32("empty", &[]),
        Err(IoError::EmptyMesh)
    ));
    let degen = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 2.0, 0.0, 0.0];
    assert!(matches!(
        Mesh::from_flat_f32("degen", &degen),
        Err(IoError::EmptyMesh)
    ));

    // Take tall-blade triangles, flip winding inward, append 1 degenerate tri, flatten to f32.
    let blade = sample_by_id("tall-blade").unwrap();
    let expected_count = blade.triangles.len();
    let mut flat = Vec::with_capacity((expected_count + 1) * 9);
    for t in &blade.triangles {
        for v in [t[0], t[2], t[1]] {
            flat.push(v[0] as f32);
            flat.push(v[1] as f32);
            flat.push(v[2] as f32);
        }
    }
    flat.extend_from_slice(&degen);

    let mesh = Mesh::from_flat_f32("step-blade", &flat).expect("valid tessellated mesh");
    assert_eq!(mesh.triangles.len(), expected_count);
    assert!(
        signed_volume(&mesh.triangles) > 100.0,
        "winding must be normalized outward"
    );
}
