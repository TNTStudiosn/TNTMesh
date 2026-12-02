use std::{
    io::{BufWriter, Write},
    path::Path,
};

use glam::DVec3;
use quick_xml::escape::escape;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use crate::{Bounds, Error, Mesh, Object, Project, Result, Transform, validate_solid};

const MODEL_ENTRY: &str = "3D/3dmodel.model";
const CORE_NS: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>"#;
const RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="model" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#;

#[derive(Clone, Copy)]
pub enum Scope {
    Assembly { selected: Option<u64> },
    Bed(usize),
}

pub fn write(
    path: &Path,
    project: &Project,
    scope: Scope,
    replace: bool,
    checkpoint: impl Fn() -> Result<()>,
) -> Result<()> {
    if let Scope::Bed(bed) = scope
        && project
            .print_status(bed)
            .iter()
            .any(|part| !part.ready_to_export())
    {
        return Err(Error::Invalid(
            "Resolve the print bed warnings before exporting 3MF",
        ));
    }
    let mut materials = Vec::new();
    let mut parts = Vec::new();
    for object in project.objects.iter().filter(|object| {
        object.visible
            && match scope {
                Scope::Assembly { selected } => selected.is_none_or(|id| object.id == id),
                Scope::Bed(bed) => object.print_placement().plate == bed,
            }
    }) {
        checkpoint()?;
        validate_solid(&object.mesh).map_err(|source| Error::ExportSolid {
            part: object.name.clone(),
            source: Box::new(source),
        })?;
        let transform = match scope {
            Scope::Assembly { .. } => object.transform,
            Scope::Bed(_) => object.print_transform(),
        };
        transform.validate()?;
        let material = part_material(project, object).map(|material| {
            if let Some(index) = materials.iter().position(|value| value == &material) {
                index
            } else {
                materials.push(material);
                materials.len() - 1
            }
        });
        parts.push(Part {
            object,
            transform,
            material,
        });
    }
    if parts.is_empty() {
        return Err(Error::Invalid("There are no visible parts to export"));
    }
    let shift = match scope {
        Scope::Bed(bed) => project.bed_printer(bed).bed().front_left_shift(),
        Scope::Assembly { .. } => {
            let bounds = parts
                .iter()
                .map(|part| part.transform.bounds(&part.object.mesh))
                .reduce(Bounds::union)
                .expect("nonempty export");
            -bounds.min.min(DVec3::ZERO)
        }
    };
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut archive = ZipWriter::new(BufWriter::new(file.as_file_mut()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        archive.start_file("[Content_Types].xml", options)?;
        archive.write_all(CONTENT_TYPES.as_bytes())?;
        archive.start_file("_rels/.rels", options)?;
        archive.write_all(RELATIONSHIPS.as_bytes())?;
        archive.start_file(MODEL_ENTRY, options)?;
        write_model(&mut archive, &parts, &materials, shift, &checkpoint)?;
        archive.finish()?.flush()?;
    }
    file.as_file().sync_all()?;
    checkpoint()?;
    if replace {
        file.persist(path)
    } else {
        file.persist_noclobber(path)
    }
    .map_err(|error| error.error)?;
    Ok(())
}

struct Part<'a> {
    object: &'a Object,
    transform: Transform,
    material: Option<usize>,
}

type Material = (String, [u8; 3]);

fn part_material(project: &Project, object: &Object) -> Option<Material> {
    let name = xml_text(project.part_material(object).trim());
    let color = project.part_color(object);
    if name.is_empty() && color.is_none() {
        return None;
    }
    let color = color.unwrap_or([180, 184, 190]);
    let name = if name.is_empty() {
        let [r, g, b] = color;
        format!("Color #{r:02X}{g:02X}{b:02X}")
    } else {
        name
    };
    Some((name, color))
}

fn xml_text(value: &str) -> String {
    value
        .chars()
        .filter(|character| {
            !character.is_control() && !matches!(character, '\u{fffe}' | '\u{ffff}')
        })
        .collect()
}

