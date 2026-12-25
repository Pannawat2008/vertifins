use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

use glam::{DMat4, DVec3};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::io::{ImportedModel, IoError};
use crate::mesh::{Mesh, Tri};
use crate::session::VertiFinsSession;

const NS_CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
const CT_MODEL: &str = "application/vnd.ms-package.3dmanufacturing-3dmodel+xml";
const CT_RELS: &str = "application/vnd.openxmlformats-package.relationships+xml";
const REL_3DMODEL: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";
const SESSION_PART: &str = "Metadata/vertifins_session.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MaterialExportMode {
    #[default]
    Unified,
    SeparateTines,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MaterialExportFormat {
    #[default]
    BambuOrcaPrusa3,
    PrusaSlicer2,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Export3mfOptions {
    pub separate_objects: bool,
    pub material_mode: MaterialExportMode,
    pub material_format: MaterialExportFormat,
    pub embed_session: bool,
    pub bed_x: f64,
    pub bed_y: f64,
}

impl Default for Export3mfOptions {
    fn default() -> Self {
        Self {
            separate_objects: false,
            material_mode: MaterialExportMode::Unified,
            material_format: MaterialExportFormat::BambuOrcaPrusa3,
            embed_session: true,
            bed_x: 256.0,
            bed_y: 256.0,
        }
    }
}

fn esc_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

fn fmt_coord(n: f64) -> String {
    if !n.is_finite() {
        return "0".into();
    }
    let s = format!("{n:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.to_string()
    }
}

fn mesh_xml(tris: &[Tri]) -> (String, Vec<usize>) {
    let mut index: HashMap<(i64, i64, i64), usize> = HashMap::with_capacity(tris.len());
    let mut verts: Vec<[f64; 3]> = Vec::new();
    let mut faces: Vec<[usize; 3]> = Vec::with_capacity(tris.len());
    let mut kept = Vec::with_capacity(tris.len());

    let key_of = |p: [f64; 3]| {
        (
            (p[0] * 1e6).round() as i64,
            (p[1] * 1e6).round() as i64,
            (p[2] * 1e6).round() as i64,
        )
    };

    for (ti, t) in tris.iter().enumerate() {
        let mut idx = [0usize; 3];
        for i in 0..3 {
            let p = t[i];
            let k = key_of(p);
            let vi = match index.get(&k) {
                Some(&v) => v,
                None => {
                    let v = verts.len();
                    index.insert(k, v);
                    verts.push(p);
                    v
                }
            };
            idx[i] = vi;
        }
        if idx[0] != idx[1] && idx[1] != idx[2] && idx[0] != idx[2] {
            faces.push(idx);
            kept.push(ti);
        }
    }

    let mut xml = String::with_capacity(verts.len() * 44 + faces.len() * 38 + 64);
    xml.push_str("<mesh><vertices>");
    for p in verts {
        xml.push_str(&format!(
            "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>",
            fmt_coord(p[0]),
            fmt_coord(p[1]),
            fmt_coord(p[2])
        ));
    }
    xml.push_str("</vertices><triangles>");
    for f in faces {
        xml.push_str(&format!(
            "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>",
            f[0], f[1], f[2]
        ));
    }
    xml.push_str("</triangles></mesh>");
    (xml, kept)
}

/// Export model, fin bodies, and tines as a multi-body millimeter 3MF archive.
pub fn export_threemf(
    title: &str,
    model_tris: &[Tri],
    body_tris: &[Tri],
    tine_tris: &[Tri],
    opts: &Export3mfOptions,
    session: Option<&VertiFinsSession>,
) -> Result<Vec<u8>, IoError> {
    let mut objects = Vec::new();
    let mut items = Vec::new();
    let mut cfg_bambu = Vec::new();
    let mut cfg_prusa3 = Vec::new();
    let mut cfg_prusa2 = Vec::new();
    let mut uses_prusa2 = false;

    let name_esc = esc_xml(title);
    let (model_mesh_xml, _) = mesh_xml(model_tris);
    objects.push(format!(
        "<object id=\"1\" type=\"model\" name=\"{name_esc}\">{model_mesh_xml}</object>"
    ));

    let has_body = !body_tris.is_empty();
    let has_tines = !tine_tris.is_empty();
    let has_supports = has_body || has_tines;

    if !has_supports {
        items.push(1usize);
    } else if opts.material_mode == MaterialExportMode::SeparateTines && has_body && has_tines {
        if opts.separate_objects {
            match opts.material_format {
                MaterialExportFormat::BambuOrcaPrusa3 => {
                    let (bxml, _) = mesh_xml(body_tris);
                    let (txml, _) = mesh_xml(tine_tris);
                    let body_label = format!("{title} support bodies");
                    let tine_label = format!("{title} tines");
                    objects.push(format!(
                        "<object id=\"2\" type=\"model\" name=\"{}\">{bxml}</object>",
                        esc_xml(&body_label)
                    ));
                    objects.push(format!(
                        "<object id=\"3\" type=\"model\" name=\"{}\">{txml}</object>",
                        esc_xml(&tine_label)
                    ));
                    objects.push(format!(
                        "<object id=\"4\" type=\"model\" name=\"{name_esc} supports\"><components><component objectid=\"2\"/><component objectid=\"3\"/></components></object>"
                    ));
                    cfg_bambu.push(format!(
                        "<object id=\"4\"><metadata key=\"name\" value=\"{name_esc} supports\"/><part id=\"2\" subtype=\"normal_part\"><metadata key=\"name\" value=\"{}\"/></part><part id=\"3\" subtype=\"normal_part\"><metadata key=\"name\" value=\"{}\"/></part></object>",
                        esc_xml(&body_label),
                        esc_xml(&tine_label)
                    ));
                    cfg_prusa3.push(serde_json::json!({
                        "id": 4,
                        "object_settings": {},
                        "volumes": [
                            {"id": 2, "type": "ModelPart", "volume_settings": {}},
                            {"id": 3, "type": "ModelPart", "volume_settings": {}}
                        ]
                    }));
                    items.push(1);
                    items.push(4);
                }
                MaterialExportFormat::PrusaSlicer2 => {
                    uses_prusa2 = true;
                    let mut combined = Vec::with_capacity(body_tris.len() + tine_tris.len());
                    combined.extend_from_slice(body_tris);
                    let body_end = combined.len();
                    combined.extend_from_slice(tine_tris);
                    let (cxml, kept) = mesh_xml(&combined);
                    let split_pos = kept
                        .iter()
                        .position(|&ti| ti >= body_end)
                        .unwrap_or(kept.len());
                    let body_last = split_pos.saturating_sub(1);
                    let total = kept.len();
                    objects.push(format!(
                        "<object id=\"2\" type=\"model\" name=\"{name_esc} supports\">{cxml}</object>"
                    ));
                    let mut vols = String::new();
                    if split_pos > 0 {
                        vols.push_str(&format!(
                            "<volume firstid=\"0\" lastid=\"{body_last}\"><metadata type=\"volume\" key=\"name\" value=\"{} support bodies\"/><metadata type=\"volume\" key=\"volume_type\" value=\"ModelPart\"/></volume>",
                            esc_xml(title)
                        ));
                    }
                    if split_pos < total {
                        vols.push_str(&format!(
                            "<volume firstid=\"{split_pos}\" lastid=\"{}\"><metadata type=\"volume\" key=\"name\" value=\"{} tines\"/><metadata type=\"volume\" key=\"volume_type\" value=\"ModelPart\"/></volume>",
                            total - 1,
                            esc_xml(title)
                        ));
                    }
                    cfg_prusa2.push(format!(
                        "<object id=\"2\" instances_count=\"1\"><metadata type=\"object\" key=\"name\" value=\"{name_esc} supports\"/>{vols}</object>"
                    ));
                    items.push(1);
                    items.push(2);
                }
            }
        } else {
            // Locked single assembly carrying model + support bodies + tines.
            let (bxml, _) = mesh_xml(body_tris);
            let (txml, _) = mesh_xml(tine_tris);
            objects.push(format!(
                "<object id=\"2\" type=\"model\" name=\"{name_esc} support bodies\">{bxml}</object>"
            ));
            objects.push(format!(
                "<object id=\"3\" type=\"model\" name=\"{name_esc} tines\">{txml}</object>"
            ));
            objects.push(format!(
                "<object id=\"4\" type=\"model\" name=\"{name_esc}\"><components><component objectid=\"1\"/><component objectid=\"2\"/><component objectid=\"3\"/></components></object>"
            ));
            items.push(4);
        }
    } else {
        let mut all_supports = Vec::with_capacity(body_tris.len() + tine_tris.len());
        all_supports.extend_from_slice(body_tris);
        all_supports.extend_from_slice(tine_tris);
        let (sxml, _) = mesh_xml(&all_supports);
        objects.push(format!(
            "<object id=\"2\" type=\"model\" name=\"{name_esc} supports\">{sxml}</object>"
        ));
        if opts.separate_objects {
            items.push(1);
            items.push(2);
        } else {
            objects.push(format!(
                "<object id=\"3\" type=\"model\" name=\"{name_esc}\"><components><component objectid=\"1\"/><component objectid=\"2\"/></components></object>"
            ));
            items.push(3);
        }
    }

    let tx = (opts.bed_x * 0.5).max(50.0);
    let ty = (opts.bed_y * 0.5).max(50.0);
    let transform = if opts.separate_objects && has_supports {
        format!(
            " transform=\"1 0 0 0 1 0 0 0 1 {} {} 0\"",
            fmt_coord(tx),
            fmt_coord(ty)
        )
    } else {
        String::new()
    };
    let build_xml: String = items
        .iter()
        .map(|id| format!("<item objectid=\"{id}\"{transform}/>"))
        .collect();

    let extra_ns = if uses_prusa2 {
        " xmlns:slic3rpe=\"http://schemas.slic3r.org/3mf/2017/06\""
    } else {
        ""
    };
    let prusa_ver = if uses_prusa2 {
        "<metadata name=\"slic3rpe:Version3mf\">1</metadata>"
    } else {
        ""
    };

    let model_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"{NS_CORE}\"{extra_ns}>\
<metadata name=\"Application\">VertiFins</metadata>{prusa_ver}\
<metadata name=\"Title\">{name_esc}</metadata>\
<resources>{}</resources><build>{build_xml}</build></model>",
        objects.join("")
    );

    let content_types = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"{CT_RELS}\"/>\
<Default Extension=\"model\" ContentType=\"{CT_MODEL}\"/>\
<Default Extension=\"json\" ContentType=\"application/json\"/>\
<Default Extension=\"config\" ContentType=\"application/xml\"/></Types>"
    );

    let rels = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rel0\" Target=\"/3D/3dmodel.model\" Type=\"{REL_3DMODEL}\"/></Relationships>"
    );

    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buf);
        let zopts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let mut add = |path: &str, data: &[u8]| -> Result<(), IoError> {
            zip.start_file(path, zopts)
                .map_err(|e| IoError::Invalid3mf(e.to_string()))?;
            zip.write_all(data)
                .map_err(|e| IoError::Invalid3mf(e.to_string()))?;
            Ok(())
        };

        add("[Content_Types].xml", content_types.as_bytes())?;
        add("_rels/.rels", rels.as_bytes())?;
        add("3D/3dmodel.model", model_xml.as_bytes())?;

        if !cfg_prusa2.is_empty() {
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>{}</config>",
                cfg_prusa2.join("")
            );
            add("Metadata/Slic3r_PE_model.config", xml.as_bytes())?;
        }
        if !cfg_bambu.is_empty() {
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>{}</config>",
                cfg_bambu.join("")
            );
            add("Metadata/model_settings.config", xml.as_bytes())?;
        }
        if !cfg_prusa3.is_empty() {
            let json = serde_json::json!({ "objects": cfg_prusa3 });
            add(
                "Metadata/PrusaSlicer3_project.json",
                serde_json::to_string(&json)
                    .map_err(|e| IoError::Invalid3mf(e.to_string()))?
                    .as_bytes(),
            )?;
        }
        if opts.embed_session {
            if let Some(sess) = session {
                let sjson =
                    serde_json::to_vec(sess).map_err(|e| IoError::Invalid3mf(e.to_string()))?;
                add(SESSION_PART, &sjson)?;
            }
        }
        zip.finish()
            .map_err(|e| IoError::Invalid3mf(e.to_string()))?;
    }
    Ok(buf.into_inner())
}

