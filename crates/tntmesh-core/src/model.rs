use glam::{DQuat, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

pub(crate) const MAX_TRIANGLES: usize = 5_000_000;
const COORDINATE_LIMIT_MM: f64 = 1_000_000.0;

#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub min: DVec3,
    pub max: DVec3,
}

impl Bounds {
    pub fn from_points(mut points: impl Iterator<Item = DVec3>) -> Option<Self> {
        let first = points.next()?;
        Some(points.fold(
            Self {
                min: first,
                max: first,
            },
            |bounds, point| Self {
                min: bounds.min.min(point),
                max: bounds.max.max(point),
            },
        ))
    }

    pub fn size(self) -> DVec3 {
        self.max - self.min
    }

    pub fn center(self) -> DVec3 {
        (self.min + self.max) * 0.5
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mesh {
    pub(crate) vertices: Vec<DVec3>,
    pub(crate) triangles: Vec<[u32; 3]>,
}

impl Mesh {
    pub fn new(vertices: Vec<DVec3>, triangles: Vec<[u32; 3]>) -> Result<Self> {
        let mesh = Self {
            vertices,
            triangles,
        };
        mesh.validate()?;
        Ok(mesh)
    }

    pub fn validate(&self) -> Result<()> {
        if self.triangles.is_empty()
            || self.triangles.len() > MAX_TRIANGLES
            || self.vertices.is_empty()
            || self.vertices.len() > self.triangles.len() * 3
        {
            return Err(Error::Invalid(
                "The mesh is empty or exceeds the geometry limits",
            ));
        }
        if self
            .vertices
            .iter()
            .any(|p| !p.is_finite() || p.abs().max_element() > COORDINATE_LIMIT_MM)
        {
            return Err(Error::Invalid(
                "The mesh contains invalid or out-of-range coordinates",
            ));
        }
        if self
            .triangles
            .iter()
            .flatten()
            .any(|&i| i as usize >= self.vertices.len())
        {
            return Err(Error::Invalid(
                "The mesh contains an invalid triangle index",
            ));
        }
        Ok(())
    }

    pub fn vertices(&self) -> &[DVec3] {
        &self.vertices
    }

    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    pub fn bounds(&self) -> Bounds {
        Bounds::from_points(self.vertices.iter().copied()).expect("validated mesh")
    }

    pub fn transformed(&self, transform: Transform) -> Result<Self> {
        transform.validate()?;
        let vertices = self.vertices.iter().map(|&p| transform.point(p)).collect();
        let mut triangles = self.triangles.clone();
        if transform.scale.x.is_sign_negative()
            ^ transform.scale.y.is_sign_negative()
            ^ transform.scale.z.is_sign_negative()
        {
            triangles
                .iter_mut()
                .for_each(|triangle| triangle.swap(1, 2));
        }
        Self::new(vertices, triangles)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub position: DVec3,
    pub rotation_deg: DVec3,
    pub scale: DVec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: DVec3::ZERO,
            rotation_deg: DVec3::ZERO,
            scale: DVec3::ONE,
        }
    }
}

impl Transform {
    pub fn validate(self) -> Result<()> {
        if !self.position.is_finite()
            || self.position.abs().max_element() > COORDINATE_LIMIT_MM
            || !self.rotation_deg.is_finite()
            || self.rotation_deg.abs().max_element() > 360_000.0
            || !self.scale.is_finite()
            || self.scale.abs().min_element() < 1e-6
            || self.scale.abs().max_element() > 1e4
        {
            return Err(Error::Invalid(
                "The transform is outside its supported range",
            ));
        }
        Ok(())
    }

    pub fn rotation(self) -> DQuat {
        let angle = self.rotation_deg * (std::f64::consts::PI / 180.0);
        DQuat::from_euler(EulerRot::XYZ, angle.x, angle.y, angle.z)
    }

    pub fn point(self, point: DVec3) -> DVec3 {
        self.rotation() * (point * self.scale) + self.position
    }

    pub fn bounds(self, mesh: &Mesh) -> Bounds {
        let rotation = self.rotation();
        Bounds::from_points(
            mesh.vertices
                .iter()
                .map(|&p| rotation * (p * self.scale) + self.position),
        )
        .expect("validated mesh")
    }
}
