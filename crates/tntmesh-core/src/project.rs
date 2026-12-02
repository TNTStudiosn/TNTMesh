use std::{
    collections::HashSet,
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
    sync::Arc,
};

use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::boolean::{self, Edit as BooleanEdit, Operation, Region};
use crate::decoration::{Placement, Stencil, SurfaceMode};
use crate::pattern::{Edit as PatternEdit, Pattern};
use crate::print_layout::{
    PrintAssignment, PrintGrouping, PrintPlacement, default_gap, valid_material, validate_gap,
};
use crate::{Bounds, Connector, Error, Mesh, Plane, Printer, Result, Transform, connect, split};

const LEGACY_MAGIC: &[u8; 8] = b"TNTM\x01\0\0\0";
const CONNECTORS_MAGIC: &[u8; 8] = b"TNTM\x02\0\0\0";
const PRINT_LAYOUT_MAGIC: &[u8; 8] = b"TNTM\x03\0\0\0";
const ASSIGNMENTS_MAGIC: &[u8; 8] = b"TNTM\x04\0\0\0";
const PRINTERS_MAGIC: &[u8; 8] = b"TNTM\x05\0\0\0";
const MATERIALS_MAGIC: &[u8; 8] = b"TNTM\x06\0\0\0";
const BOOLEANS_MAGIC: &[u8; 8] = b"TNTM\x07\0\0\0";
const PATTERNS_MAGIC: &[u8; 8] = b"TNTM\x08\0\0\0";
const MAX_PROJECT_BYTES: u64 = 512 * 1024 * 1024;
pub(crate) const MAX_OBJECTS: usize = 512;
const MAX_PROJECT_TRIANGLES: usize = 10_000_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Object {
    pub id: u64,
    pub name: String,
    pub mesh: Arc<Mesh>,
    pub transform: Transform,
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print: Option<PrintPlacement>,
    #[serde(default, skip_serializing_if = "PrintAssignment::is_empty")]
    pub print_assignment: PrintAssignment,
}

impl Object {
    pub fn bounds(&self) -> Bounds {
        self.transform.bounds(&self.mesh)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Joint {
    pub source: u64,
    pub pieces: [u64; 2],
    pub plane: Plane,
    pub connector: Option<(DVec3, Connector)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    additional_connectors: Vec<(DVec3, Connector)>,
}

impl Joint {
    pub fn connectors(&self) -> impl Iterator<Item = (DVec3, Connector)> + '_ {
        self.connector
            .into_iter()
            .chain(self.additional_connectors.iter().copied())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Decoration {
    source: u64,
    model: u64,
    insert: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub printer: Printer,
    #[serde(default)]
    pub material: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_profile: Option<Arc<crate::material::MaterialProfile>>,
    #[serde(default = "default_gap")]
    pub print_gap: f64,
    #[serde(default, skip_serializing_if = "PrintGrouping::is_default")]
    pub print_grouping: PrintGrouping,
    pub objects: Vec<Object>,
    pub joints: Vec<Joint>,
    #[serde(default)]
    decorations: Vec<Decoration>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    boolean_edits: Vec<BooleanEdit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pattern_edits: Vec<PatternEdit>,
    next_id: u64,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            printer: Printer::default(),
            material: String::new(),
            material_profile: None,
            print_gap: default_gap(),
            print_grouping: PrintGrouping::default(),
            objects: Vec::new(),
            joints: Vec::new(),
            decorations: Vec::new(),
            boolean_edits: Vec::new(),
            pattern_edits: Vec::new(),
            next_id: 0,
        }
    }
}

impl Project {
    pub fn material_name(&self) -> &str {
        self.material_profile
            .as_ref()
            .map_or(&self.material, |profile| profile.name.as_str())
    }

    pub fn object(&self, id: u64) -> Option<&Object> {
        self.objects.iter().find(|object| object.id == id)
    }

    pub fn object_mut(&mut self, id: u64) -> Option<&mut Object> {
        self.objects.iter_mut().find(|object| object.id == id)
    }

    pub fn boolean_edits(&self) -> &[BooleanEdit] {
        &self.boolean_edits
    }

    pub fn pattern_edits(&self) -> &[PatternEdit] {
        &self.pattern_edits
    }

