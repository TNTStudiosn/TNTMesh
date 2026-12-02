use glam::DVec3;
use manifold_csg::{CrossSection, JoinType, Manifold};

use crate::{Error, Mesh, Result, geometry::from_solid};

pub const MAX_MM: f64 = 1500.0;
const SEGMENTS: i32 = 64;

#[derive(Debug, Clone, Copy)]
pub enum Primitive {
    Box {
        size: DVec3,
    },
    Sphere {
        diameter: f64,
    },
    Cylinder {
        diameter: f64,
        height: f64,
    },
    Cone {
        diameter: f64,
        height: f64,
    },
    Torus {
        outer: f64,
        section: f64,
    },
    Prism {
        diameter: f64,
        height: f64,
        sides: u8,
    },
    Pyramid {
        diameter: f64,
        height: f64,
        sides: u8,
    },
    Capsule {
        diameter: f64,
        height: f64,
    },
    Tube {
        outer: f64,
        inner: f64,
        height: f64,
    },
    Ring {
        outer: f64,
        inner: f64,
        height: f64,
    },
    Plate {
        size: DVec3,
    },
    RoundedBox {
        size: DVec3,
        radius: f64,
    },
}

impl Primitive {
    pub const TEMPLATES: [Self; 12] = [
        Self::Box {
            size: DVec3::splat(24.0),
        },
        Self::Sphere { diameter: 24.0 },
        Self::Cylinder {
            diameter: 24.0,
            height: 20.0,
        },
        Self::Cone {
            diameter: 24.0,
            height: 25.0,
        },
        Self::Torus {
            outer: 30.0,
            section: 6.0,
        },
        Self::Prism {
            diameter: 24.0,
            height: 20.0,
            sides: 6,
        },
        Self::Pyramid {
            diameter: 30.0,
            height: 24.0,
            sides: 4,
        },
        Self::Capsule {
            diameter: 16.0,
            height: 30.0,
        },
        Self::Tube {
            outer: 26.0,
            inner: 20.0,
            height: 22.0,
        },
        Self::Ring {
            outer: 26.0,
            inner: 16.0,
            height: 3.0,
        },
        Self::Plate {
            size: DVec3::new(40.0, 30.0, 1.5),
        },
        Self::RoundedBox {
            size: DVec3::new(35.0, 24.0, 12.0),
            radius: 4.0,
        },
    ];

    pub fn validate(self) -> Result<()> {
        let valid = |value| (0.1..=MAX_MM).contains(&value);
        let sizes = |size: DVec3| size.to_array().into_iter().all(valid);
        let result = match self {
            Self::Box { size } | Self::Plate { size } => sizes(size),
            Self::Sphere { diameter } => valid(diameter),
            Self::Cylinder { diameter, height } | Self::Cone { diameter, height } => {
                valid(diameter) && valid(height)
            }
            Self::Prism {
                diameter,
                height,
                sides,
            }
            | Self::Pyramid {
                diameter,
                height,
                sides,
            } => valid(diameter) && valid(height) && (3..=24).contains(&sides),
            Self::Capsule { diameter, height } => {
                valid(diameter) && valid(height) && height >= diameter
            }
            Self::Tube {
                outer,
                inner,
                height,
            }
            | Self::Ring {
                outer,
                inner,
                height,
            } => valid(outer) && valid(inner) && valid(height) && outer - inner >= 0.2 - 1.0e-12,
            Self::Torus { outer, section } => {
                valid(outer) && valid(section) && outer - section * 2.0 >= 0.1 - 1.0e-12
            }
            Self::RoundedBox { size, radius } => {
                sizes(size) && valid(radius) && size.x.min(size.y) - 2.0 * radius >= 0.01 - 1.0e-12
            }
        };
        result
            .then_some(())
            .ok_or(Error::Invalid("The primitive dimensions are invalid"))
    }