#[derive(Default)]
struct ThreeMfObject {
    mesh_tris: Vec<Tri>,
    components: Vec<(String, String, DMat4)>, // (path, object_id, transform)
}

#[derive(Default)]
struct ModelDoc {
    unit_scale: f64,
    objects: HashMap<String, ThreeMfObject>,
    build_items: Vec<(String, DMat4)>,
}

pub fn parse_threemf(fallback_name: &str, bytes: &[u8]) -> Result<ImportedModel, IoError> {
    let cursor = Cursor::new(bytes);
    let mut archive =
        ZipArchive::new(cursor).map_err(|e| IoError::Invalid3mf(format!("ZIP open: {e}")))?;

    // Check for embedded VertiFins session.
    let session: Option<VertiFinsSession> = archive.by_name(SESSION_PART).ok().and_then(|mut f| {
        let mut data = String::new();
        f.read_to_string(&mut data).ok()?;
        serde_json::from_str(&data).ok()
    });

    // Find primary 3dmodel.model path.
    let mut main_path = String::from("3D/3dmodel.model");
    if archive.by_name(&main_path).is_err() {
        for i in 0..archive.len() {
            if let Ok(entry) = archive.by_index(i) {
                if let Ok(n) = entry.name() {
                    if n.to_ascii_lowercase().ends_with(".model") {
                        main_path = n.into_owned();
                        break;
                    }
                }
            }
        }
    }

    let mut docs: HashMap<String, ModelDoc> = HashMap::new();
    let mut to_read = vec![main_path.clone()];
    while let Some(path) = to_read.pop() {
        let norm = normalize_zip_path(&path);
        if docs.contains_key(&norm) {
            continue;
        }
        let xml_str = {
            let mut found_name = None;
            if archive.by_name(&norm).is_ok() {
                found_name = Some(norm.clone());
            } else {
                for i in 0..archive.len() {
                    if let Ok(e) = archive.by_index(i) {
                        if let Ok(en) = e.name() {
                            if en.eq_ignore_ascii_case(&norm) {
                                found_name = Some(en.into_owned());
                                break;
                            }
                        }
                    }
                }
            }
            let Some(real_name) = found_name else {
                continue;
            };
            let mut entry = archive
                .by_name(&real_name)
                .map_err(|err| IoError::Invalid3mf(err.to_string()))?;
            let mut s = String::new();
            entry
                .read_to_string(&mut s)
                .map_err(|err| IoError::Invalid3mf(err.to_string()))?;
            s
        };
        let doc = parse_model_xml(&norm, &xml_str)?;
        for obj in doc.objects.values() {
            for (comp_path, _, _) in &obj.components {
                if !docs.contains_key(comp_path) {
                    to_read.push(comp_path.clone());
                }
            }
        }
        docs.insert(norm, doc);
    }

    let main_norm = normalize_zip_path(&main_path);
    let main_doc = docs
        .get(&main_norm)
        .ok_or_else(|| IoError::Invalid3mf("Missing 3D/3dmodel.model inside archive".into()))?;

    let mut tris = Vec::new();
    let unit = if main_doc.unit_scale > 0.0 {
        main_doc.unit_scale
    } else {
        1.0
    };

    // If a VertiFins session is embedded, only import object id="1" (the part itself, not baked supports).
    if session.is_some() {
        if let Some(part_obj) = main_doc.objects.get("1") {
            let mut stack = Vec::new();
            collect_object_tris(
                &docs,
                &main_norm,
                part_obj,
                DMat4::from_scale(DVec3::splat(unit)),
                &mut tris,
                &mut stack,
            );
        }
    } else {
        let base_mat = DMat4::from_scale(DVec3::splat(unit));
        for (oid, item_mat) in &main_doc.build_items {
            if let Some(obj) = main_doc.objects.get(oid) {
                let mut stack = Vec::new();
                collect_object_tris(
                    &docs,
                    &main_norm,
                    obj,
                    base_mat * *item_mat,
                    &mut tris,
                    &mut stack,
                );
            }
        }
        if tris.is_empty() {
            for obj in main_doc.objects.values() {
                if !obj.mesh_tris.is_empty() {
                    let mut stack = Vec::new();
                    collect_object_tris(&docs, &main_norm, obj, base_mat, &mut tris, &mut stack);
                }
            }
        }
    }

    if tris.is_empty() {
        return Err(IoError::EmptyMesh);
    }

    let name = session
        .as_ref()
        .map_or_else(|| fallback_name.to_string(), |s| s.model_name.clone());
    Ok(ImportedModel {
        mesh: Mesh::new(name, tris),
        session,
    })
}

