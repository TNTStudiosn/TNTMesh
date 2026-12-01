use std::collections::HashMap;

use glam::{DVec2, DVec3};
use manifold_csg::{CrossSection, JoinType, Manifold};

use crate::{
    Error, Mesh, Result,
    geometry::{from_solid, to_solid},
};

use super::Stencil;

#[derive(Clone, Copy, Debug)]
pub struct Placement {
    origin: DVec3,
    forward: DVec3,
    right: DVec3,
    up: DVec3,
}

impl Placement {
    pub fn new(origin: DVec3, normal: DVec3, right: DVec3) -> Result<Self> {
        let error = Error::Invalid("Choose a valid surface and orientation");
        let Some(forward) = normal.try_normalize() else {
            return Err(error);
        };
        let Some(right) = (right - forward * right.dot(forward)).try_normalize() else {
            return Err(error);
        };
        if !origin.is_finite() {
            return Err(error);
        }
        Ok(Self {
            origin,
            forward,
            right,
            up: forward.cross(right),
        })
    }

    fn to_local(self, point: DVec3) -> DVec3 {
        let relative = point - self.origin;
        DVec3::new(
            relative.dot(self.right),
            relative.dot(self.up),
            relative.dot(self.forward),
        )
    }

    fn to_world(self, point: DVec3) -> DVec3 {
        self.origin + self.right * point.x + self.up * point.y + self.forward * point.z
    }
}

#[derive(Clone, Copy, Debug)]
pub enum SurfaceMode {
    Raised,
    Engraved,
    Inlay { clearance: f64 },
}

pub struct SurfaceResult {
    pub base: Mesh,
    pub insert: Option<Mesh>,
}

impl Stencil {
    pub fn on_surface(
        &self,
        host: &Mesh,
        placement: Placement,
        mode: SurfaceMode,
        depth: f64,
    ) -> Result<SurfaceResult> {
        if !(0.1..=12.0).contains(&depth) {
            return Err(Error::Invalid(
                "Surface depth must be between 0.1 mm and 12 mm",
            ));
        }
        let solid = to_solid(host)?;
        let clearance = match mode {
            SurfaceMode::Inlay { clearance } if (0.0..=2.0).contains(&clearance) => clearance,
            SurfaceMode::Inlay { .. } => {
                return Err(Error::Invalid("Inlay clearance must be between 0 and 2 mm"));
            }
            _ => 0.0,
        };
        let offset = (clearance > 0.0).then(|| self.0.offset(clearance, JoinType::Round, 2.0, 16));
        let tool_outline = offset.as_ref().unwrap_or(&self.0);
        let bounds = tool_outline.bounds();
        let min = DVec2::from_array(bounds.min());
        let max = DVec2::from_array(bounds.max());
        let size = max - min;
        if size.max_element() > 160.0 || size.min_element() <= 0.0 {
            return Err(Error::Invalid(
                "A surface design must fit inside a 160 mm square",
            ));
        }
        let projection = Projection::new(host, placement, min, max)?;
        if projection
            .height(DVec2::ZERO)
            .is_none_or(|z| z.abs() > 0.25)
        {
            return Err(Error::Invalid("The selected surface moved or is obscured"));
        }
        let resolution = (size.max_element() / 48.0).clamp(0.4, 3.0);
        let margin = (depth * 0.3).clamp(0.2, 0.6);
        let source_volume = solid.volume();
        let expected_components = solid.decompose().len();
        let (base, insert) = match mode {
            SurfaceMode::Raised => {
                let stamp = projection.extrude(tool_outline, -margin, depth, resolution)?;
                let overlap = solid.intersection(&stamp);
                overlap.status()?;
                if overlap.volume() <= 0.0 {
                    return Err(Error::Invalid(
                        "The raised design is not attached to the surface",
                    ));
                }
                let combined = solid.union(&stamp);
                if combined.volume() <= source_volume {
                    return Err(Error::Invalid(
                        "The raised design did not add visible material",
                    ));
                }
                (combined, None)
            }
            SurfaceMode::Engraved | SurfaceMode::Inlay { .. } => {
                let floor =
                    projection.extrude(tool_outline, -depth - 0.25, -depth - 0.10, resolution)?;
                let outside = floor.difference(&solid);
                outside.status()?;
                if outside.volume() > floor.volume() * 0.003 {
                    return Err(Error::Invalid(
                        "The requested depth would cut through the model wall",
                    ));
                }
                let stamp = projection.extrude(tool_outline, -depth, margin, resolution)?;
                let base = solid.difference(&stamp);
                if base.volume() >= source_volume {
                    return Err(Error::Invalid("The design did not intersect the surface"));
                }
                let insert = if matches!(mode, SurfaceMode::Inlay { .. }) {
                    let bottom_gap = clearance.min(depth * 0.5);
                    let insert =
                        projection.extrude(&self.0, -depth + bottom_gap, 0.0, resolution)?;
                    let clash = base.intersection(&insert);
                    clash.status()?;
                    if clash.volume() > insert.volume() * 1e-4 {
                        return Err(Error::Invalid(
                            "The inlay collides with its cavity. Increase the clearance.",
                        ));
                    }
                    Some(from_solid(&insert)?)
                } else {
                    None
                };
                (base, insert)
            }
        };
        if base.decompose().len() != expected_components {
            return Err(Error::Invalid(
                "The design would detach geometry or cross an edge",
            ));
        }
        Ok(SurfaceResult {
            base: from_solid(&base)?,
            insert,
        })
    }
}