    pub fn apply_pattern(
        &mut self,
        source: u64,
        pattern: Pattern,
        label: &str,
        checkpoint: impl Fn() -> Result<()>,
    ) -> Result<Vec<u64>> {
        checkpoint()?;
        let source = self
            .object(source)
            .filter(|object| object.visible)
            .ok_or(Error::Invalid("Choose a visible model to repeat"))?;
        let transforms = pattern.placements(source)?;
        let mut staged = self.clone();
        let mut ids = Vec::with_capacity(transforms.len());
        let prior_copies: usize = self
            .pattern_edits
            .iter()
            .filter(|edit| edit.source == source.id)
            .map(|edit| edit.copies.len())
            .sum();
        for (index, transform) in transforms.into_iter().enumerate() {
            checkpoint()?;
            let suffix = format!(" · {label} {}", prior_copies + index + 1);
            let max_name = 1024_usize.saturating_sub(suffix.len());
            let end = source
                .name
                .char_indices()
                .map(|(i, _)| i)
                .chain([source.name.len()])
                .take_while(|&i| i <= max_name)
                .last()
                .unwrap_or(0);
            let name = format!("{}{}", &source.name[..end], suffix);
            let id = staged.insert(name, source.mesh.clone())?;
            let copy = staged.object_mut(id).expect("inserted copy");
            copy.transform = transform;
            copy.print_assignment = source.print_assignment.clone();
            let print = PrintPlacement {
                plate: source.print_placement().plate,
                position: transform.position - DVec3::Z * copy.bounds().min.z,
                rotation_deg: transform.rotation_deg,
            };
            print.validate(transform.scale)?;
            copy.print = Some(print);
            ids.push(id);
        }
        staged.pattern_edits.push(PatternEdit {
            source: source.id,
            pattern,
            copies: ids.clone(),
        });
        checkpoint()?;
        *self = staged;
        Ok(ids)
    }

    pub fn apply_boolean(
        &mut self,
        target: u64,
        tool: u64,
        operation: Operation,
        label: impl Fn(Region) -> String,
        checkpoint: impl Fn() -> Result<()>,
    ) -> Result<Vec<(u64, Region)>> {
        if target == tool {
            return Err(Error::Invalid("Choose two different models"));
        }
        let visible = |id| {
            self.object(id)
                .filter(|object| object.visible)
                .ok_or(Error::Invalid("Choose two visible models"))
        };
        let (target_object, tool_object) = (visible(target)?, visible(tool)?);
        let regions = boolean::build(target_object, tool_object, operation, &checkpoint)?;
        let mut result = self.clone();
        let mut pieces = Vec::with_capacity(regions.len());
        for (region, mesh) in regions {
            checkpoint()?;
            let source = if region == Region::Tool {
                tool_object
            } else {
                target_object
            };
            let id = result.insert(label(region), mesh)?;
            result
                .object_mut(id)
                .expect("inserted boolean result")
                .print_assignment = source.print_assignment.clone();
            pieces.push((id, region));
        }
        for id in [target, tool] {
            result
                .object_mut(id)
                .expect("verified boolean operand")
                .visible = false;
        }
        result.boolean_edits.push(BooleanEdit {
            target,
            tool,
            operation,
            results: pieces.iter().map(|&(id, _)| id).collect(),
        });
        checkpoint()?;
        *self = result;
        Ok(pieces)
    }

    pub fn visible_bounds(&self) -> Option<Bounds> {
        self.objects
            .iter()
            .filter(|o| o.visible)
            .map(Object::bounds)
            .reduce(Bounds::union)
    }

    pub fn add(&mut self, name: String, mesh: Mesh, place_on_bed: bool) -> Result<u64> {
        let bounds = mesh.bounds();
        let added = self.insert(name, mesh)?;
        if place_on_bed {
            let object = self.object_mut(added).expect("inserted object");
            let center = bounds.center();
            object.transform.position = -DVec3::new(center.x, center.y, bounds.min.z);
            object.print = Some(PrintPlacement {
                plate: 0,
                position: object.transform.position,
                rotation_deg: DVec3::ZERO,
            });
        }
        Ok(added)
    }

    fn insert(&mut self, name: String, mesh: impl Into<Arc<Mesh>>) -> Result<u64> {
        let mesh = mesh.into();
        if self.objects.len() >= MAX_OBJECTS
            || name.is_empty()
            || name.len() > 1024
            || self
                .objects
                .iter()
                .map(|o| o.mesh.triangles().len())
                .sum::<usize>()
                + mesh.triangles().len()
                > MAX_PROJECT_TRIANGLES
        {
            return Err(Error::Invalid(
                "The project exceeds the object, name or triangle limit",
            ));
        }
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(Error::Invalid("Object IDs exhausted"))?;
        let id = self.next_id;
        self.objects.push(Object {
            id,
            name,
            mesh,
            transform: Transform::default(),
            visible: true,
            print: None,
            print_assignment: PrintAssignment::default(),
        });
        Ok(id)
    }

