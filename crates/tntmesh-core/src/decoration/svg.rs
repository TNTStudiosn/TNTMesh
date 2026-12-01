use std::{fs::File, io::Read, path::Path};

use glam::DVec2;
use manifold_csg::{CrossSection, FillRule};
use usvg::{
    ImageHrefResolver, Node, Options, Tree, roxmltree,
    tiny_skia_path::{Path as VectorPath, PathSegment, Point, Transform},
};

use crate::{Error, Result};

use super::{Outline, Stencil};

const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
const MAX_PATHS: usize = 512;
const MAX_OUTLINE_POINTS: usize = 150_000;

pub fn read_svg(path: &Path, width: f64) -> Result<Stencil> {
    let mut contents = String::new();
    File::open(path)?
        .take(MAX_FILE_BYTES as u64 + 1)
        .read_to_string(&mut contents)?;
    parse(&contents, width)
}

fn parse(contents: &str, width: f64) -> Result<Stencil> {
    if contents.len() > MAX_FILE_BYTES {
        return Err(Error::Invalid("The SVG exceeds the 4 MB file limit"));
    }
    if !(0.5..=500.0).contains(&width) {
        return Err(Error::Invalid(
            "SVG width must be between 0.5 mm and 500 mm",
        ));
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: 12_000,
        ..Default::default()
    };
    let document = roxmltree::Document::parse_with_options(contents, options)
        .map_err(|_| Error::Invalid("The SVG contains invalid or unsupported XML"))?;
    for element in document.descendants().filter(roxmltree::Node::is_element) {
        if element.ancestors().take(65).count() > 64
            || matches!(
                element.tag_name().name(),
                "script" | "foreignObject" | "image" | "feImage"
            )
            || element
                .attributes()
                .any(|attr| attr.name() == "href" && !attr.value().trim().starts_with('#'))
        {
            return Err(Error::Invalid(
                "Use self-contained SVG paths without images or scripts",
            ));
        }
        if element.tag_name().name() == "text" {
            return Err(Error::Invalid(
                "Convert SVG text to paths before importing it",
            ));
        }
    }
    let options = Options {
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Options::default()
    };
    let svg = Tree::from_xmltree(&document, &options)
        .map_err(|_| Error::Invalid("The SVG could not be converted to paths"))?;
    let bounds = svg.root().abs_stroke_bounding_box();
    let scale = width / f64::from(bounds.width());
    let origin = DVec2::new(f64::from(bounds.x()), f64::from(bounds.y()));
    if !scale.is_finite() || scale <= 0.0 || f64::from(bounds.height()) * scale > 5000.0 {
        return Err(Error::Invalid(
            "The SVG bounds are outside the supported range",
        ));
    }
    let mut builder = Builder {
        scale,
        origin,
        sections: Vec::new(),
        remaining: MAX_OUTLINE_POINTS,
    };
    builder.group(svg.root())?;
    let mut sections = builder.sections.into_iter();
    let first = sections
        .next()
        .ok_or(Error::Invalid("The SVG has no visible printable paths"))?;
    let section = sections.fold(first, |combined, region| combined.union(&region));
    let bounds = section.bounds();
    let actual_width = bounds.max()[0] - bounds.min()[0];
    if actual_width <= 0.0 {
        return Err(Error::Invalid("The SVG has no printable width"));
    }
    let factor = width / actual_width;
    Stencil::centered(section.scale(factor, factor))
}

struct Builder {
    scale: f64,
    origin: DVec2,
    sections: Vec<CrossSection>,
    remaining: usize,
}

impl Builder {
    fn group(&mut self, group: &usvg::Group) -> Result<()> {
        if group.opacity().get() == 0.0 {
            return Ok(());
        }
        if group.clip_path().is_some() || group.mask().is_some() || !group.filters().is_empty() {
            return Err(Error::Invalid(
                "Flatten SVG clipping, masks and filters into paths before importing",
            ));
        }
        for child in group.children() {
            match child {
                Node::Group(group) => self.group(group)?,
                Node::Path(path) => self.path(path)?,
                _ => {
                    return Err(Error::Invalid(
                        "The SVG contains elements that cannot become printable paths",
                    ));
                }
            }
        }
        Ok(())
    }