const GRID_WIDTH: usize = 24;

struct Projection {
    placement: Placement,
    min: DVec2,
    size: DVec2,
    reach: f64,
    triangles: Vec<[DVec3; 3]>,
    grid: Vec<Vec<usize>>,
}

impl Projection {
    fn new(host: &Mesh, placement: Placement, min: DVec2, max: DVec2) -> Result<Self> {
        let size = max - min;
        let reach = (size.length() * 0.65).clamp(1.0, 45.0);
        let mut project = Self {
            placement,
            min,
            size,
            reach,
            triangles: Vec::new(),
            grid: vec![Vec::new(); GRID_WIDTH * GRID_WIDTH],
        };
        let mut references = 0;
        for &indices in host.triangles() {
            let [a, b, c] =
                indices.map(|index| placement.to_local(host.vertices()[index as usize]));
            let xy_min = a.min(b).min(c).truncate();
            let xy_max = a.max(b).max(c).truncate();
            let normal = (b - a).cross(c - a);
            if xy_min.x > max.x
                || xy_min.y > max.y
                || xy_max.x < min.x
                || xy_max.y < min.y
                || a.z.min(b.z).min(c.z) > reach
                || a.z.max(b.z).max(c.z) < -reach
                || normal.z <= normal.length() * 0.37
            {
                continue;
            }
            let (x0, y0) = project.cell(xy_min);
            let (x1, y1) = project.cell(xy_max);
            references += (x1 - x0 + 1) * (y1 - y0 + 1);
            if references > 800_000 {
                return Err(Error::Invalid(
                    "The selected surface has too many overlapping faces",
                ));
            }
            let id = project.triangles.len();
            project.triangles.push([a, b, c]);
            for x in x0..=x1 {
                for y in y0..=y1 {
                    project.grid[y * GRID_WIDTH + x].push(id);
                }
            }
        }
        Ok(project)
    }

    fn cell(&self, point: DVec2) -> (usize, usize) {
        let point = ((point - self.min) / self.size * GRID_WIDTH as f64)
            .clamp(DVec2::ZERO, DVec2::splat((GRID_WIDTH - 1) as f64));
        (point.x as usize, point.y as usize)
    }

    fn height(&self, point: DVec2) -> Option<f64> {
        let (x, y) = self.cell(point);
        self.grid[y * GRID_WIDTH + x]
            .iter()
            .filter_map(|&index| {
                let [a, b, c] = self.triangles[index];
                let ab = (b - a).truncate();
                let ac = (c - a).truncate();
                let from = point - a.truncate();
                let area = ab.perp_dot(ac);
                let u = from.perp_dot(ac) / area;
                let v = ab.perp_dot(from) / area;
                let height = a.z + u * (b.z - a.z) + v * (c.z - a.z);
                (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 && height.abs() <= self.reach)
                    .then_some(height)
            })
            .max_by(f64::total_cmp)
    }