    pub fn cut(&mut self, id: u64, plane: Plane) -> Result<[u64; 2]> {
        let source = self
            .object(id)
            .filter(|object| object.visible)
            .ok_or(Error::Invalid("Select a visible model to cut"))?;
        let [positive, negative] = split(&source.mesh.transformed(source.transform)?, plane)?;
        let name = source.name.clone();
        let assignment = source.print_assignment.clone();
        let before = self.objects.len();
        let a = self.insert(format!("{name} · A"), positive)?;
        let b = match self.insert(format!("{name} · B"), negative) {
            Ok(id) => id,
            Err(error) => {
                self.objects.truncate(before);
                self.next_id -= 1;
                return Err(error);
            }
        };
        self.object_mut(a).expect("inserted piece").print_assignment = assignment.clone();
        self.object_mut(b).expect("inserted piece").print_assignment = assignment;
        self.object_mut(id).expect("verified source").visible = false;
        self.joints.push(Joint {
            source: id,
            pieces: [a, b],
            plane,
            connector: None,
            additional_connectors: Vec::new(),
        });
        Ok([a, b])
    }

    pub fn add_connector(&mut self, id: u64, location: DVec3, spec: Connector) -> Result<()> {
        let index = self
            .joints
            .iter()
            .position(|joint| joint.pieces.contains(&id))
            .ok_or(Error::Invalid("Select a piece that was created by a cut"))?;
        let joint = &self.joints[index];
        spec.validate()?;
        let location = joint.plane.project(location);
        if !location.is_finite() {
            return Err(Error::Invalid("The connector position is invalid"));
        }
        if joint.connectors().any(|(point, existing)| {
            point.distance(location)
                <= spec.socket_radius() + existing.socket_radius() + spec.wall.max(existing.wall)
        }) {
            return Err(Error::Invalid(
                "Leave more space between the connector and the existing cavities",
            ));
        }
        let [a, b] = joint.pieces;
        let a_object = self
            .object(a)
            .filter(|object| object.visible && object.transform == Transform::default());
        let b_object = self
            .object(b)
            .filter(|object| object.visible && object.transform == Transform::default());
        let (Some(a_object), Some(b_object)) = (a_object, b_object) else {
            return Err(Error::Invalid(
                "Both pieces must be visible in their original cut positions",
            ));
        };
        let [socket, pin] = connect(&a_object.mesh, &b_object.mesh, joint.plane, location, spec)?;
        let count: usize = self
            .objects
            .iter()
            .filter(|object| object.id != a && object.id != b)
            .map(|object| object.mesh.triangles().len())
            .sum();
        if count + socket.triangles().len() + pin.triangles().len() > MAX_PROJECT_TRIANGLES {
            return Err(Error::Invalid(
                "The connector would exceed the project triangle limit",
            ));
        }
        self.object_mut(a).expect("verified piece").mesh = Arc::new(socket);
        self.object_mut(b).expect("verified piece").mesh = Arc::new(pin);
        let joint = &mut self.joints[index];
        if joint.connector.is_some() {
            joint.additional_connectors.push((location, spec));
        } else {
            joint.connector = Some((location, spec));
        }
        Ok(())
    }

    pub fn decorate_surface(
        &mut self,
        id: u64,
        stencil: &Stencil,
        placement: Placement,
        mode: SurfaceMode,
        depth: f64,
        name: &str,
    ) -> Result<u64> {
        let source = self
            .object(id)
            .filter(|object| object.visible)
            .ok_or(Error::Invalid("Choose a visible model to decorate"))?;
        if self.joints.iter().any(|joint| joint.pieces.contains(&id)) {
            return Err(Error::Invalid(
                "Decorate the model before cutting it into joined pieces",
            ));
        }
        let host = source.mesh.transformed(source.transform)?;
        let result = stencil.on_surface(&host, placement, mode, depth)?;
        let mut draft = self.clone();
        let model = draft.insert(format!("{} · {name}", source.name), result.base)?;
        let insert = result
            .insert
            .map(|mesh| draft.insert(name.to_owned(), mesh))
            .transpose()?;
        for piece in std::iter::once(model).chain(insert) {
            draft
                .object_mut(piece)
                .expect("inserted piece")
                .print_assignment = source.print_assignment.clone();
        }
        draft.object_mut(id).expect("verified source").visible = false;
        draft.decorations.push(Decoration {
            source: id,
            model,
            insert,
        });
        *self = draft;
        Ok(model)
    }

