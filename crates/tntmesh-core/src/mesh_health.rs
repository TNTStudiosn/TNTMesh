use std::collections::{HashMap, HashSet};

use crate::{Error, Mesh, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeProblem {
    Boundary,
    NonManifold,
    InconsistentWinding,
}

#[derive(Debug, Default)]
pub struct Topology {
    pub boundary_edges: usize,
    pub non_manifold_edges: usize,
    pub inconsistent_edges: usize,
    pub zero_length_edges: usize,
    pub duplicate_vertices: usize,
    pub duplicate_faces: usize,
    pub degenerate_faces: usize,
    pub components: usize,
    pub examples: Vec<([u32; 2], EdgeProblem)>,
}

fn weld(mesh: &Mesh) -> (Vec<u32>, Vec<glam::DVec3>) {
    let mut unique = HashMap::new();
    let mut points = Vec::new();
    let remap = mesh
        .vertices()
        .iter()
        .map(|&point| {
            let key = point
                .to_array()
                .map(|value| if value == 0.0 { 0 } else { value.to_bits() });
            *unique.entry(key).or_insert_with(|| {
                let index = points.len() as u32;
                points.push(point);
                index
            })
        })
        .collect();
    (remap, points)
}

fn degenerate(points: &[glam::DVec3], face: [u32; 3]) -> bool {
    let [a, b, c] = face.map(|index| points[index as usize]);
    (b - a).cross(c - a).length_squared() == 0.0
}

pub fn analyze(mesh: &Mesh) -> Result<Topology> {
    mesh.validate()?;
    let (remap, vertices) = weld(mesh);
    let mut report = Topology {
        duplicate_vertices: mesh.vertices().len() - vertices.len(),
        ..Topology::default()
    };
    let mut face_keys = HashSet::new();
    let mut edges = Vec::with_capacity(mesh.triangles().len() * 3);
    let mut components = Components::new(mesh.triangles().len());
    for (index, face) in mesh.triangles().iter().enumerate() {
        let [a, b, c] = face.map(|vertex| remap[vertex as usize]);
        let pairs = [(a, b), (b, c), (c, a)];
        report.zero_length_edges += pairs.iter().filter(|&&(a, b)| a == b).count();
        let mut key = [a, b, c];
        key.sort_unstable();
        let duplicate = !face_keys.insert(key);
        report.duplicate_faces += usize::from(duplicate);
        let bad_face = degenerate(&vertices, [a, b, c]);
        report.degenerate_faces += usize::from(bad_face);
        if duplicate || bad_face {
            continue;
        }
        components.add();
        for (from, to) in pairs {
            edges.push(Edge {
                ends: [from.min(to), from.max(to)],
                face: index as u32,
                forward: from < to,
            });
        }
    }
    drop(face_keys);
    drop(vertices);
    edges.sort_unstable_by_key(|edge| edge.ends);
    let mut sources = vec![u32::MAX; mesh.vertices().len() - report.duplicate_vertices];
    for (index, &vertex) in remap.iter().enumerate() {
        sources[vertex as usize] = index as u32;
    }
    for group in edges.chunk_by(|a, b| a.ends == b.ends) {
        let first = &group[0];
        for edge in &group[1..] {
            components.join(first.face, edge.face);
        }
        let problem = match group {
            [_] => {
                report.boundary_edges += 1;
                EdgeProblem::Boundary
            }
            [one, two] if one.forward == two.forward => {
                report.inconsistent_edges += 1;
                EdgeProblem::InconsistentWinding
            }
            [_, _] => continue,
            _ => {
                report.non_manifold_edges += 1;
                EdgeProblem::NonManifold
            }
        };
        if report.examples.len() < 2048 {
            report
                .examples
                .push((first.ends.map(|index| sources[index as usize]), problem));
        }
    }
    report.components = components.count;
    Ok(report)
}

#[derive(Clone, Copy)]
struct Edge {
    ends: [u32; 2],
    face: u32,
    forward: bool,
}

struct Components {
    parent: Vec<u32>,
    size: Vec<u32>,
    count: usize,
}

impl Components {
    fn new(count: usize) -> Self {
        Self {
            parent: (0..count as u32).collect(),
            size: vec![1; count],
            count: 0,
        }
    }

    fn add(&mut self) {
        self.count += 1;
    }

    fn root(&mut self, mut item: u32) -> u32 {
        while self.parent[item as usize] != item {
            self.parent[item as usize] = self.parent[self.parent[item as usize] as usize];
            item = self.parent[item as usize];
        }
        item
    }

    fn join(&mut self, a: u32, b: u32) {
        let mut a = self.root(a) as usize;
        let mut b = self.root(b) as usize;
        if a != b {
            if self.size[a] < self.size[b] {
                std::mem::swap(&mut a, &mut b);
            }
            self.parent[b] = a as u32;
            self.size[a] += self.size[b];
            self.count -= 1;
        }
    }
}

/// Removes exact duplicates and zero-area faces without moving any surviving vertex.
pub fn cleanup(mesh: &Mesh) -> Result<Mesh> {
    mesh.validate()?;
    let (remap, points) = weld(mesh);
    let mut faces = HashSet::new();
    let mut kept = Vec::new();
    let mut clean_points = Vec::new();
    let mut compact = vec![u32::MAX; points.len()];
    for &face in mesh.triangles() {
        let face = face.map(|vertex| remap[vertex as usize]);
        if degenerate(&points, face) {
            continue;
        }
        let mut key = face;
        key.sort_unstable();
        if !faces.insert(key) {
            continue;
        }
        kept.push(face.map(|vertex| {
            let index = &mut compact[vertex as usize];
            if *index == u32::MAX {
                *index = clean_points.len() as u32;
                clean_points.push(points[vertex as usize]);
            }
            *index
        }));
    }
    if kept.is_empty() {
        return Err(Error::Invalid(
            "No nondegenerate faces remain after cleanup",
        ));
    }
    if clean_points.len() == mesh.vertices().len() && kept.len() == mesh.triangles().len() {
        return Err(Error::Invalid(
            "The mesh has no exact duplicates or degenerate faces to clean",
        ));
    }
    Mesh::new(clean_points, kept)
}

#[cfg(test)]
mod tests {
    use glam::DVec3;

    use super::*;

    #[test]
    fn detects_topology_and_removes_exact_duplicates_without_moving_vertices() -> Result<()> {
        let points = vec![
            DVec3::ZERO,
            DVec3::X,
            DVec3::Y,
            DVec3::Z,
            DVec3::NEG_Z,
            DVec3::new(-0.0, 0.0, 0.0),
            DVec3::splat(10.0),
            DVec3::splat(10.0) + DVec3::X,
            DVec3::splat(10.0) + DVec3::Y,
        ];
        let mesh = Mesh::new(
            points,
            vec![
                [0, 1, 2],
                [5, 1, 2],
                [0, 1, 3],
                [1, 0, 4],
                [0, 5, 1],
                [6, 7, 8],
            ],
        )?;
        let before = analyze(&mesh)?;
        assert_eq!(before.duplicate_vertices, 1);
        assert_eq!(before.duplicate_faces, 1);
        assert_eq!(before.degenerate_faces, 1);
        assert_eq!(before.zero_length_edges, 1);
        assert_eq!(before.non_manifold_edges, 1);
        assert_eq!(before.boundary_edges, 9);
        assert_eq!(before.components, 2);
        let clean = cleanup(&mesh)?;
        let after = analyze(&clean)?;
        assert_eq!(after.duplicate_vertices, 0);
        assert_eq!(after.duplicate_faces, 0);
        assert_eq!(after.degenerate_faces, 0);
        assert_eq!(after.non_manifold_edges, 1);
        assert_eq!(after.boundary_edges, 9);
        assert!(
            clean
                .vertices()
                .iter()
                .all(|point| mesh.vertices().contains(point))
        );
        assert!(cleanup(&clean).is_err());
        Ok(())
    }

    #[test]
    fn reports_shared_edges_with_inconsistent_winding() -> Result<()> {
        let mesh = Mesh::new(
            vec![DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z],
            vec![[0, 1, 2], [0, 1, 3]],
        )?;
        let report = analyze(&mesh)?;
        assert_eq!(report.inconsistent_edges, 1);
        assert_eq!(report.boundary_edges, 4);
        assert_eq!(report.components, 1);
        Ok(())
    }

    #[test]
    fn project_cleanup_keeps_the_source_and_transform_on_disk()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mesh = Mesh::new(
            vec![DVec3::ZERO, DVec3::X, DVec3::Y],
            vec![[0, 1, 2], [0, 1, 2]],
        )?;
        let mut project = crate::Project::default();
        let source = project.add("Plate".to_owned(), mesh, false)?;
        project
            .object_mut(source)
            .expect("source")
            .transform
            .position = DVec3::Z * 4.5;
        let clean = project.clean_mesh_copy(source, "Cleaned")?;
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("cleanup.tntmesh");
        crate::save(&file, &project)?;
        let reopened = crate::load(&file)?;
        let source = reopened.object(source).ok_or("missing original")?;
        let clean = reopened.object(clean).ok_or("missing cleanup")?;
        assert!(!source.visible && clean.visible);
        assert_eq!(clean.transform, source.transform);
        assert_eq!(source.mesh.triangles().len(), 2);
        assert_eq!(clean.mesh.triangles().len(), 1);
        Ok(())
    }
}