    fn extrude(
        &self,
        section: &CrossSection,
        low: f64,
        high: f64,
        resolution: f64,
    ) -> Result<Manifold> {
        let prism = section.extrude(high - low);
        if prism.num_tri() > 30_000 {
            return Err(Error::Invalid("The projected design has too many contours"));
        }
        let prism = prism.refine_to_length(resolution);
        if prism.num_tri() > 250_000 {
            return Err(Error::Invalid("The projected design is too complex"));
        }
        let (mut vertices, stride, indices) = prism.to_mesh_f64();
        let mut heights = HashMap::new();
        let mut surface = Vec::with_capacity(vertices.len() / stride);
        for vertex in vertices.chunks_exact_mut(stride) {
            let point = DVec3::from_slice(vertex);
            let key = point.truncate().to_array().map(f64::to_bits);
            let height = *heights
                .entry(key)
                .or_insert_with(|| self.height(point.truncate()));
            let z = height.ok_or(Error::Invalid(
                "Part of the design falls outside the selected surface",
            ))?;
            surface.push(DVec3::new(point.x, point.y, z));
            let world = self
                .placement
                .to_world(DVec3::new(point.x, point.y, point.z + low + z));
            vertex[..3].copy_from_slice(&world.to_array());
        }
        for &[a, b, c] in indices.as_chunks::<3>().0 {
            for (a, b) in [(a, b), (b, c), (c, a)] {
                let a = surface[a as usize];
                let b = surface[b as usize];
                if (a.z - b.z).abs() > 2.6 * a.truncate().distance(b.truncate()) + 0.035 {
                    return Err(Error::Invalid(
                        "The design crosses an abrupt change in the selected surface",
                    ));
                }
            }
        }
        let world = Manifold::from_mesh_f64(&vertices, stride, &indices)?;
        if world.is_empty() || world.volume() <= 0.0 {
            return Err(Error::Invalid(
                "The projected design did not form a closed solid",
            ));
        }
        Ok(world)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decoration::DEFAULT_FONT, validate_solid};

    #[test]
    fn adds_engraves_and_inlays_text_on_a_curved_surface() -> Result<()> {
        let sphere = from_solid(&Manifold::sphere(25.0, 72))?;
        let placement = Placement::new(DVec3::Z * 25.0, DVec3::Z, DVec3::X)?;
        let text = Stencil::text("O", DEFAULT_FONT, 14.0)?;
        let original = validate_solid(&sphere)?;
        let raised = text.on_surface(&sphere, placement, SurfaceMode::Raised, 1.2)?;
        assert!(validate_solid(&raised.base)? > original);
        let engraved = text.on_surface(&sphere, placement, SurfaceMode::Engraved, 1.4)?;
        assert!(validate_solid(&engraved.base)? < original);
        let inlay = text.on_surface(
            &sphere,
            placement,
            SurfaceMode::Inlay { clearance: 0.2 },
            1.5,
        )?;
        let insert = inlay.insert.expect("inlay insert");
        assert!(validate_solid(&insert)? > 0.0);
        assert!(
            (insert.bounds().size().z - 1.3).abs() > 0.1,
            "insert should follow curvature"
        );
        Ok(())
    }

    #[test]
    fn rejects_decoration_that_crosses_a_thin_wall_or_an_edge() -> Result<()> {
        let plate = from_solid(&Manifold::cube(20.0, 20.0, 0.6, true))?;
        let text = Stencil::text("O", DEFAULT_FONT, 14.0)?;
        let top = Placement::new(DVec3::Z * 0.3, DVec3::Z, DVec3::X)?;
        assert!(
            text.on_surface(&plate, top, SurfaceMode::Engraved, 1.2)
                .is_err()
        );
        let edge = Placement::new(DVec3::new(9.9, 0.0, 0.3), DVec3::Z, DVec3::X)?;
        assert!(
            text.on_surface(&plate, edge, SurfaceMode::Raised, 1.2)
                .is_err()
        );
        Ok(())
    }
}