    pub fn clean_mesh_copy(&mut self, id: u64, suffix: &str) -> Result<u64> {
        let source = self
            .object(id)
            .filter(|object| object.visible)
            .ok_or(Error::Invalid("Choose a visible model to clean"))?;
        if self.joints.iter().any(|joint| joint.pieces.contains(&id)) {
            return Err(Error::Invalid(
                "Clean the source mesh before cutting it into joined pieces",
            ));
        }
        let clean = crate::mesh_health::cleanup(&source.mesh)?;
        let transform = source.transform;
        let placement = source.print;
        let assignment = source.print_assignment.clone();
        let copy = self.insert(format!("{} · {suffix}", source.name), clean)?;
        let cleaned = self.object_mut(copy).expect("inserted copy");
        cleaned.transform = transform;
        cleaned.print = placement;
        cleaned.print_assignment = assignment;
        self.object_mut(id).expect("verified source").visible = false;
        Ok(copy)
    }

    fn validate(&self) -> Result<()> {
        self.printer.validate()?;
        validate_gap(self.print_gap)?;
        if !valid_material(&self.material) {
            return Err(Error::Invalid(
                "The project contains an invalid material name",
            ));
        }
        if let Some(profile) = &self.material_profile {
            profile.validate()?;
            if !self.material.is_empty() {
                return Err(Error::Invalid(
                    "Choose a project material name or a saved profile",
                ));
            }
        }
        if self.objects.len() > MAX_OBJECTS
            || self.joints.len() > self.objects.len() / 2
            || self.decorations.len() > self.objects.len()
            || self.boolean_edits.len() > self.objects.len()
            || self.pattern_edits.len() > self.objects.len()
        {
            return Err(Error::Invalid("The project has too many objects or joints"));
        }
        let mut triangles = 0;
        let mut ids = HashSet::new();
        for object in &self.objects {
            if object.id == 0
                || object.id > self.next_id
                || !ids.insert(object.id)
                || object.name.is_empty()
                || object.name.len() > 1024
            {
                return Err(Error::Invalid(
                    "The project contains an invalid object record",
                ));
            }
            triangles += object.mesh.triangles().len();
            if triangles > MAX_PROJECT_TRIANGLES {
                return Err(Error::Invalid("The project exceeds the triangle limit"));
            }
            object.mesh.validate()?;
            object.transform.validate()?;
            object.print_assignment.validate()?;
            if object.print.is_some() {
                object.print_placement().validate(object.transform.scale)?;
            }
        }
        let mut sources = HashSet::new();
        let mut pieces = HashSet::new();
        for joint in &self.joints {
            if !ids.contains(&joint.source)
                || !sources.insert(joint.source)
                || joint.pieces.into_iter().any(|piece| {
                    piece <= joint.source || !ids.contains(&piece) || !pieces.insert(piece)
                })
            {
                return Err(Error::Invalid(
                    "The project contains an invalid cut relationship",
                ));
            }
            joint.plane.validate()?;
            if joint.connector.is_none() && !joint.additional_connectors.is_empty() {
                return Err(Error::Invalid(
                    "The project contains an invalid connector list",
                ));
            }
            for (point, connector) in joint.connectors() {
                if !point.is_finite()
                    || (joint.plane.normal.dot(point) - joint.plane.offset).abs() > 1e-7
                {
                    return Err(Error::Invalid(
                        "The project contains an invalid connector position",
                    ));
                }
                connector.validate()?;
            }
        }
        for decoration in &self.decorations {
            if !ids.contains(&decoration.source)
                || !sources.insert(decoration.source)
                || std::iter::once(decoration.model)
                    .chain(decoration.insert)
                    .any(|model| {
                        model <= decoration.source || !ids.contains(&model) || !pieces.insert(model)
                    })
            {
                return Err(Error::Invalid(
                    "The project contains an invalid decoration relationship",
                ));
            }
        }
        for edit in &self.boolean_edits {
            if !edit.operation.result_count(edit.results.len())
                || [edit.target, edit.tool]
                    .into_iter()
                    .any(|source| !ids.contains(&source) || !sources.insert(source))
                || edit.results.iter().any(|&piece| {
                    piece <= edit.target.max(edit.tool)
                        || !ids.contains(&piece)
                        || !pieces.insert(piece)
                })
            {
                return Err(Error::Invalid(
                    "The project contains an invalid boolean relationship",
                ));
            }
        }
        for edit in &self.pattern_edits {
            edit.pattern.validate()?;
            if !ids.contains(&edit.source)
                || edit.copies.len() != usize::from(edit.pattern.copies())
                || edit
                    .copies
                    .iter()
                    .any(|&id| id <= edit.source || !ids.contains(&id) || !pieces.insert(id))
            {
                return Err(Error::Invalid(
                    "The project contains an invalid pattern relationship",
                ));
            }
        }
        Ok(())
    }