    fn path(&mut self, path: &usvg::Path) -> Result<()> {
        if !path.is_visible() {
            return Ok(());
        }
        if let Some(fill) = path.fill().filter(|fill| fill.opacity().get() > 0.0) {
            let rule = match fill.rule() {
                usvg::FillRule::EvenOdd => FillRule::EvenOdd,
                usvg::FillRule::NonZero => FillRule::NonZero,
            };
            self.push(path.data(), path.abs_transform(), rule)?;
        }
        if let Some(stroke) = path.stroke().filter(|stroke| stroke.opacity().get() > 0.0) {
            if path.data().segments().count() > self.remaining {
                return Err(Error::Invalid("The SVG exceeds the path complexity limit"));
            }
            let resolution = (self.scale * 20.0).clamp(1.0, 16.0) as f32;
            let stroke = path
                .data()
                .stroke(&stroke.to_tiny_skia(), resolution)
                .ok_or(Error::Invalid(
                    "An SVG stroke could not be converted to an outline",
                ))?;
            self.push(&stroke, path.abs_transform(), FillRule::NonZero)?;
        }
        Ok(())
    }

    fn push(&mut self, path: &VectorPath, transform: Transform, rule: FillRule) -> Result<()> {
        if self.sections.len() >= MAX_PATHS || path.segments().count() > self.remaining {
            return Err(Error::Invalid("The SVG exceeds the path complexity limit"));
        }
        let mut outline = Outline::new(0.015);
        let point = |mut point: Point| {
            transform.map_point(&mut point);
            let world =
                (DVec2::new(f64::from(point.x), f64::from(point.y)) - self.origin) * self.scale;
            DVec2::new(world.x, -world.y)
        };
        for segment in path.segments() {
            match segment {
                PathSegment::MoveTo(at) => outline.move_to(point(at)),
                PathSegment::LineTo(at) => outline.line_to(point(at)),
                PathSegment::QuadTo(control, at) => outline.quad_to(point(control), point(at)),
                PathSegment::CubicTo(first, second, at) => {
                    outline.cubic_to(point(first), point(second), point(at))
                }
                PathSegment::Close => outline.close(),
            }
        }
        let contours = outline.finish()?;
        let vertices = contours.iter().map(Vec::len).sum::<usize>();
        self.remaining = self
            .remaining
            .checked_sub(vertices)
            .ok_or(Error::Invalid("The SVG exceeds the path complexity limit"))?;
        self.sections
            .push(CrossSection::from_polygons_with_fill_rule(&contours, rule));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate_solid;

    #[test]
    fn keeps_holes_transforms_and_strokes_in_printable_geometry() -> Result<()> {
        let ring = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80"><g transform="translate(12 7)"><path fill-rule="evenodd" d="M0 0 H60 V40 H0 Z M10 10 H50 V30 H10 Z"/></g></svg>"#;
        let solid = parse(ring, 60.0)?.extrude(2.0)?;
        assert!((validate_solid(&solid)? - 3200.0).abs() < 1e-6);
        assert!((solid.bounds().size().x - 60.0).abs() < 1e-8);
        let line = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path d="M10 20 H90" fill="none" stroke="black" stroke-width="4"/></svg>"#;
        let bar = parse(line, 80.0)?.extrude(2.0)?;
        assert!((validate_solid(&bar)? - 640.0).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn rejects_external_and_active_svg_content() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80"><image href="file:///image.png" width="50" height="50"/></svg>"#;
        assert!(parse(svg, 50.0).is_err());
        let entities = r#"<!DOCTYPE svg [<!ENTITY x "text">]><svg xmlns="http://www.w3.org/2000/svg">&x;</svg>"#;
        assert!(parse(entities, 50.0).is_err());
    }
}
