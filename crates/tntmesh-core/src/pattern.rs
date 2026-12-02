use glam::{DQuat, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::{Error, Object, Result, Transform};

pub const MAX_COPIES: u16 = 128;
pub const STEP_LIMIT_MM: f64 = 10_000.0;
pub const SMALLEST_SWEEP: f64 = 0.1;
pub const INVALID_COUNT: &str = "Choose between 1 and 128 copies";
pub const INVALID_STEP: &str = "Enter a nonzero pattern step";
pub const INVALID_SWEEP: &str = "Enter a sweep between 0.1° and 360° in either direction";
pub const INVALID_PIVOT: &str = "The pivot must be away from the center of the object";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    X,
    Y,
    #[default]
    Z,
}

impl Axis {
    pub const ALL: [Self; 3] = [Self::X, Self::Y, Self::Z];

    pub fn direction(self) -> DVec3 {
        match self {
            Self::X => DVec3::X,
            Self::Y => DVec3::Y,
            Self::Z => DVec3::Z,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pattern {
    Linear {
        copies: u16,
        step_mm: DVec3,
    },
    Circular {
        copies: u16,
        pivot_mm: DVec3,
        axis: Axis,
        sweep_deg: f64,
        rotate: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    pub source: u64,
    pub pattern: Pattern,
    pub copies: Vec<u64>,
}

impl Pattern {
    pub fn copies(self) -> u16 {
        match self {
            Self::Linear { copies, .. } | Self::Circular { copies, .. } => copies,
        }
    }

    pub(crate) fn validate(self) -> Result<()> {
        if !(1..=MAX_COPIES).contains(&self.copies()) {
            return Err(Error::Invalid(INVALID_COUNT));
        }
        match self {
            Self::Linear { step_mm, .. } => {
                if !step_mm.is_finite()
                    || !(0.001..=STEP_LIMIT_MM).contains(&step_mm.abs().max_element())
                {
                    return Err(Error::Invalid(INVALID_STEP));
                }
            }
            Self::Circular {
                pivot_mm,
                sweep_deg,
                ..
            } => {
                if !(SMALLEST_SWEEP..=360.0).contains(&sweep_deg.abs()) {
                    return Err(Error::Invalid(INVALID_SWEEP));
                }
                Transform {
                    position: pivot_mm,
                    ..Transform::default()
                }
                .validate()?;
            }
        }
        Ok(())
    }

    pub fn placements(self, source: &Object) -> Result<Vec<Transform>> {
        self.validate()?;
        let original = source.transform;
        let placements = match self {
            Self::Linear { copies, step_mm } => (1..=copies)
                .map(|index| Transform {
                    position: original.position + f64::from(index) * step_mm,
                    ..original
                })
                .collect::<Vec<_>>(),
            Self::Circular {
                copies,
                pivot_mm,
                axis,
                sweep_deg,
                rotate,
            } => {
                let axis = axis.direction();
                let center = source.bounds().center();
                if axis.cross(center - pivot_mm).length() < 0.001 {
                    return Err(Error::Invalid(INVALID_PIVOT));
                }
                let intervals = f64::from(copies) + f64::from(sweep_deg.abs() == 360.0);
                let original_rotation = original.rotation();
                (1..=copies)
                    .map(|index| {
                        let rotation = DQuat::from_axis_angle(
                            axis,
                            sweep_deg.to_radians() * f64::from(index) / intervals,
                        );
                        if rotate {
                            let (x, y, z) = (rotation * original_rotation).to_euler(EulerRot::XYZ);
                            Transform {
                                position: pivot_mm + rotation * (original.position - pivot_mm),
                                rotation_deg: DVec3::new(
                                    x.to_degrees(),
                                    y.to_degrees(),
                                    z.to_degrees(),
                                ),
                                ..original
                            }
                        } else {
                            let offset = pivot_mm + rotation * (center - pivot_mm) - center;
                            Transform {
                                position: original.position + offset,
                                ..original
                            }
                        }
                    })
                    .collect()
            }
        };
        for placement in &placements {
            placement.validate()?;
        }
        Ok(placements)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, sync::Arc};

    use super::*;
    use crate::{Project, load, primitive::Primitive, save};

    fn seed(position: DVec3, rotation_deg: DVec3) -> Result<(Project, u64)> {
        let mut project = Project::default();
        let mesh = Primitive::Box {
            size: DVec3::new(10.0, 6.0, 4.0),
        }
        .build()?;
        let id = project.add("Model".into(), mesh, true)?;
        let object = project.object_mut(id).unwrap();
        object.transform.rotation_deg = rotation_deg;
        object.transform.position += position - object.bounds().center();
        object.print_assignment.material = Some("Test resin".into());
        Ok((project, id))
    }

    #[test]
    fn full_circle_keeps_the_original_and_uses_each_angle_once() -> Result<()> {
        let (mut project, id) = seed(DVec3::new(30.0, 0.0, 5.0), DVec3::new(0.0, 0.0, 15.0))?;
        let pattern = Pattern::Circular {
            copies: 3,
            pivot_mm: DVec3::ZERO,
            axis: Axis::Z,
            sweep_deg: 360.0,
            rotate: true,
        };
        let ids = project.apply_pattern(id, pattern, "Copy", || Ok(()))?;
        let original = project.object(id).unwrap();
        assert!(original.visible);
        let expected = [
            DVec3::new(0.0, 30.0, 5.0),
            DVec3::new(-30.0, 0.0, 5.0),
            DVec3::new(0.0, -30.0, 5.0),
        ];
        for (i, (part, center)) in ids.into_iter().zip(expected).enumerate() {
            let copy = project.object(part).unwrap();
            let turn = DQuat::from_rotation_z((i + 1) as f64 * std::f64::consts::FRAC_PI_2);
            assert!(
                (copy
                    .transform
                    .rotation()
                    .dot(turn * original.transform.rotation())
                    .abs()
                    - 1.0)
                    .abs()
                    < 1e-12
            );
            assert!(copy.bounds().center().abs_diff_eq(center, 1e-8));
            assert_eq!(copy.print_assignment, original.print_assignment);
            assert!(Arc::ptr_eq(&copy.mesh, &original.mesh));
            assert!(copy.print_transform().bounds(&copy.mesh).min.z.abs() < 1e-8);
        }
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("pattern.tntmesh");
        save(&path, &project)?;
        assert_eq!(std::fs::read(&path)?[4], 8);
        let restored = load(&path)?;
        assert_eq!(restored.pattern_edits(), project.pattern_edits());
        let source = restored.object(id).unwrap();
        for &copy in &restored.pattern_edits()[0].copies {
            assert!(Arc::ptr_eq(
                &restored.object(copy).unwrap().mesh,
                &source.mesh
            ));
        }
        Ok(())
    }

    #[test]
    fn partial_arc_and_linear_steps_preserve_orientation_when_requested() -> Result<()> {
        let (mut project, id) = seed(DVec3::new(15.0, 20.0, 0.0), DVec3::new(13.0, 24.0, -15.0))?;
        let original = project.object(id).unwrap().clone();
        let arc = Pattern::Circular {
            copies: 2,
            pivot_mm: DVec3::ZERO,
            axis: Axis::X,
            sweep_deg: -90.0,
            rotate: false,
        };
        let ids = project.apply_pattern(id, arc, "Copy", || Ok(()))?;
        let last = project.object(ids[1]).unwrap();
        assert_eq!(last.transform.rotation_deg, original.transform.rotation_deg);
        assert!(
            last.bounds()
                .center()
                .abs_diff_eq(DVec3::new(15.0, 0.0, -20.0), 1e-8)
        );
        let delta = DVec3::new(13.0, -7.0, 5.0);
        let line = Pattern::Linear {
            copies: 3,
            step_mm: delta,
        };
        let copies = project.apply_pattern(id, line, "Copy", || Ok(()))?;
        for (index, copy) in copies.into_iter().enumerate() {
            let object = project.object(copy).unwrap();
            assert_eq!(
                object.transform.rotation_deg,
                original.transform.rotation_deg
            );
            assert!(object.bounds().center().abs_diff_eq(
                original.bounds().center() + (index + 1) as f64 * delta,
                1e-8
            ));
        }
        assert_eq!(project.pattern_edits().len(), 2);
        Ok(())
    }

    #[test]
    fn degenerate_and_canceled_patterns_commit_no_partial_copies() -> Result<()> {
        let (mut project, id) = seed(DVec3::new(15.0, 20.0, 5.0), DVec3::ZERO)?;
        let before = serde_json::to_vec(&project)?;
        let pivot = project.object(id).unwrap().bounds().center();
        let pattern = Pattern::Circular {
            copies: 3,
            pivot_mm: pivot,
            axis: Axis::Z,
            sweep_deg: 360.0,
            rotate: true,
        };
        assert!(matches!(
            project.apply_pattern(id, pattern, "Copy", || Ok(())),
            Err(Error::Invalid(INVALID_PIVOT))
        ));
        let pattern = Pattern::Linear {
            copies: 3,
            step_mm: DVec3::X * 15.0,
        };
        let calls = Cell::new(0);
        let result = project.apply_pattern(id, pattern, "Copy", || {
            calls.set(calls.get() + 1);
            if calls.get() >= 3 {
                Err(Error::Invalid("Operation canceled"))
            } else {
                Ok(())
            }
        });
        assert!(result.is_err());
        assert_eq!(serde_json::to_vec(&project)?, before);
        Ok(())
    }
}