    fn uses_new_printers(&self) -> bool {
        self.printer.introduced_in_schema_five()
            || self.objects.iter().any(|object| {
                object
                    .print_assignment
                    .printer
                    .as_ref()
                    .is_some_and(Printer::introduced_in_schema_five)
            })
    }

    fn uses_material_profiles(&self) -> bool {
        self.material_profile.is_some()
            || self
                .objects
                .iter()
                .any(|part| part.print_assignment.material_profile.is_some())
    }

    fn share_saved_pattern_meshes(&mut self) {
        for edit in &self.pattern_edits {
            let Some(source) = self.objects.iter().find(|object| object.id == edit.source) else {
                continue;
            };
            let source = source.mesh.clone();
            for copy in self
                .objects
                .iter_mut()
                .filter(|object| edit.copies.contains(&object.id))
            {
                if source.vertices() == copy.mesh.vertices()
                    && source.triangles() == copy.mesh.triangles()
                {
                    copy.mesh = source.clone();
                }
            }
        }
    }
}

pub fn load(path: &Path) -> Result<Project> {
    let file = File::open(path)?;
    if file.metadata()?.len() > MAX_PROJECT_BYTES {
        return Err(Error::Invalid("The project exceeds the file size limit"));
    }
    let mut input = BufReader::new(file);
    let mut header = [0; 8];
    input.read_exact(&mut header)?;
    if ![
        PATTERNS_MAGIC,
        BOOLEANS_MAGIC,
        MATERIALS_MAGIC,
        PRINTERS_MAGIC,
        ASSIGNMENTS_MAGIC,
        PRINT_LAYOUT_MAGIC,
        CONNECTORS_MAGIC,
        LEGACY_MAGIC,
    ]
    .contains(&&header)
    {
        return Err(Error::Invalid(
            "The project file format or version is unsupported",
        ));
    }
    let mut decoder = ZlibDecoder::new(input).take(MAX_PROJECT_BYTES + 1);
    let mut project: Project = serde_json::from_reader(BufReader::new(&mut decoder))?;
    if decoder.limit() == 0 {
        return Err(Error::Invalid(
            "The project exceeds the decompression limit",
        ));
    }
    if &header == LEGACY_MAGIC
        && project
            .joints
            .iter()
            .any(|joint| !joint.additional_connectors.is_empty())
    {
        return Err(Error::Invalid(
            "This project contains connectors from a newer schema",
        ));
    }
    if [LEGACY_MAGIC, CONNECTORS_MAGIC].contains(&&header)
        && project.objects.iter().any(|object| object.print.is_some())
    {
        return Err(Error::Invalid(
            "This project contains print placements from a newer schema",
        ));
    }
    if [LEGACY_MAGIC, CONNECTORS_MAGIC, PRINT_LAYOUT_MAGIC].contains(&&header)
        && (!project.print_grouping.is_default()
            || project
                .objects
                .iter()
                .any(|object| !object.print_assignment.is_empty()))
    {
        return Err(Error::Invalid(
            "This project contains print assignments from a newer schema",
        ));
    }
    if ![
        PRINTERS_MAGIC,
        MATERIALS_MAGIC,
        BOOLEANS_MAGIC,
        PATTERNS_MAGIC,
    ]
    .contains(&&header)
        && project.uses_new_printers()
    {
        return Err(Error::Invalid(
            "This project contains printer profiles from a newer schema",
        ));
    }
    if ![MATERIALS_MAGIC, BOOLEANS_MAGIC, PATTERNS_MAGIC].contains(&&header)
        && project.uses_material_profiles()
    {
        return Err(Error::Invalid(
            "This project contains material profiles from a newer schema",
        ));
    }
    if ![BOOLEANS_MAGIC, PATTERNS_MAGIC].contains(&&header) && !project.boolean_edits.is_empty() {
        return Err(Error::Invalid(
            "This project contains boolean edits from a newer schema",
        ));
    }
    if &header != PATTERNS_MAGIC && !project.pattern_edits.is_empty() {
        return Err(Error::Invalid(
            "This project contains pattern edits from a newer schema",
        ));
    }
    project.validate()?;
    project.share_saved_pattern_meshes();
    Ok(project)
}

pub fn save(path: &Path, project: &Project) -> Result<()> {
    project.validate()?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut writer = BufWriter::new(output.as_file_mut());
        writer.write_all(if !project.pattern_edits.is_empty() {
            PATTERNS_MAGIC
        } else if !project.boolean_edits.is_empty() {
            BOOLEANS_MAGIC
        } else if project.uses_material_profiles() {
            MATERIALS_MAGIC
        } else if project.uses_new_printers() {
            PRINTERS_MAGIC
        } else {
            ASSIGNMENTS_MAGIC
        })?;
        let mut encoder = ZlibEncoder::new(writer, Compression::fast());
        serde_json::to_writer(&mut encoder, project)?;
        if encoder.total_in() > MAX_PROJECT_BYTES {
            return Err(Error::Invalid(
                "The project exceeds the decompression limit",
            ));
        }
        encoder.finish()?.flush()?;
    }
    output.as_file().sync_all()?;
    output.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::from_solid;
    use manifold_csg::Manifold;
    use std::fs;