    pub fn build(self) -> Result<Mesh> {
        self.validate()?;
        let solid = match self {
            Self::Box { size } | Self::Plate { size } => {
                Manifold::cube(size.x, size.y, size.z, false)
            }
            Self::Sphere { diameter } => Manifold::sphere(diameter * 0.5, SEGMENTS),
            Self::Cylinder { diameter, height } => {
                Manifold::cylinder(height, diameter * 0.5, diameter * 0.5, SEGMENTS, false)
            }
            Self::Cone { diameter, height } => {
                Manifold::cylinder(height, diameter * 0.5, 0.0, SEGMENTS, false)
            }
            Self::Torus { outer, section } => {
                let profile =
                    CrossSection::circle(section * 0.5, 32).translate((outer - section) * 0.5, 0.0);
                Manifold::revolve(&profile, SEGMENTS, 360.0)
            }
            Self::Prism {
                diameter,
                height,
                sides,
            } => Manifold::cylinder(
                height,
                diameter * 0.5,
                diameter * 0.5,
                i32::from(sides),
                false,
            ),
            Self::Pyramid {
                diameter,
                height,
                sides,
            } => Manifold::cylinder(height, diameter * 0.5, 0.0, i32::from(sides), false),
            Self::Capsule { diameter, height } => {
                let sphere = Manifold::sphere(diameter * 0.5, SEGMENTS);
                if height == diameter {
                    sphere
                } else {
                    Manifold::batch_hull(&[
                        sphere.clone(),
                        sphere.translate(0.0, 0.0, height - diameter),
                    ])
                }
            }
            Self::Tube {
                outer,
                inner,
                height,
            }
            | Self::Ring {
                outer,
                inner,
                height,
            } => {
                let profile = CrossSection::circle(outer * 0.5, SEGMENTS)
                    .difference(&CrossSection::circle(inner * 0.5, SEGMENTS));
                profile.extrude(height)
            }
            Self::RoundedBox { size, radius } => {
                CrossSection::square(size.x - radius * 2.0, size.y - radius * 2.0, true)
                    .offset(radius, JoinType::Round, 2.0, SEGMENTS)
                    .extrude(size.z)
            }
        };
        from_solid(&solid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Project, load, save, stl, validate_solid};

    #[test]
    fn all_solid_templates_save_with_their_print_dimensions() -> Result<()> {
        let expected = [
            [24.0, 24.0, 24.0],
            [24.0, 24.0, 24.0],
            [24.0, 24.0, 20.0],
            [24.0, 24.0, 25.0],
            [30.0, 30.0, 6.0],
            [24.0, 12.0 * 3.0_f64.sqrt(), 20.0],
            [30.0, 30.0, 24.0],
            [16.0, 16.0, 30.0],
            [26.0, 26.0, 22.0],
            [26.0, 26.0, 3.0],
            [40.0, 30.0, 1.5],
            [35.0, 24.0, 12.0],
        ];
        let mut project = Project::default();
        for (index, (primitive, dimensions)) in
            Primitive::TEMPLATES.into_iter().zip(expected).enumerate()
        {
            let mesh = primitive.build()?;
            assert!(validate_solid(&mesh)? > 0.0);
            let id = project.add(format!("Shape {index}"), mesh, true)?;
            let bounds = project.object(id).unwrap().bounds();
            assert!(bounds.min.z.abs() < 1e-8);
            assert!(
                bounds
                    .size()
                    .abs_diff_eq(DVec3::from_array(dimensions), 1e-5),
                "{primitive:?}: {:?}",
                bounds.size()
            );
        }
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("shapes.tntmesh");
        save(&path, &project)?;
        let restored = load(&path)?;
        let shape = restored.objects.last().unwrap();
        let path = directory.path().join("part.stl");
        stl::write(&path, &shape.mesh, false)?;
        assert!(validate_solid(&stl::read(&path)?)? > 0.0);
        assert_eq!(restored.objects.len(), Primitive::TEMPLATES.len());
        Ok(())
    }

    #[test]
    fn refuses_empty_cross_sections_and_keeps_a_through_hole() -> Result<()> {
        assert!(
            Primitive::Ring {
                outer: 20.0,
                inner: 20.0,
                height: 2.0
            }
            .build()
            .is_err()
        );
        assert!(
            Primitive::Torus {
                outer: 20.0,
                section: 10.0
            }
            .build()
            .is_err()
        );
        assert!(
            Primitive::Capsule {
                diameter: 20.0,
                height: 19.0
            }
            .build()
            .is_err()
        );
        assert!(
            Primitive::Plate {
                size: DVec3::new(20.0, 20.0, 0.0)
            }
            .build()
            .is_err()
        );
        let ring = Primitive::Ring {
            outer: 20.0,
            inner: 10.0,
            height: 2.0,
        }
        .build()?;
        assert!((validate_solid(&ring)? - 150.0 * std::f64::consts::PI).abs() < 0.8);
        Ok(())
    }
}
