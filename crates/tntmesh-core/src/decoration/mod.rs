mod outline;
mod surface;
mod svg;

use std::{fs::File, io::Read, path::Path};

use glam::DVec2;
use harfrust::{
    Buffer, Font, GlyphId, ShapeOptions, ShaperFont,
    font::glyph::outline::{DrawMemory, DrawOptions},
    shape,
};
use manifold_csg::{CrossSection, FillRule};

use crate::{Error, Mesh, Result, geometry::from_solid};

use outline::Outline;

pub use surface::{Placement, SurfaceMode, SurfaceResult};
pub use svg::read_svg;

pub const DEFAULT_FONT: &[u8] = epaint_default_fonts::UBUNTU_LIGHT;
const MAX_FONT_BYTES: usize = 16 * 1024 * 1024;

pub struct Stencil(CrossSection);

impl Stencil {
    pub fn text(text: &str, font: &[u8], size: f64) -> Result<Self> {
        if !(0.5..=500.0).contains(&size) {
            return Err(Error::Invalid(
                "Text size must be between 0.5 mm and 500 mm",
            ));
        }
        if text.trim().is_empty() || text.chars().count() > 256 || text.lines().count() > 12 {
            return Err(Error::Invalid(
                "Enter up to 256 characters on at most 12 lines",
            ));
        }
        if font.len() > MAX_FONT_BYTES {
            return Err(Error::Invalid("The font exceeds the 16 MB limit"));
        }
        let shaping_font =
            Font::new(font.to_vec(), 0).ok_or(Error::Invalid("The font file is invalid"))?;
        let shaper = ShaperFont::new(&shaping_font);
        let glyphs = shaping_font.outline_glyphs();
        let scale = size / f64::from(shaping_font.units_per_em());
        let line_height = size * 1.35;
        let mut outline = Outline::new(0.015);
        for (line_index, line) in text.lines().enumerate() {
            let mut buffer = Buffer::new();
            buffer.push_str(line);
            buffer.guess_segment_properties();
            shape(&shaper, &mut buffer, ShapeOptions::default())
                .map_err(|_| Error::Invalid("The text could not be shaped with this font"))?;
            let mut pen = DVec2::new(0.0, -line_height * line_index as f64);
            for (glyph, position) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
                if glyph.glyph_id == 0 {
                    return Err(Error::Invalid(
                        "The font is missing a character in the text",
                    ));
                }
                let offset = DVec2::new(f64::from(position.x_offset), f64::from(position.y_offset));
                let mut pen_outline = outline.font_pen(scale, pen + offset * scale);
                if let Some(outline) = glyphs.get(GlyphId::new(glyph.glyph_id)) {
                    if outline.required_memory_size() > MAX_FONT_BYTES {
                        return Err(Error::Invalid(
                            "The font glyph exceeds its complexity limit",
                        ));
                    }
                    outline
                        .draw(
                            &DrawOptions::default(),
                            DrawMemory::Scratch,
                            &mut pen_outline,
                        )
                        .map_err(|_| Error::Invalid("The font glyph could not be traced"))?;
                } else if line
                    .get(glyph.cluster as usize..)
                    .and_then(|text| text.chars().next())
                    .is_none_or(|c| !c.is_whitespace())
                {
                    return Err(Error::Invalid(
                        "The selected font has a glyph without printable outlines",
                    ));
                }
                pen += DVec2::new(f64::from(position.x_advance), f64::from(position.y_advance))
                    * scale;
            }
        }
        let section = section_from_outline(outline, FillRule::NonZero)?;
        Self::centered(section)
    }

    fn centered(section: CrossSection) -> Result<Self> {
        if section.is_empty() || !section.area().is_finite() || section.area() <= 0.0 {
            return Err(Error::Invalid("The design has no printable outlines"));
        }
        let bounds = section.bounds();
        let min = DVec2::from_array(bounds.min());
        let max = DVec2::from_array(bounds.max());
        if !(min.is_finite() && max.is_finite()) || (max - min).max_element() > 5000.0 {
            return Err(Error::Invalid("The design exceeds the supported size"));
        }
        let center = (min + max) * 0.5;
        Ok(Self(section.translate(-center.x, -center.y)))
    }

    pub fn extrude(&self, depth: f64) -> Result<Mesh> {
        if !(0.1..=100.0).contains(&depth) {
            return Err(Error::Invalid(
                "Extrusion depth must be between 0.1 mm and 100 mm",
            ));
        }
        from_solid(&self.0.extrude(depth))
    }
}

fn section_from_outline(outline: Outline, rule: FillRule) -> Result<CrossSection> {
    Ok(CrossSection::from_polygons_with_fill_rule(
        &outline.finish()?,
        rule,
    ))
}

pub fn read_font(path: &Path) -> Result<Vec<u8>> {
    let mut font = Vec::new();
    File::open(path)?
        .take(MAX_FONT_BYTES as u64 + 1)
        .read_to_end(&mut font)?;
    if font.len() > MAX_FONT_BYTES {
        return Err(Error::Invalid("The font exceeds the 16 MB limit"));
    }
    Ok(font)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate_solid;

    #[test]
    fn font_outlines_keep_counters_and_spanish_accents() -> Result<()> {
        let ring = Stencil::text("O", DEFAULT_FONT, 20.0)?;
        assert_eq!(ring.0.to_polygons().len(), 2);
        let body = ring.extrude(2.0)?;
        let bounds = body.bounds().size();
        assert_eq!(bounds.z, 2.0);
        assert!(validate_solid(&body)? < bounds.x * bounds.y * bounds.z);
        let sample = Stencil::text("Ñandú\nMéxico", DEFAULT_FONT, 12.0)?.extrude(1.5)?;
        assert!(sample.bounds().size().y > 17.0);
        assert!(validate_solid(&sample)? > 0.0);
        assert!(Stencil::text("abc", b"invalid font", 12.0).is_err());
        Ok(())
    }
}