    #[test]
    fn multiple_connectors_keep_separate_cavities_and_survive_reopening()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("joint.tntmesh");
        let mesh = from_solid(&Manifold::cube(42.0, 30.0, 30.0, true))?;
        let mut project = Project::default();
        let base = project.add("Block".to_owned(), mesh, false)?;
        let [socket, pin] = project.cut(base, Plane::through(DVec3::Z, DVec3::ZERO)?)?;
        let spec = Connector::default();
        project.add_connector(socket, DVec3::X * -9.0, spec)?;
        save(&path, &project)?;
        let mut bytes = fs::read(&path)?;
        bytes[..8].copy_from_slice(LEGACY_MAGIC);
        fs::write(&path, bytes)?;
        let mut project = load(&path)?;
        assert_eq!(project.joints[0].connectors().count(), 1);
        let before = project.object(socket).ok_or("missing socket")?.mesh.clone();
        assert!(project.add_connector(pin, DVec3::X * -8.0, spec).is_err());
        assert!(Arc::ptr_eq(
            &project.object(socket).ok_or("missing socket")?.mesh,
            &before
        ));
        assert_eq!(project.joints[0].connectors().count(), 1);

        let hex = Connector {
            hexagonal: true,
            radial_clearance: 0.25,
            ..spec
        };
        project.add_connector(pin, DVec3::X * 9.0, hex)?;
        assert_eq!(project.joints[0].connectors().count(), 2);
        assert!(
            crate::validate_solid(&project.object(socket).ok_or("missing socket")?.mesh)?
                < crate::validate_solid(&before)?
        );
        save(&path, &project)?;
        assert_eq!(&fs::read(&path)?[..8], ASSIGNMENTS_MAGIC);
        let project = load(&path)?;
        let specs = project.joints[0].connectors().collect::<Vec<_>>();
        assert_eq!(specs.len(), 2);
        assert!(specs[1].1.hexagonal);
        assert_eq!(specs[1].1.radial_clearance, 0.25);
        let mut v2 = serde_json::to_value(&project)?;
        v2.as_object_mut()
            .ok_or("invalid fixture")?
            .remove("print_gap");
        let mut legacy = File::create(&path)?;
        legacy.write_all(CONNECTORS_MAGIC)?;
        let mut encoder = ZlibEncoder::new(legacy, Compression::fast());
        serde_json::to_writer(&mut encoder, &v2)?;
        encoder.finish()?;
        let legacy = load(&path)?;
        assert_eq!(legacy.print_gap, default_gap());
        assert_eq!(legacy.joints[0].connectors().count(), 2);
        for id in [socket, pin] {
            let object = project.object(id).ok_or("missing connector piece")?;
            let stl_path = folder.path().join(format!("part-{id}.stl"));
            crate::stl::write(&stl_path, &object.mesh, false)?;
            let saved = crate::stl::read(&stl_path)?;
            let volume = crate::validate_solid(&object.mesh)?;
            assert!((crate::validate_solid(&saved)? - volume).abs() < volume * 1e-5);
        }
        Ok(())
    }
}