fn collect_object_tris(
    docs: &HashMap<String, ModelDoc>,
    doc_path: &str,
    obj: &ThreeMfObject,
    world: DMat4,
    out: &mut Vec<Tri>,
    visited: &mut Vec<(String, String)>,
) {
    for t in &obj.mesh_tris {
        let p0 = world.transform_point3(DVec3::from_array(t[0])).to_array();
        let p1 = world.transform_point3(DVec3::from_array(t[1])).to_array();
        let p2 = world.transform_point3(DVec3::from_array(t[2])).to_array();
        out.push([p0, p1, p2]);
    }
    for (comp_path, comp_id, mat) in &obj.components {
        let key = (comp_path.clone(), comp_id.clone());
        if visited.contains(&key) {
            continue;
        }
        let target_doc_path = if comp_path.is_empty() {
            doc_path
        } else {
            comp_path.as_str()
        };
        if let Some(doc) = docs.get(target_doc_path) {
            if let Some(child) = doc.objects.get(comp_id) {
                visited.push(key);
                collect_object_tris(docs, target_doc_path, child, world * *mat, out, visited);
                visited.pop();
            }
        }
    }
}

fn parse_model_xml(default_path: &str, xml: &str) -> Result<ModelDoc, IoError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut doc = ModelDoc {
        unit_scale: 1.0,
        ..Default::default()
    };
    let mut cur_obj_id: Option<String> = None;
    let mut cur_obj = ThreeMfObject::default();
    let mut cur_verts: Vec<[f64; 3]> = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let qname = e.name();
                let local = local_name(qname.as_ref());
                match local {
                    "model" => {
                        if let Some(u) = attr_val(e, "unit") {
                            doc.unit_scale = unit_to_mm(&u);
                        }
                    }
                    "object" => {
                        cur_obj_id = attr_val(e, "id");
                        cur_obj = ThreeMfObject::default();
                        cur_verts.clear();
                    }
                    "vertices" => cur_verts.clear(),
                    "vertex" => handle_vertex(e, &mut cur_verts),
                    "triangle" => handle_triangle(e, &cur_verts, &mut cur_obj.mesh_tris),
                    "component" => handle_component(e, default_path, &mut cur_obj.components),
                    "item" => handle_item(e, &mut doc.build_items),
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) => {
                let qname = e.name();
                let local = local_name(qname.as_ref());
                match local {
                    "vertex" => handle_vertex(e, &mut cur_verts),
                    "triangle" => handle_triangle(e, &cur_verts, &mut cur_obj.mesh_tris),
                    "component" => handle_component(e, default_path, &mut cur_obj.components),
                    "item" => handle_item(e, &mut doc.build_items),
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => {
                if local_name(e.name().as_ref()) == "object" {
                    if let Some(id) = cur_obj_id.take() {
                        doc.objects.insert(id, std::mem::take(&mut cur_obj));
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(IoError::Invalid3mf(format!("XML parse error: {e}"))),
            _ => {}
        }
        buf.clear();
    }

    Ok(doc)
}

fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn attr_val(e: &BytesStart<'_>, target_local: &str) -> Option<String> {
    for attr in e.attributes().flatten() {
        if local_name(attr.key.as_ref()) == target_local {
            return Some(attr.value.into_owned());
        }
    }
    None
}

fn handle_vertex(e: &BytesStart<'_>, verts: &mut Vec<[f64; 3]>) {
    let (Some(xs), Some(ys), Some(zs)) = (attr_val(e, "x"), attr_val(e, "y"), attr_val(e, "z"))
    else {
        return;
    };
    if let (Ok(x), Ok(y), Ok(z)) = (xs.parse::<f64>(), ys.parse::<f64>(), zs.parse::<f64>()) {
        if x.is_finite() && y.is_finite() && z.is_finite() {
            verts.push([x, y, z]);
        }
    }
}

fn handle_triangle(e: &BytesStart<'_>, verts: &[[f64; 3]], tris: &mut Vec<Tri>) {
    let (Some(a), Some(b), Some(c)) = (attr_val(e, "v1"), attr_val(e, "v2"), attr_val(e, "v3"))
    else {
        return;
    };
    if let (Ok(i0), Ok(i1), Ok(i2)) = (a.parse::<usize>(), b.parse::<usize>(), c.parse::<usize>()) {
        if i0 < verts.len() && i1 < verts.len() && i2 < verts.len() {
            tris.push([verts[i0], verts[i1], verts[i2]]);
        }
    }
}

fn handle_component(
    e: &BytesStart<'_>,
    default_path: &str,
    comps: &mut Vec<(String, String, DMat4)>,
) {
    let Some(oid) = attr_val(e, "objectid") else {
        return;
    };
    let path = attr_val(e, "path")
        .map(|p| normalize_zip_path(&p))
        .unwrap_or_else(|| default_path.to_string());
    let mat = attr_val(e, "transform")
        .map(|t| parse_3mf_transform(&t))
        .unwrap_or(DMat4::IDENTITY);
    comps.push((path, oid, mat));
}

fn handle_item(e: &BytesStart<'_>, items: &mut Vec<(String, DMat4)>) {
    let Some(oid) = attr_val(e, "objectid") else {
        return;
    };
    let mat = attr_val(e, "transform")
        .map(|t| parse_3mf_transform(&t))
        .unwrap_or(DMat4::IDENTITY);
    items.push((oid, mat));
}

fn normalize_zip_path(p: &str) -> String {
    p.trim_start_matches('/').to_string()
}

fn unit_to_mm(unit: &str) -> f64 {
    match unit.to_ascii_lowercase().as_str() {
        "micron" => 0.001,
        "millimeter" => 1.0,
        "centimeter" => 10.0,
        "inch" => 25.4,
        "foot" => 304.8,
        "meter" => 1000.0,
        _ => 1.0,
    }
}

/// 3MF affine transform: 12 floats `m00 m01 m02 m10 m11 m12 m20 m21 m22 m30 m31 m32` (row-vector convention).
fn parse_3mf_transform(s: &str) -> DMat4 {
    let vals: Vec<f64> = s
        .split_whitespace()
        .filter_map(|t| t.parse::<f64>().ok())
        .collect();
    if vals.len() != 12 {
        return DMat4::IDENTITY;
    }
    DMat4::from_cols_array(&[
        vals[0], vals[1], vals[2], 0.0, vals[3], vals[4], vals[5], 0.0, vals[6], vals[7], vals[8],
        0.0, vals[9], vals[10], vals[11], 1.0,
    ])
}
