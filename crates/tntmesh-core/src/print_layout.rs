use std::f64::consts::FRAC_PI_2;

use glam::{DQuat, DVec2, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::{
    Error, Object, Printer, Project, Result, Transform, model::Bounds, project::MAX_OBJECTS,
};

pub const MAX_PLATES: usize = MAX_OBJECTS;
const TOLERANCE: f64 = 1e-7;
pub const SIZE_BAND_MM: f64 = 25.0;

pub(crate) const fn default_gap() -> f64 {
    3.0
}

pub(crate) fn validate_gap(gap: f64) -> Result<()> {
    if (0.0..=30.0).contains(&gap) {
        Ok(())
    } else {
        Err(Error::Invalid(
            "Print clearance must be between 0 and 30 mm",
        ))
    }
}

pub(crate) fn valid_material(name: &str) -> bool {
    name.chars().count() <= 80 && !name.chars().any(char::is_control)
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintAssignment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printer: Option<Printer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
}

impl PrintAssignment {
    pub fn is_empty(&self) -> bool {
        self.printer.is_none() && self.material.is_none() && self.color.is_none()
    }

    pub fn validate(&self) -> Result<()> {
        if self.material.as_deref().is_some_and(|name| {
            !valid_material(name) || name.trim().is_empty() || name.trim() != name
        }) {
            return Err(Error::Invalid(
                "Enter a material name between 1 and 80 characters",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintGrouping {
    pub material: bool,
    pub color: bool,
    pub dimensions: bool,
}

impl Default for PrintGrouping {
    fn default() -> Self {
        Self {
            material: true,
            color: false,
            dimensions: false,
        }
    }
}

impl PrintGrouping {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PrintPlacement {
    pub plate: usize,
    pub position: DVec3,
    pub rotation_deg: DVec3,
}

impl PrintPlacement {
    fn transform(self, scale: DVec3) -> Transform {
        Transform {
            position: self.position,
            rotation_deg: self.rotation_deg,
            scale,
        }
    }

    pub(crate) fn validate(self, scale: DVec3) -> Result<()> {
        if self.plate >= MAX_PLATES {
            return Err(Error::Invalid(
                "The print bed number is outside the supported range",
            ));
        }
        self.transform(scale).validate()
    }
}

impl Object {
    pub fn print_placement(&self) -> PrintPlacement {
        self.print.unwrap_or(PrintPlacement {
            plate: 0,
            position: DVec3::ZERO,
            rotation_deg: DVec3::ZERO,
        })
    }

    pub fn print_transform(&self) -> Transform {
        self.print_placement().transform(self.transform.scale)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PrintStatus {
    pub id: u64,
    pub bounds: Bounds,
    pub outside: bool,
    pub floating: bool,
    pub clearance: bool,
    pub mixed: bool,
}

impl PrintStatus {
    pub fn ready_to_export(self) -> bool {
        !self.outside && !self.floating && !self.clearance && !self.mixed
    }
}

impl Project {
    pub fn part_printer(&self, object: &Object) -> Printer {
        object.print_assignment.printer.unwrap_or(self.printer)
    }

    pub fn part_material<'a>(&'a self, object: &'a Object) -> &'a str {
        object
            .print_assignment
            .material
            .as_deref()
            .unwrap_or(&self.material)
    }

    pub fn bed_printer(&self, plate: usize) -> Printer {
        self.bed_parts(plate)
            .next()
            .map_or(self.printer, |object| self.part_printer(object))
    }

    pub fn bed_parts(&self, plate: usize) -> impl Iterator<Item = &Object> {
        self.objects
            .iter()
            .filter(move |object| object.visible && object.print_placement().plate == plate)
    }

    fn print_group(&self, object: &Object, size: DVec3) -> PrintGroup {
        let grouping = self.print_grouping;
        PrintGroup {
            printer: self.part_printer(object),
            material: grouping
                .material
                .then(|| self.part_material(object).trim().to_lowercase()),
            color: grouping
                .color
                .then_some(object.print_assignment.color)
                .flatten(),
            dimensions: grouping.dimensions.then(|| {
                [size.x.min(size.y), size.x.max(size.y), size.z]
                    .map(|side| ((side + TOLERANCE) / SIZE_BAND_MM).floor() as u64)
            }),
        }
    }

    pub fn print_status(&self, plate: usize) -> Vec<PrintStatus> {
        let mut first_group = None;
        let mut mixed = false;
        let mut parts: Vec<_> = self
            .bed_parts(plate)
            .map(|object| {
                let bounds = object.print_transform().bounds(&object.mesh);
                let group = self.print_group(object, bounds.size());
                let printer = group.printer;
                mixed |= *first_group.get_or_insert_with(|| group.clone()) != group;
                PrintStatus {
                    id: object.id,
                    bounds,
                    outside: !printer.contains(bounds),
                    floating: bounds.min.z > TOLERANCE,
                    clearance: false,
                    mixed: false,
                }
            })
            .collect();
        for index in 1..parts.len() {
            let (others, tail) = parts.split_at_mut(index);
            let part = &mut tail[0];
            for other in others {
                let a = part.bounds;
                let b = other.bounds;
                let distance = (a.min - b.max).max(b.min - a.max).truncate();
                // XY footprint spacing is deliberately conservative for irregular parts.
                let overlap = distance.cmplt(DVec2::splat(-TOLERANCE)).all();
                let too_close = distance.max(DVec2::ZERO).length() + TOLERANCE < self.print_gap;
                if overlap || too_close {
                    part.clearance = true;
                    other.clearance = true;
                }
            }
        }
        if mixed {
            for part in &mut parts {
                part.mixed = true;
            }
        }
        parts
    }

    pub fn arrange_print(&mut self, keep_going: impl Fn() -> Result<()>) -> Result<()> {
        validate_gap(self.print_gap)?;
        let mut pieces = Vec::new();
        for (index, object) in self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, object)| object.visible)
        {
            keep_going()?;
            let mut transform = object.print_transform();
            transform.position = DVec3::ZERO;
            let original = Orientation::new(object, transform);
            let footprint = original.bounds.size();
            let group = self.print_group(object, footprint);
            let size = group.printer.size();
            let (x, y, z) =
                (DQuat::from_rotation_z(FRAC_PI_2) * transform.rotation()).to_euler(EulerRot::XYZ);
            transform.rotation_deg = DVec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees());
            let turned = Orientation::new(object, transform);
            let orientations: Vec<_> = [original, turned]
                .into_iter()
                .filter(|orientation| (orientation.bounds.size() - size).max_element() <= TOLERANCE)
                .collect();
            if orientations.is_empty() {
                return Err(Error::PrintVolume {
                    part: object.name.clone(),
                    printer: group.printer.name(),
                });
            }
            pieces.push(PreparedPart {
                index,
                footprint_width: footprint.truncate().max_element(),
                group,
                orientations,
            });
        }
        pieces.sort_by(|a, b| {
            b.footprint_width
                .total_cmp(&a.footprint_width)
                .then(a.index.cmp(&b.index))
        });
        let mut beds = Vec::<(PrintGroup, Bed)>::new();
        let mut planned = Vec::with_capacity(pieces.len());
        for PreparedPart {
            index,
            group,
            orientations,
            ..
        } in pieces
        {
            keep_going()?;
            let size = group.printer.size().truncate();
            let available = size + DVec2::splat(TOLERANCE);
            let (plate, origin, orientation) = match beds
                .iter_mut()
                .enumerate()
                .filter(|(_, (setup, _))| setup == &group)
                .find_map(|(plate, (_, bed))| {
                    bed.place(&orientations, available, self.print_gap)
                        .map(|(origin, orientation)| (plate, origin, orientation))
                }) {
                Some(placement) => placement,
                None => {
                    let mut bed = Bed::default();
                    let (origin, orientation) =
                        bed.place(&orientations, available, self.print_gap).ok_or(
                            Error::Invalid("A part could not be arranged on an empty print bed"),
                        )?;
                    beds.push((group, bed));
                    (beds.len() - 1, origin, orientation)
                }
            };
            let origin = origin - size * 0.5;
            let placement = PrintPlacement {
                plate,
                position: origin.extend(0.0) - orientation.bounds.min,
                rotation_deg: orientation.rotation_deg,
            };
            placement.validate(self.objects[index].transform.scale)?;
            planned.push((index, placement));
        }
        for (index, placement) in planned {
            self.objects[index].print = Some(placement);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PrintGroup {
    printer: Printer,
    material: Option<String>,
    color: Option<[u8; 3]>,
    dimensions: Option<[u64; 3]>,
}

struct PreparedPart {
    index: usize,
    footprint_width: f64,
    group: PrintGroup,
    orientations: Vec<Orientation>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mesh, geometry::from_solid, load, save, stl};
    use manifold_csg::Manifold;

    fn block(x: f64, y: f64, z: f64) -> Result<Mesh> {
        from_solid(&Manifold::cube(x, y, z, false))
    }

    #[test]
    fn packs_multiple_beds_and_reopens_without_moving_assembly() -> Result<()> {
        let mut project = Project::default();
        project.print_gap = 6.0;
        let first = project.add("Turn me".into(), block(65.0, 145.0, 22.0)?, false)?;
        let second = project.add("Another bed".into(), block(65.0, 140.0, 23.0)?, false)?;
        let small = project.add("Fits beside".into(), block(30.0, 5.0, 16.0)?, false)?;
        let assembly = &mut project.object_mut(first).unwrap().transform;
        assembly.position = DVec3::new(150.0, 230.0, 3.0);
        assembly.rotation_deg.z = 30.0;
        let assembly = *assembly;
        project.arrange_print(|| Ok(()))?;

        let part = project.object(first).unwrap();
        assert_eq!(part.transform, assembly);
        assert!((part.print_transform().bounds(&part.mesh).size().x - 145.0).abs() < 1e-6);
        assert_ne!(
            part.print_placement().plate,
            project.object(second).unwrap().print_placement().plate
        );
        assert_eq!(
            project.object(small).unwrap().print_placement().plate,
            part.print_placement().plate
        );
        for bed in 0..=1 {
            assert!(
                project
                    .print_status(bed)
                    .iter()
                    .all(|part| !part.outside && !part.floating && !part.clearance)
            );
        }

        let folder = tempfile::tempdir()?;
        let path = folder.path().join("beds.tntmesh");
        save(&path, &project)?;
        let mut compatible_bytes = std::fs::read(&path)?;
        compatible_bytes[4] = 3;
        std::fs::write(&path, compatible_bytes)?;
        let reopened = load(&path)?;
        assert_eq!(reopened.print_gap, 6.0);
        let reloaded = reopened.object(first).unwrap();
        assert_eq!(reloaded.transform, assembly);
        assert_eq!(reloaded.print, part.print);
        let stl_path = folder.path().join("bed-1.stl");
        let expected = reloaded.print_transform().bounds(&reloaded.mesh);
        stl::write(
            &stl_path,
            &reloaded.mesh.transformed(reloaded.print_transform())?,
            false,
        )?;
        let actual = stl::read(&stl_path)?.bounds();
        assert!((actual.min - expected.min).abs().max_element() < 1e-5);
        assert!((actual.max - expected.max).abs().max_element() < 1e-5);
        Ok(())
    }

    #[test]
    fn reports_overlap_and_rejects_oversized_or_canceled_arrangement_atomically() -> Result<()> {
        let mut project = Project::default();
        let first = project.add("Small".into(), block(10.0, 10.0, 10.0)?, true)?;
        let second = project.add("Neighbor".into(), block(10.0, 10.0, 10.0)?, true)?;
        assert!(project.print_status(0).iter().all(|part| part.clearance));
        let mut neighbor = project.object(second).unwrap().print_placement();
        neighbor.position.x += 12.0;
        neighbor.position.z = 12.0;
        project.object_mut(second).unwrap().print = Some(neighbor);
        assert!(project.print_status(0).iter().all(|part| part.clearance));
        assert!(project.print_status(0)[1].floating);
        project.arrange_print(|| Ok(()))?;
        let before = project.object(first).unwrap().print;
        project.add("Oversized".into(), block(160.0, 170.0, 10.0)?, false)?;
        assert!(project.print_status(0).iter().any(|part| part.outside));
        assert!(project.arrange_print(|| Ok(())).is_err());
        let checks = std::cell::Cell::new(0);
        assert!(
            project
                .arrange_print(|| {
                    checks.set(checks.get() + 1);
                    if checks.get() < 2 {
                        Ok(())
                    } else {
                        Err(Error::Invalid("Canceled"))
                    }
                })
                .is_err()
        );
        assert_eq!(checks.get(), 2);
        assert_eq!(project.object(first).unwrap().print, before);
        Ok(())
    }

    #[test]
    fn taller_part_can_share_the_last_row_when_there_is_room() -> Result<()> {
        let mut project = Project::default();
        let first = project.add("Wide".into(), block(76.0, 48.0, 20.0)?, false)?;
        let second = project.add("Tall".into(), block(60.0, 55.0, 20.0)?, false)?;
        project.arrange_print(|| Ok(()))?;
        for id in [first, second] {
            assert_eq!(project.object(id).unwrap().print_placement().plate, 0);
        }
        assert!(
            project
                .print_status(0)
                .iter()
                .all(|part| !part.outside && !part.clearance)
        );
        Ok(())
    }

    #[test]
    fn arranges_each_assignment_on_its_printer_and_detects_incompatible_manual_beds() -> Result<()>
    {
        let mut project = Project::default();
        project.material = "PETG".into();
        project.print_grouping.color = true;
        project.print_grouping.dimensions = true;
        let first = project.add("One".into(), block(10.0, 12.0, 14.0)?, false)?;
        let equal = project.add("Matching".into(), block(12.0, 10.0, 16.0)?, false)?;
        let color = project.add("Another color".into(), block(11.0, 12.0, 14.0)?, false)?;
        let material = project.add("Another material".into(), block(11.0, 12.0, 14.0)?, false)?;
        let dimensions = project.add("Taller".into(), block(11.0, 12.0, 26.0)?, false)?;
        let printer = project.add("FDM".into(), block(112.0, 105.0, 175.0)?, false)?;
        let cyan = [0, 230, 230];
        for id in [first, equal, material, dimensions] {
            project.object_mut(id).unwrap().print_assignment.color = Some(cyan);
        }
        project.object_mut(equal).unwrap().print_assignment.material = Some("petg".into());
        project
            .object_mut(material)
            .unwrap()
            .print_assignment
            .material = Some("PLA".into());
        project.object_mut(color).unwrap().print_assignment.color = Some([240, 32, 16]);
        project
            .object_mut(printer)
            .unwrap()
            .print_assignment
            .printer = Some(Printer::BambuA1Mini);
        project.arrange_print(|| Ok(()))?;

        let bed_for = |project: &Project, id| project.object(id).unwrap().print_placement().plate;
        let first_bed = bed_for(&project, first);
        assert_eq!(first_bed, bed_for(&project, equal));
        let beds = [color, material, dimensions, printer].map(|id| bed_for(&project, id));
        assert!(beds.iter().all(|&bed| bed != first_bed));
        assert_eq!(
            beds.into_iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            4
        );
        assert_eq!(
            project.bed_printer(bed_for(&project, printer)),
            Printer::BambuA1Mini
        );
        for bed in [first_bed, beds[0], beds[1], beds[2], beds[3]] {
            assert!(
                project
                    .print_status(bed)
                    .iter()
                    .all(|part| !part.mixed && !part.outside)
            );
        }

        let folder = tempfile::tempdir()?;
        let path = folder.path().join("assignments.tntmesh");
        save(&path, &project)?;
        let mut project = load(&path)?;
        assert!(project.print_grouping.color && project.print_grouping.dimensions);
        let moved = project.object_mut(equal).unwrap();
        assert_eq!(moved.print_assignment.color, Some(cyan));
        assert_eq!(moved.print_assignment.material.as_deref(), Some("petg"));
        moved.print.as_mut().unwrap().plate = beds[0];
        assert!(project.print_status(beds[0]).iter().all(|part| part.mixed));
        project.print_grouping.color = false;
        assert!(project.print_status(beds[0]).iter().all(|part| !part.mixed));

        project.object_mut(equal).unwrap().print_assignment.material = Some(" untrimmed ".into());
        assert!(save(&path, &project).is_err());
        assert_eq!(
            load(&path)?
                .object(equal)
                .unwrap()
                .print_assignment
                .material
                .as_deref(),
            Some("petg")
        );
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Orientation {
    bounds: Bounds,
    rotation_deg: DVec3,
}

impl Orientation {
    fn new(object: &Object, transform: Transform) -> Self {
        Self {
            bounds: transform.bounds(&object.mesh),
            rotation_deg: transform.rotation_deg,
        }
    }
}

#[derive(Default)]
struct Bed {
    shelves: Vec<Shelf>,
}

struct Shelf {
    y: f64,
    height: f64,
    next_x: f64,
}

impl Bed {
    fn place(
        &mut self,
        orientations: &[Orientation],
        bed: DVec2,
        gap: f64,
    ) -> Option<(DVec2, Orientation)> {
        let shelf_count = self.shelves.len();
        for (index, shelf) in self.shelves.iter_mut().enumerate() {
            let last = index + 1 == shelf_count;
            let height = if last {
                bed.y - shelf.y
            } else {
                shelf.height + TOLERANCE
            };
            let remaining = DVec2::new(bed.x - shelf.next_x, height);
            if let Some((size, orientation)) = choose(orientations, remaining, |size| {
                ((size.y - shelf.height).max(0.0), size.x)
            }) {
                let origin = DVec2::new(shelf.next_x, shelf.y);
                shelf.next_x += size.x + gap;
                if last {
                    shelf.height = shelf.height.max(size.y);
                }
                return Some((origin, orientation));
            }
        }
        let y = self
            .shelves
            .last()
            .map_or(0.0, |shelf| shelf.y + shelf.height + gap);
        let remaining = DVec2::new(bed.x, bed.y - y);
        let (size, orientation) = choose(orientations, remaining, |size| (size.y, size.x))?;
        let origin = DVec2::new(0.0, y);
        self.shelves.push(Shelf {
            y,
            height: size.y,
            next_x: size.x + gap,
        });
        Some((origin, orientation))
    }
}

fn choose(
    orientations: &[Orientation],
    remaining: DVec2,
    score: impl Fn(DVec2) -> (f64, f64),
) -> Option<(DVec2, Orientation)> {
    orientations
        .iter()
        .copied()
        .map(|orientation| (orientation.bounds.size().truncate(), orientation))
        .filter(|(size, _)| size.cmple(remaining).all())
        .reduce(|best, candidate| {
            let (best_height, best_width) = score(best.0);
            let (height, width) = score(candidate.0);
            if height + TOLERANCE < best_height
                || ((height - best_height).abs() <= TOLERANCE && width + TOLERANCE < best_width)
            {
                candidate
            } else {
                best
            }
        })
}
