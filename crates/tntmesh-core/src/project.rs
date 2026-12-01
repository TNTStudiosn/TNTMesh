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

use crate::decoration::{Placement, Stencil, SurfaceMode};
use crate::{Bounds, Connector, Error, Mesh, Plane, Result, Transform, connect, split};

const MAGIC: &[u8; 8] = b"TNTM\x01\0\0\0";
const MAX_PROJECT_BYTES: u64 = 512 * 1024 * 1024;
const MAX_OBJECTS: usize = 512;
const MAX_PROJECT_TRIANGLES: usize = 10_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Printer {
    #[default]
    Mars5Ultra,
    BambuA1Mini,
}

impl Printer {
    pub const ALL: [Self; 2] = [Self::Mars5Ultra, Self::BambuA1Mini];

    pub fn name(self) -> &'static str {
        match self {
            Self::Mars5Ultra => "Elegoo Mars 5 Ultra",
            Self::BambuA1Mini => "Bambu Lab A1 mini",
        }
    }

    pub fn size(self) -> DVec3 {
        match self {
            Self::Mars5Ultra => DVec3::new(153.36, 77.76, 165.0),
            Self::BambuA1Mini => DVec3::splat(180.0),
        }
    }

    pub fn contains(self, bounds: Bounds) -> bool {
        let half = self.size() * 0.5;
        let min = DVec3::new(-half.x, -half.y, 0.0);
        let max = DVec3::new(half.x, half.y, self.size().z);
        let tolerance = DVec3::splat(1e-7);
        bounds.min.cmpge(min - tolerance).all() && bounds.max.cmple(max + tolerance).all()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Object {
    pub id: u64,
    pub name: String,
    pub mesh: Arc<Mesh>,
    pub transform: Transform,
    pub visible: bool,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Decoration {
    source: u64,
    model: u64,
    insert: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Project {
    pub printer: Printer,
    #[serde(default)]
    pub material: String,
    pub objects: Vec<Object>,
    pub joints: Vec<Joint>,
    #[serde(default)]
    decorations: Vec<Decoration>,
    next_id: u64,
}

impl Project {
    pub fn object(&self, id: u64) -> Option<&Object> {
        self.objects.iter().find(|object| object.id == id)
    }

    pub fn object_mut(&mut self, id: u64) -> Option<&mut Object> {
        self.objects.iter_mut().find(|object| object.id == id)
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
        }
        Ok(added)
    }

    fn insert(&mut self, name: String, mesh: Mesh) -> Result<u64> {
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
            mesh: Arc::new(mesh),
            transform: Transform::default(),
            visible: true,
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
        self.object_mut(id).expect("verified source").visible = false;
        self.joints.push(Joint {
            source: id,
            pieces: [a, b],
            plane,
            connector: None,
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
        if joint.connector.is_some() {
            return Err(Error::Invalid("This cut already has a connector"));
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
        let location = joint.plane.project(location);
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
        self.joints[index].connector = Some((location, spec));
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
        let copy = self.insert(format!("{} · {suffix}", source.name), clean)?;
        self.object_mut(copy).expect("inserted copy").transform = transform;
        self.object_mut(id).expect("verified source").visible = false;
        Ok(copy)
    }

    fn validate(&self) -> Result<()> {
        if self.material.chars().count() > 80 || self.material.chars().any(char::is_control) {
            return Err(Error::Invalid(
                "The project contains an invalid material name",
            ));
        }
        if self.objects.len() > MAX_OBJECTS
            || self.joints.len() > self.objects.len() / 2
            || self.decorations.len() > self.objects.len()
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
            if let Some((point, connector)) = joint.connector {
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
        Ok(())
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
    if &header != MAGIC {
        return Err(Error::Invalid(
            "The project file format or version is unsupported",
        ));
    }
    let mut decoder = ZlibDecoder::new(input).take(MAX_PROJECT_BYTES + 1);
    let project: Project = serde_json::from_reader(BufReader::new(&mut decoder))?;
    if decoder.limit() == 0 {
        return Err(Error::Invalid(
            "The project exceeds the decompression limit",
        ));
    }
    project.validate()?;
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
        writer.write_all(MAGIC)?;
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
