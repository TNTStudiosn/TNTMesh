use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, BufWriter, Read, Seek, Write},
    path::Path,
};

use glam::DVec3;

use crate::{Error, Mesh, Result, model::MAX_TRIANGLES};

const MAX_INPUT_BYTES: u64 = 300 * 1024 * 1024;

pub fn read(path: &Path) -> Result<Mesh> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    if len == 0 || len > MAX_INPUT_BYTES {
        return Err(Error::Invalid(
            "The STL is empty or exceeds the file size limit",
        ));
    }
    let mut reader = BufReader::new(file);
    let mut header = [0; 84];
    if len >= 84 {
        reader.read_exact(&mut header)?;
        let count = u32::from_le_bytes(header[80..84].try_into().expect("four bytes")) as usize;
        if len == 84 + count as u64 * 50 {
            return read_binary(reader, count);
        }
    }
    reader.rewind()?;
    read_ascii(reader.take(MAX_INPUT_BYTES))
}

#[derive(Default)]
struct Builder {
    index: HashMap<[u64; 3], u32>,
    vertices: Vec<DVec3>,
    triangles: Vec<[u32; 3]>,
}

impl Builder {
    fn push(&mut self, points: [DVec3; 3]) -> Result<()> {
        if self.triangles.len() >= MAX_TRIANGLES {
            return Err(Error::Invalid("The STL exceeds the triangle limit"));
        }
        if points
            .iter()
            .any(|point| !point.is_finite() || point.abs().max_element() > 1_000_000.0)
        {
            return Err(Error::Invalid(
                "The STL contains invalid or out-of-range coordinates",
            ));
        }
        let triangle = points.map(|point| {
            let key = point
                .to_array()
                .map(|value| if value == 0.0 { 0 } else { value.to_bits() });
            *self.index.entry(key).or_insert_with(|| {
                let id = self.vertices.len() as u32;
                self.vertices.push(point);
                id
            })
        });
        self.triangles.push(triangle);
        Ok(())
    }
}

fn read_binary(mut reader: impl Read, count: usize) -> Result<Mesh> {
    if count == 0 || count > MAX_TRIANGLES {
        return Err(Error::Invalid(
            "The STL is empty or exceeds the triangle limit",
        ));
    }
    let mut builder = Builder::default();
    let mut record = [0; 50];
    for _ in 0..count {
        reader.read_exact(&mut record)?;
        let values: [f64; 9] = std::array::from_fn(|i| {
            let offset = 12 + i * 4;
            f64::from(f32::from_le_bytes(
                record[offset..offset + 4].try_into().expect("four bytes"),
            ))
        });
        builder.push(std::array::from_fn(|i| DVec3::from_slice(&values[i * 3..])))?;
    }
    Mesh::new(builder.vertices, builder.triangles)
}

fn read_ascii(mut reader: impl BufRead) -> Result<Mesh> {
    let mut builder = Builder::default();
    let mut line = String::new();
    let mut state = 0;
    let mut points = [DVec3::ZERO; 3];
    loop {
        line.clear();
        if reader.by_ref().take(4097).read_line(&mut line)? == 0 {
            break;
        }
        if line.len() > 4096 {
            return Err(Error::Invalid("An STL line exceeds the text limit"));
        }
        let mut words = line.split_whitespace();
        let Some(word) = words.next() else { continue };
        match (state, word) {
            (0, "solid") => state = 1,
            (1, "facet") if words.next() == Some("normal") => {
                parse_point(words)?;
                state = 2;
            }
            (2, "outer") if words.next() == Some("loop") && words.next().is_none() => state = 3,
            (3..=5, "vertex") => {
                points[state - 3] = parse_point(words)?;
                state += 1;
            }
            (6, "endloop") if words.next().is_none() => state = 7,
            (7, "endfacet") if words.next().is_none() => {
                builder.push(points)?;
                state = 1;
            }
            (1, "endsolid") => state = 0,
            _ => {
                return Err(Error::Invalid(
                    "The ASCII STL contains an unexpected record",
                ));
            }
        }
    }
    if state != 0 {
        return Err(Error::Invalid(
            "The ASCII STL ended before the solid was closed",
        ));
    }
    Mesh::new(builder.vertices, builder.triangles)
}

fn parse_point<'a>(mut words: impl Iterator<Item = &'a str>) -> Result<DVec3> {
    let mut values = [0.0_f64; 3];
    for value in &mut values {
        *value = words
            .next()
            .and_then(|word| word.parse().ok())
            .filter(|v: &f64| v.is_finite())
            .ok_or(Error::Invalid("The STL contains an invalid number"))?;
    }
    if words.next().is_some() {
        return Err(Error::Invalid("The STL contains an invalid vector"));
    }
    Ok(DVec3::from_array(values))
}

pub fn write(path: &Path, mesh: &Mesh, replace: bool) -> Result<()> {
    mesh.validate()?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut output = BufWriter::new(file.as_file_mut());
        let mut header = [0; 80];
        let label = b"TNTMesh | millimeters";
        header[..label.len()].copy_from_slice(label);
        output.write_all(&header)?;
        output.write_all(&(mesh.triangles.len() as u32).to_le_bytes())?;
        for triangle in &mesh.triangles {
            let points = triangle.map(|i| mesh.vertices[i as usize]);
            let quantized = points.map(|point| point.as_vec3().as_dvec3());
            let normal = (quantized[1] - quantized[0]).cross(quantized[2] - quantized[0]);
            if normal.length_squared() == 0.0
                && (points[1] - points[0])
                    .cross(points[2] - points[0])
                    .length_squared()
                    != 0.0
            {
                return Err(Error::Invalid(
                    "STL precision collapses a triangle at this scale",
                ));
            }
            for vector in [
                normal.normalize_or_zero(),
                quantized[0],
                quantized[1],
                quantized[2],
            ] {
                for coordinate in vector.as_vec3().to_array() {
                    output.write_all(&coordinate.to_le_bytes())?;
                }
            }
            output.write_all(&[0; 2])?;
        }
        output.flush()?;
    }
    file.as_file().sync_all()?;
    if replace {
        file.persist(path)
    } else {
        file.persist_noclobber(path)
    }
    .map_err(|e| e.error)?;
    Ok(())
}
