use glam::{DQuat, DVec3};
use manifold_csg::Manifold;
use serde::{Deserialize, Serialize};

use crate::{Error, Mesh, Result};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Plane {
    pub normal: DVec3,
    pub offset: f64,
}

impl Plane {
    pub fn through(normal: DVec3, point: DVec3) -> Result<Self> {
        let normal = normal
            .try_normalize()
            .ok_or(Error::Invalid("The cut direction is invalid"))?;
        let plane = Self {
            normal,
            offset: normal.dot(point),
        };
        plane.validate()?;
        Ok(plane)
    }

    pub(crate) fn validate(self) -> Result<()> {
        if !self.normal.is_normalized() || !self.offset.is_finite() {
            return Err(Error::Invalid("The cut plane is invalid"));
        }
        Ok(())
    }

    pub fn project(self, point: DVec3) -> DVec3 {
        point - self.normal * (self.normal.dot(point) - self.offset)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Connector {
    pub diameter: f64,
    pub length: f64,
    pub radial_clearance: f64,
    pub axial_clearance: f64,
    pub wall: f64,
    pub hexagonal: bool,
}

impl Default for Connector {
    fn default() -> Self {
        Self {
            diameter: 5.0,
            length: 4.0,
            radial_clearance: 0.15,
            axial_clearance: 0.2,
            wall: 1.0,
            hexagonal: false,
        }
    }
}

impl Connector {
    pub(crate) fn socket_radius(self) -> f64 {
        self.radius(self.radial_clearance)
    }

    fn radius(self, clearance: f64) -> f64 {
        let apothem = self.diameter * 0.5 + clearance;
        if self.hexagonal {
            apothem / (std::f64::consts::PI / 6.0).cos()
        } else {
            apothem
        }
    }

    pub(crate) fn gauge(self, height: f64, clearance_per_side: f64) -> Manifold {
        let segments = if self.hexagonal { 6 } else { 64 };
        let radius = self.radius(clearance_per_side);
        Manifold::cylinder(height, radius, radius, segments, false)
    }

    pub(crate) fn validate(self) -> Result<()> {
        let range = |value: f64, min, max| (min..=max).contains(&value);
        if !range(self.diameter, 0.5, 100.0)
            || !range(self.length, 0.5, 100.0)
            || !range(self.radial_clearance, 0.0, 5.0)
            || !range(self.axial_clearance, 0.0, 10.0)
            || !range(self.wall, 0.1, 20.0)
        {
            return Err(Error::Invalid(
                "The connector dimensions are outside their supported range",
            ));
        }
        Ok(())
    }
}

pub(crate) fn to_solid(mesh: &Mesh) -> Result<Manifold> {
    mesh.validate()?;
    let vertices: Vec<f64> = mesh
        .vertices()
        .iter()
        .flat_map(|vertex| vertex.to_array())
        .collect();
    let indices: Vec<u64> = mesh
        .triangles()
        .iter()
        .flatten()
        .copied()
        .map(u64::from)
        .collect();
    let solid = Manifold::from_mesh_f64(&vertices, 3, &indices)?;
    volume(&solid)?;
    Ok(solid)
}

fn volume(solid: &Manifold) -> Result<f64> {
    solid.status()?;
    let value = solid.volume();
    if solid.is_empty() || !value.is_finite() || value <= 0.0 {
        return Err(Error::Invalid(
            "A closed solid with positive volume is required",
        ));
    }
    Ok(value)
}

pub(crate) fn from_solid(solid: &Manifold) -> Result<Mesh> {
    volume(solid)?;
    let (vertices, stride, indices) = solid.to_mesh_f64();
    let vertices = vertices
        .chunks_exact(stride)
        .map(DVec3::from_slice)
        .collect();
    let (faces, leftover) = indices.as_chunks::<3>();
    if !leftover.is_empty() || indices.len() / 3 > crate::model::MAX_TRIANGLES {
        return Err(Error::Invalid("The solid exceeds the geometry limits"));
    }
    let triangles = faces
        .iter()
        .map(|face| face.map(|index| index as u32))
        .collect();
    Mesh::new(vertices, triangles)
}

pub fn validate_solid(mesh: &Mesh) -> Result<f64> {
    volume(&to_solid(mesh)?)
}

pub fn split(mesh: &Mesh, plane: Plane) -> Result<[Mesh; 2]> {
    plane.validate()?;
    let input = to_solid(mesh)?;
    let expected = input.volume();
    let (positive, negative) = input.split_by_plane(plane.normal.to_array(), plane.offset);
    if positive.is_empty() || negative.is_empty() {
        return Err(Error::Invalid(
            "The plane does not divide the model into two nonempty sides",
        ));
    }
    let actual = volume(&positive)? + volume(&negative)?;
    if (actual - expected).abs() > expected * 1e-7 {
        return Err(Error::Invalid(
            "The cut failed the volume conservation check",
        ));
    }
    Ok([from_solid(&positive)?, from_solid(&negative)?])
}

pub fn connect(
    positive: &Mesh,
    negative: &Mesh,
    plane: Plane,
    point: DVec3,
    spec: Connector,
) -> Result<[Mesh; 2]> {
    plane.validate()?;
    spec.validate()?;
    if !point.is_finite() {
        return Err(Error::Invalid("The connector position is invalid"));
    }
    let socket_side = to_solid(positive)?;
    let pin_side = to_solid(negative)?;
    let center = plane.project(point);
    let axis = plane.normal;
    let rotation = DQuat::from_rotation_arc(DVec3::Z, axis);
    let x = rotation * DVec3::X;
    let y = rotation * DVec3::Y;
    let prism = |start: f64, end: f64, clearance: f64| {
        let origin = center + axis * start;
        spec.gauge(end - start, clearance).transform(&[
            x.x, x.y, x.z, y.x, y.y, y.z, axis.x, axis.y, axis.z, origin.x, origin.y, origin.z,
        ])
    };
    let root = spec.length.min(1.0) * 0.5;
    let depth = spec.length + spec.axial_clearance;
    let contains = |host: &Manifold, gauge: Manifold| -> Result<bool> {
        let expected = volume(&gauge)?;
        let intersection = host.intersection(&gauge);
        intersection.status()?;
        Ok((intersection.volume() - expected).abs() <= expected * 1e-7)
    };
    if !contains(&pin_side, prism(-root, 0.0, spec.wall))?
        || !contains(
            &socket_side,
            prism(0.0, depth + spec.wall, spec.radial_clearance + spec.wall),
        )?
    {
        return Err(Error::Invalid(
            "The connector does not fit here with the required wall thickness",
        ));
    }
    let pin = pin_side.union(&prism(-root, spec.length, 0.0));
    let socket = socket_side.difference(&prism(-root, depth, spec.radial_clearance));
    if pin.decompose().len() != pin_side.decompose().len()
        || socket.decompose().len() != socket_side.decompose().len()
        || volume(&pin)? <= pin_side.volume()
        || volume(&socket)? >= socket_side.volume()
    {
        return Err(Error::Invalid(
            "The connector failed the solid and attachment checks",
        ));
    }
    Ok([from_solid(&socket)?, from_solid(&pin)?])
}

/// An original test piece with a broad head, narrow neck and solid base.
pub fn example_figure() -> Result<Mesh> {
    let base = Manifold::cylinder(9.0, 28.0, 27.0, 72, false);
    let torso = Manifold::sphere(26.0, 64)
        .scale(0.82, 0.64, 1.12)
        .translate(0.0, 0.0, 34.0);
    let neck = Manifold::cylinder(25.0, 12.0, 11.5, 48, false).translate(0.0, 0.0, 52.0);
    let head = Manifold::sphere(29.0, 64)
        .scale(1.0, 0.88, 0.88)
        .translate(0.0, 0.0, 88.0);
    from_solid(&base.union(&torso).union(&neck).union(&head))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hollow_cut_preserves_inner_walls_and_rejects_a_connector_in_the_void() -> Result<()> {
        let cavity = Manifold::cube(16.0, 16.0, 16.0, true);
        let shell = Manifold::cube(20.0, 20.0, 20.0, true).difference(&cavity);
        let mesh = from_solid(&shell)?;
        let plane = Plane::through(DVec3::Z, DVec3::ZERO)?;
        let [top, bottom] = split(&mesh, plane)?;
        let half_volume = (20.0_f64.powi(3) - 16.0_f64.powi(3)) * 0.5;
        for piece in [&top, &bottom] {
            assert!((validate_solid(piece)? - half_volume).abs() < 1e-8);
        }
        assert!(connect(&top, &bottom, plane, DVec3::ZERO, Connector::default()).is_err());
        Ok(())
    }

    #[test]
    fn tangent_cut_is_rejected_and_mirrored_solids_keep_winding() -> Result<()> {
        let cube = from_solid(&Manifold::cube(20.0, 20.0, 20.0, true))?;
        let mirror = crate::Transform {
            scale: DVec3::new(-1.0, 1.0, 1.0),
            ..Default::default()
        };
        let mirrored = cube.transformed(mirror)?;
        assert!((validate_solid(&mirrored)? - 8000.0).abs() < 1e-8);
        let tangent = Plane::through(DVec3::X, DVec3::X * 10.0)?;
        assert!(split(&mirrored, tangent).is_err());
        Ok(())
    }
}