fn write_model(
    mut output: impl Write,
    parts: &[Part<'_>],
    materials: &[Material],
    shift: DVec3,
    checkpoint: &impl Fn() -> Result<()>,
) -> Result<()> {
    writeln!(output, r#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
    writeln!(output, r#"<model unit="millimeter" xmlns="{CORE_NS}">"#)?;
    writeln!(output, "<resources>")?;
    if !materials.is_empty() {
        writeln!(output, r#"<basematerials id="1">"#)?;
        for (name, [r, g, b]) in materials {
            writeln!(
                output,
                r##"<base name="{}" displaycolor="#{r:02X}{g:02X}{b:02X}"/>"##,
                escape(name)
            )?;
        }
        writeln!(output, "</basematerials>")?;
    }
    for (index, part) in parts.iter().enumerate() {
        checkpoint()?;
        let object_id = index + 2;
        let name = xml_text(&part.object.name);
        write!(
            output,
            r#"<object id="{object_id}" name="{}" partnumber="{}" type="model""#,
            escape(&name),
            part.object.id
        )?;
        if let Some(material) = part.material {
            write!(output, r#" pid="1" pindex="{material}""#)?;
        }
        writeln!(output, ">")?;
        write_mesh(
            &mut output,
            &part.object.mesh,
            part.transform,
            shift,
            checkpoint,
        )?;
        writeln!(output, "</object>")?;
    }
    writeln!(output, "</resources>\n<build>")?;
    for index in 0..parts.len() {
        writeln!(output, r#"<item objectid="{}"/>"#, index + 2)?;
    }
    writeln!(output, "</build>\n</model>")?;
    Ok(())
}

fn write_mesh(
    mut output: impl Write,
    mesh: &Mesh,
    transform: Transform,
    shift: DVec3,
    checkpoint: &impl Fn() -> Result<()>,
) -> Result<()> {
    let rotation = transform.rotation();
    let reflected = transform.scale.x.is_sign_negative()
        ^ transform.scale.y.is_sign_negative()
        ^ transform.scale.z.is_sign_negative();
    writeln!(output, "<mesh>\n<vertices>")?;
    for points in mesh.vertices().chunks(8192) {
        checkpoint()?;
        for point in points {
            let position = rotation * (*point * transform.scale) + transform.position + shift;
            let [x, y, z] = position.to_array().map(|value| value.max(0.0));
            writeln!(output, r#"<vertex x="{x}" y="{y}" z="{z}"/>"#)?;
        }
    }
    writeln!(output, "</vertices>\n<triangles>")?;
    for triangles in mesh.triangles().chunks(8192) {
        checkpoint()?;
        for &[a, b, c] in triangles {
            let (b, c) = if reflected { (c, b) } else { (b, c) };
            writeln!(output, r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#)?;
        }
    }
    writeln!(output, "</triangles>\n</mesh>")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{fs, io::Read};

    use manifold_csg::Manifold;
    use roxmltree::Document;
    use zip::ZipArchive;

    use super::*;
    use crate::{
        Printer,
        geometry::from_solid,
        material::{Family, MaterialProfile},
    };

    #[test]
    fn reimports_the_bed_with_its_objects_colors_names_and_mirrored_geometry()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let cube = from_solid(&Manifold::cube(18.0, 20.0, 14.0, true))?;
        let mut project = Project::default();
        project.material_profile = Some(std::sync::Arc::new(MaterialProfile {
            name: "Resina & café".into(),
            family: Family::StandardResin,
            color: Some([91, 185, 20]),
            ..MaterialProfile::default()
        }));
        let name = "Parte «A» & \"B\" <1>";
        let a = project.add(name.into(), cube.clone(), false)?;
        let b = project.add("Parte B".into(), cube.clone(), false)?;
        let different_bed = project.add("Other bed".into(), cube.clone(), false)?;
        let hidden = project.add("Hidden source".into(), cube, false)?;
        project.object_mut(hidden).unwrap().visible = false;
        let first = project.object_mut(a).unwrap();
        first.transform.scale.x = -1.0;
        first.print_assignment.color = Some([18, 52, 86]);
        let fdm = &mut project.object_mut(different_bed).unwrap().print_assignment;
        fdm.printer = Some(Printer::BambuA1Mini);
        fdm.material = Some("PETG".into());
        project.arrange_print(|| Ok(()))?;
        let part = project.object(a).unwrap();
        let plate = part.print_placement().plate;
        assert_eq!(project.object(b).unwrap().print_placement().plate, plate);
        let expected = part.print_transform().bounds(&part.mesh);
        let shift = (project.bed_printer(plate).size() * 0.5).with_z(0.0);

        let folder = tempfile::tempdir()?;
        let path = folder.path().join("plate.3mf");
        write(&path, &project, Scope::Bed(plate), false, || Ok(()))?;
        let mut archive = ZipArchive::new(fs::File::open(&path)?)?;
        let mut xml = String::new();
        archive.by_name("_rels/.rels")?.read_to_string(&mut xml)?;
        assert!(xml.contains("Target=\"/3D/3dmodel.model\""));
        xml.clear();
        archive
            .by_name("[Content_Types].xml")?
            .read_to_string(&mut xml)?;
        assert!(xml.contains("application/vnd.ms-package.3dmanufacturing-3dmodel+xml"));
        xml.clear();
        archive.by_name(MODEL_ENTRY)?.read_to_string(&mut xml)?;
        let document = Document::parse(&xml)?;
        assert_eq!(
            document.root_element().tag_name().namespace(),
            Some(CORE_NS)
        );
        assert_eq!(
            document.root_element().attribute("unit"),
            Some("millimeter")
        );
        let objects: Vec<_> = document
            .descendants()
            .filter(|node| node.has_tag_name("object"))
            .collect();
        assert_eq!(objects.len(), 2);
        assert_eq!(
            document
                .descendants()
                .filter(|node| node.has_tag_name("item"))
                .count(),
            2
        );
        let object = objects[0];
        assert_eq!(object.attribute("name"), Some(name));
        let index: usize = object
            .attribute("pindex")
            .ok_or("missing material index")?
            .parse()?;
        let base = document
            .descendants()
            .filter(|node| node.has_tag_name("base"))
            .nth(index)
            .ok_or("missing base material")?;
        assert_eq!(base.attribute("displaycolor"), Some("#123456"));
        assert_eq!(base.attribute("name"), Some("Resina & café"));
        let other_index = objects[1]
            .attribute("pindex")
            .ok_or("missing inherited material index")?
            .parse()?;
        let inherited = document
            .descendants()
            .filter(|node| node.has_tag_name("base"))
            .nth(other_index)
            .ok_or("missing inherited material")?;
        assert_eq!(inherited.attribute("displaycolor"), Some("#5BB914"));
        assert_eq!(inherited.attribute("name"), Some("Resina & café"));

        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        for node in object.descendants() {
            if node.has_tag_name("vertex") {
                let number = |axis| node.attribute(axis).unwrap().parse::<f64>();
                vertices.push(DVec3::new(number("x")?, number("y")?, number("z")?));
            }
            if node.has_tag_name("triangle") {
                let index = |axis| node.attribute(axis).unwrap().parse::<u32>();
                triangles.push([index("v1")?, index("v2")?, index("v3")?]);
            }
        }
        let reopened = Mesh::new(vertices, triangles)?;
        assert!((validate_solid(&reopened)? - 18.0 * 20.0 * 14.0).abs() < 1e-8);
        assert!(
            (reopened.bounds().min - (expected.min + shift))
                .abs()
                .max_element()
                < 1e-8
        );
        assert!(
            (reopened.bounds().max - (expected.max + shift))
                .abs()
                .max_element()
                < 1e-8
        );
        Ok(())
    }

    #[test]
    fn refuses_open_meshes_and_leaves_existing_files_unchanged_on_cancel() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("model.3mf");
        fs::write(&path, b"previous contents")?;
        let mut project = Project::default();
        let cube = project.add(
            "Solid".into(),
            from_solid(&Manifold::cube(20.0, 20.0, 20.0, true))?,
            false,
        )?;
        let open = project.add(
            "Open".into(),
            Mesh::new(vec![DVec3::ZERO, DVec3::X, DVec3::Y], vec![[0, 1, 2]])?,
            false,
        )?;
        assert!(
            matches!(write(&path, &project, Scope::Assembly { selected: None }, true, || Ok(())),
            Err(Error::ExportSolid { part, .. }) if part == "Open")
        );

        let scope = Scope::Assembly {
            selected: Some(cube),
        };
        assert!(write(&path, &project, scope, false, || Ok(())).is_err());
        let checks = std::cell::Cell::new(0);
        assert!(
            write(&path, &project, scope, true, || {
                checks.set(checks.get() + 1);
                if checks.get() == 4 {
                    Err(Error::Invalid("Canceled"))
                } else {
                    Ok(())
                }
            })
            .is_err()
        );
        assert_eq!(checks.get(), 4);
        assert_eq!(fs::read(&path)?, b"previous contents");
        assert!(project.object(open).unwrap().visible);
        Ok(())
    }
}
