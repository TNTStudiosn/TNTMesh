use std::f64::consts::FRAC_PI_2;

use glam::{DQuat, DVec2, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::{Error, Object, Project, Result, Transform, model::Bounds, project::MAX_OBJECTS};

pub const MAX_PLATES: usize = MAX_OBJECTS;
const TOLERANCE: f64 = 1e-7;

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
}

impl Project {
    pub fn print_status(&self, plate: usize) -> Vec<PrintStatus> {
        let mut parts: Vec<_> = self
            .objects
            .iter()
            .filter(|object| object.visible && object.print_placement().plate == plate)
            .map(|object| {
                let bounds = object.print_transform().bounds(&object.mesh);
                PrintStatus {
                    id: object.id,
                    bounds,
                    outside: !self.printer.contains(bounds),
                    floating: bounds.min.z > TOLERANCE,
                    clearance: false,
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
        parts
    }

    pub fn arrange_print(&mut self, keep_going: impl Fn() -> Result<()>) -> Result<()> {
        validate_gap(self.print_gap)?;
        let size = self.printer.size();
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
            let (x, y, z) =
                (DQuat::from_rotation_z(FRAC_PI_2) * transform.rotation()).to_euler(EulerRot::XYZ);
            transform.rotation_deg = DVec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees());
            let turned = Orientation::new(object, transform);
            let orientations: Vec<_> = [original, turned]
                .into_iter()
                .filter(|orientation| (orientation.bounds.size() - size).max_element() <= TOLERANCE)
                .collect();
            if orientations.is_empty() {
                return Err(Error::Invalid(
                    "A part exceeds the print volume in both horizontal orientations",
                ));
            }
            pieces.push((
                index,
                original.bounds.size().truncate().max_element(),
                orientations,
            ));
        }
        pieces.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut beds = Vec::<Bed>::new();
        let mut planned = Vec::with_capacity(pieces.len());
        let available = size.truncate() + DVec2::splat(TOLERANCE);
        for (index, _, orientations) in pieces {
            keep_going()?;
            let (plate, origin, orientation) =
                match beds.iter_mut().enumerate().find_map(|(plate, bed)| {
                    bed.place(&orientations, available, self.print_gap)
                        .map(|(origin, orientation)| (plate, origin, orientation))
                }) {
                    Some(placement) => placement,
                    None => {
                        let mut bed = Bed::default();
                        let (origin, orientation) = bed
                            .place(&orientations, available, self.print_gap)
                            .ok_or(Error::Invalid(
                                "A part could not be arranged on an empty print bed",
                            ))?;
                        beds.push(bed);
                        (beds.len() - 1, origin, orientation)
                    }
                };
            let origin = origin - size.truncate() * 0.5;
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
