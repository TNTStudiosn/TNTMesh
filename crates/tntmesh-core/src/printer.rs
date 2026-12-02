use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
    sync::Arc,
};

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::{Bounds, Error, Result};

pub const MICRONS_PER_MM: f64 = 1000.0;
pub(crate) const BED_EPSILON: f64 = 1e-7;
const MAX_PROFILE_BYTES: u64 = 1024 * 1024;
const MAX_DIMENSION_UM: u32 = 10_000_000;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Technology {
    #[default]
    Fdm,
    Resin,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BedShape {
    #[default]
    Rectangle,
    Circle,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    #[default]
    Center,
    FrontLeft,
}

/// A rectangular region measured from the front-left corner of the bed envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exclusion {
    pub start_um: [u32; 2],
    pub size_um: [u32; 2],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrinterProfile {
    pub name: String,
    pub manufacturer: String,
    pub model: String,
    pub technology: Technology,
    pub size_um: [u32; 3],
    pub shape: BedShape,
    pub origin: Origin,
    pub xy_margin_um: u32,
    pub top_margin_um: u32,
    pub exclusions: Vec<Exclusion>,
    pub xy_resolution_um: Option<[u32; 2]>,
    pub nozzle_um: Option<u32>,
    pub materials: Vec<String>,
    pub connector_clearance_um: Option<u32>,
    pub compensation_um: [i32; 3],
    pub minimum_wall_um: Option<u32>,
}

impl Default for PrinterProfile {
    fn default() -> Self {
        Self {
            name: String::new(),
            manufacturer: String::new(),
            model: String::new(),
            technology: Technology::Fdm,
            size_um: [200_000; 3],
            shape: BedShape::Rectangle,
            origin: Origin::Center,
            xy_margin_um: 0,
            top_margin_um: 0,
            exclusions: Vec::new(),
            xy_resolution_um: None,
            nozzle_um: Some(400),
            materials: Vec::new(),
            connector_clearance_um: None,
            compensation_um: [0; 3],
            minimum_wall_um: None,
        }
    }
}

impl PrinterProfile {
    pub fn validate(&self) -> Result<()> {
        let label = |value: &str| {
            value.trim() == value
                && value.chars().count() <= 120
                && !value.chars().any(char::is_control)
        };
        if self.name.is_empty()
            || ![&self.name, &self.manufacturer, &self.model]
                .iter()
                .all(|v| label(v))
        {
            return Err(Error::Invalid(
                "Enter a valid printer name, manufacturer and model",
            ));
        }
        let [width, depth, height] = self.size_um;
        if self
            .size_um
            .iter()
            .any(|size| !(1000..=MAX_DIMENSION_UM).contains(size))
            || (self.shape == BedShape::Circle && width != depth)
            || self.xy_margin_um.saturating_mul(2) >= width.min(depth)
            || self.top_margin_um >= height
        {
            return Err(Error::Invalid(
                "Check the bed dimensions and margins. A circular bed needs equal X and Y.",
            ));
        }
        for region in &self.exclusions {
            if (0..2).any(|axis| {
                region.size_um[axis] == 0
                    || region.start_um[axis].saturating_add(region.size_um[axis])
                        > self.size_um[axis]
            }) {
                return Err(Error::Invalid(
                    "An excluded region extends beyond the bed envelope",
                ));
            }
        }
        if self
            .xy_resolution_um
            .is_some_and(|xy| xy.into_iter().any(|v| !(1..=10_000).contains(&v)))
            || self.nozzle_um.is_some_and(|v| !(1..=10_000).contains(&v))
            || self.connector_clearance_um.is_some_and(|v| v > 5000)
            || self
                .minimum_wall_um
                .is_some_and(|v| !(1..=100_000).contains(&v))
            || self
                .compensation_um
                .iter()
                .any(|v| v.unsigned_abs() > 100_000)
            || self.materials.iter().any(|name| {
                name.is_empty() || !label(name) || !crate::print_layout::valid_material(name)
            })
        {
            return Err(Error::Invalid(
                "Check resolution, nozzle size, fit values and material names",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Printer {
    #[default]
    Mars5Ultra,
    BambuA1Mini,
    Mars5,
    Mars4Ultra,
    Saturn4Ultra,
    Saturn4Ultra16k,
    Ender3V3Se,
    Ender3V3,
    Ender3V3Ke,
    BambuA1,
    BambuP1s,
    PhotonMono,
    PrusaMk4s,
    Custom(Arc<PrinterProfile>),
}

struct Preset {
    name: &'static str,
    manufacturer: &'static str,
    model: &'static str,
    technology: Technology,
    size: [u32; 3],
    resolution: Option<[u32; 2]>,
    nozzle: Option<u32>,
    origin: Origin,
    exclusions: &'static [Exclusion],
}

impl Preset {
    const fn resin(
        name: &'static str,
        manufacturer: &'static str,
        model: &'static str,
        size: [u32; 3],
        resolution: [u32; 2],
    ) -> Self {
        Self {
            name,
            manufacturer,
            model,
            technology: Technology::Resin,
            size,
            resolution: Some(resolution),
            nozzle: None,
            origin: Origin::Center,
            exclusions: &[],
        }
    }

    const fn fdm(
        name: &'static str,
        manufacturer: &'static str,
        model: &'static str,
        size: [u32; 3],
    ) -> Self {
        Self {
            name,
            manufacturer,
            model,
            technology: Technology::Fdm,
            size,
            resolution: None,
            nozzle: Some(400),
            origin: Origin::FrontLeft,
            exclusions: &[],
        }
    }
}

impl Printer {
    pub const ALL: [Self; 13] = [
        Self::Mars5Ultra,
        Self::Mars5,
        Self::Mars4Ultra,
        Self::Saturn4Ultra,
        Self::Saturn4Ultra16k,
        Self::Ender3V3Se,
        Self::Ender3V3,
        Self::Ender3V3Ke,
        Self::BambuA1,
        Self::BambuA1Mini,
        Self::BambuP1s,
        Self::PhotonMono,
        Self::PrusaMk4s,
    ];

    fn preset(&self) -> Preset {
        match self {
            Self::Mars5Ultra => Preset::resin(
                "Elegoo Mars 5 Ultra",
                "Elegoo",
                "Mars 5 Ultra",
                [153_360, 77_760, 165_000],
                [18, 18],
            ),
            Self::Mars5 => Preset::resin(
                "Elegoo Mars 5",
                "Elegoo",
                "Mars 5",
                [143_430, 89_600, 150_000],
                [35, 35],
            ),
            Self::Mars4Ultra => Preset::resin(
                "Elegoo Mars 4 Ultra",
                "Elegoo",
                "Mars 4 Ultra",
                [153_360, 77_760, 165_000],
                [18, 18],
            ),
            Self::Saturn4Ultra => Preset::resin(
                "Elegoo Saturn 4 Ultra 12K",
                "Elegoo",
                "Saturn 4 Ultra 12K",
                [218_880, 122_880, 220_000],
                [19, 24],
            ),
            Self::Saturn4Ultra16k => Preset::resin(
                "Elegoo Saturn 4 Ultra 16K",
                "Elegoo",
                "Saturn 4 Ultra 16K",
                [211_680, 118_370, 220_000],
                [14, 19],
            ),
            Self::Ender3V3Se => Preset::fdm(
                "Creality Ender-3 V3 SE",
                "Creality",
                "Ender-3 V3 SE",
                [220_000, 220_000, 250_000],
            ),
            Self::Ender3V3 => Preset::fdm(
                "Creality Ender-3 V3",
                "Creality",
                "Ender-3 V3",
                [220_000, 220_000, 250_000],
            ),
            Self::Ender3V3Ke => Preset::fdm(
                "Creality Ender-3 V3 KE",
                "Creality",
                "Ender-3 V3 KE",
                [220_000, 220_000, 240_000],
            ),
            Self::BambuA1 => Preset::fdm("Bambu Lab A1", "Bambu Lab", "A1", [256_000; 3]),
            Self::BambuA1Mini => Preset {
                origin: Origin::Center,
                ..Preset::fdm("Bambu Lab A1 mini", "Bambu Lab", "A1 mini", [180_000; 3])
            },
            Self::BambuP1s => Preset {
                exclusions: &[Exclusion {
                    start_um: [0, 0],
                    size_um: [18_000, 28_000],
                }],
                ..Preset::fdm("Bambu Lab P1S", "Bambu Lab", "P1S", [256_000; 3])
            },
            Self::PhotonMono => Preset::resin(
                "Anycubic Photon Mono",
                "Anycubic",
                "Photon Mono",
                [130_000, 80_000, 165_000],
                [51, 51],
            ),
            Self::PrusaMk4s => {
                Preset::fdm("Prusa MK4S", "Prusa", "MK4S", [250_000, 210_000, 220_000])
            }
            Self::Custom(_) => unreachable!("custom profile"),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Custom(profile) => &profile.name,
            _ => self.preset().name,
        }
    }

    pub fn profile(&self) -> PrinterProfile {
        if let Self::Custom(profile) = self {
            return profile.as_ref().clone();
        }
        let preset = self.preset();
        PrinterProfile {
            name: preset.name.into(),
            manufacturer: preset.manufacturer.into(),
            model: preset.model.into(),
            technology: preset.technology,
            size_um: preset.size,
            xy_resolution_um: preset.resolution,
            nozzle_um: preset.nozzle,
            origin: preset.origin,
            exclusions: preset.exclusions.to_vec(),
            ..PrinterProfile::default()
        }
    }

    pub fn validate(&self) -> Result<()> {
        if let Self::Custom(profile) = self {
            profile.validate()?;
        }
        Ok(())
    }

    pub(crate) fn introduced_in_schema_five(&self) -> bool {
        !matches!(self, Self::Mars5Ultra | Self::BambuA1Mini)
    }

    pub fn size(&self) -> DVec3 {
        self.bed().size
    }

    pub fn contains(&self, bounds: Bounds) -> bool {
        self.bed().fit(bounds).fits()
    }

    pub fn material_names(&self) -> &[String] {
        match self {
            Self::Custom(profile) => &profile.materials,
            _ => &[],
        }
    }

    pub fn technology(&self) -> Technology {
        match self {
            Self::Custom(profile) => profile.technology,
            _ => self.preset().technology,
        }
    }

    pub fn connector_clearance(&self) -> Option<f64> {
        match self {
            Self::Custom(profile) => profile
                .connector_clearance_um
                .map(|um| f64::from(um) / MICRONS_PER_MM),
            _ => None,
        }
    }

    pub fn bed(&self) -> BuildVolume<'_> {
        let (size, shape, origin, margin, top, exclusions) = match self {
            Self::Custom(profile) => (
                profile.size_um,
                profile.shape,
                profile.origin,
                profile.xy_margin_um,
                profile.top_margin_um,
                profile.exclusions.as_slice(),
            ),
            _ => {
                let preset = self.preset();
                (
                    preset.size,
                    BedShape::Rectangle,
                    preset.origin,
                    0,
                    0,
                    preset.exclusions,
                )
            }
        };
        BuildVolume {
            size: DVec3::from_array(size.map(f64::from)) / MICRONS_PER_MM,
            shape,
            origin,
            margin: f64::from(margin) / MICRONS_PER_MM,
            top_margin: f64::from(top) / MICRONS_PER_MM,
            exclusions,
        }
    }
}

#[derive(Clone, Copy)]
pub struct BuildVolume<'a> {
    pub size: DVec3,
    pub shape: BedShape,
    pub origin: Origin,
    pub margin: f64,
    pub top_margin: f64,
    exclusions: &'a [Exclusion],
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VolumeFit {
    pub axes: [bool; 3],
    pub circular_edge: bool,
    pub excluded: bool,
}

impl VolumeFit {
    pub fn fits(self) -> bool {
        self == Self::default()
    }
}

impl<'a> BuildVolume<'a> {
    pub fn usable(self) -> Bounds {
        let half = self.size * 0.5 - DVec3::splat(self.margin);
        Bounds {
            min: (-half).with_z(0.0),
            max: half.with_z(self.size.z - self.top_margin),
        }
    }

    pub fn front_left_shift(self) -> DVec3 {
        (self.size * 0.5).with_z(0.0)
    }

    pub fn origin_shift(self) -> DVec3 {
        match self.origin {
            Origin::Center => DVec3::ZERO,
            Origin::FrontLeft => self.front_left_shift(),
        }
    }

    pub fn is_simple_rectangle(self) -> bool {
        self.shape == BedShape::Rectangle && self.exclusions.is_empty()
    }

    pub fn excluded_regions(self) -> impl Iterator<Item = Bounds> + 'a {
        self.exclusions.iter().map(move |region| {
            let point = |value: [u32; 2]| DVec2::from_array(value.map(f64::from)) / MICRONS_PER_MM;
            let min = point(region.start_um) - self.front_left_shift().truncate();
            let max = min + point(region.size_um);
            Bounds {
                min: min.extend(0.0),
                max: max.extend(self.size.z),
            }
        })
    }

    pub fn fit(self, bounds: Bounds) -> VolumeFit {
        let allowed = self.usable();
        let delta = (allowed.min - bounds.min).max(bounds.max - allowed.max);
        let axes = delta.to_array().map(|distance| distance > BED_EPSILON);
        let circular_edge = self.shape == BedShape::Circle
            && bounds.min.abs().max(bounds.max.abs()).truncate().length()
                > allowed.max.x + BED_EPSILON;
        let excluded = self.excluded_regions().any(|region| {
            let overlap = bounds.max.min(region.max) - bounds.min.max(region.min);
            overlap.x > BED_EPSILON && overlap.y > BED_EPSILON
        });
        VolumeFit {
            axes,
            circular_edge,
            excluded,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct ProfileFile {
    version: u32,
    profile: PrinterProfile,
}

pub fn read_profile(path: &Path) -> Result<PrinterProfile> {
    let file = File::open(path)?;
    let mut input = BufReader::new(file).take(MAX_PROFILE_BYTES + 1);
    let value: ProfileFile = serde_json::from_reader(&mut input)?;
    if input.limit() == 0 || value.version != 1 {
        return Err(Error::Invalid(
            "The printer profile version or file size is unsupported",
        ));
    }
    value.profile.validate()?;
    Ok(value.profile)
}

pub fn write_profile(path: &Path, profile: &PrinterProfile) -> Result<()> {
    profile.validate()?;
    let value = ProfileFile {
        version: 1,
        profile: profile.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&value)?;
    if bytes.len() as u64 >= MAX_PROFILE_BYTES {
        return Err(Error::Invalid(
            "The printer profile exceeds the supported file size",
        ));
    }
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    {
        let mut output = BufWriter::new(file.as_file_mut());
        output.write_all(&bytes)?;
        output.flush()?;
    }
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct PrinterLibrary {
    custom: Vec<Arc<PrinterProfile>>,
    favorites: Vec<Printer>,
    default: Option<Printer>,
}

impl PrinterLibrary {
    pub fn choices(&self) -> Vec<Printer> {
        let mut choices: Vec<_> = Printer::ALL
            .into_iter()
            .chain(self.custom.iter().cloned().map(Printer::Custom))
            .collect();
        choices.sort_by_key(|printer| !self.is_favorite(printer));
        choices
    }

    pub fn preferred(&self) -> Printer {
        self.default.clone().unwrap_or_default()
    }

    pub fn set_default(&mut self, printer: Printer) {
        self.default = Some(printer);
    }

    pub fn is_favorite(&self, printer: &Printer) -> bool {
        self.favorites.contains(printer)
    }

    pub fn toggle_favorite(&mut self, printer: Printer) {
        if let Some(index) = self
            .favorites
            .iter()
            .position(|existing| *existing == printer)
        {
            self.favorites.remove(index);
        } else {
            self.favorites.push(printer);
        }
    }

    pub fn editable(&self, printer: &Printer) -> bool {
        matches!(printer, Printer::Custom(profile) if self.custom.contains(profile))
    }

    pub fn save_profile(
        &mut self,
        editing: Option<&Printer>,
        profile: PrinterProfile,
    ) -> Result<Printer> {
        profile.validate()?;
        let index = match editing {
            None => None,
            Some(Printer::Custom(original)) => Some(
                self.custom
                    .iter()
                    .position(|entry| entry == original)
                    .ok_or(Error::Invalid(
                        "The profile to edit is no longer in the library",
                    ))?,
            ),
            Some(_) => return Err(Error::Invalid("Duplicate a factory profile to edit it")),
        };
        let name = profile.name.to_lowercase();
        if Printer::ALL
            .iter()
            .any(|printer| printer.name().to_lowercase() == name)
            || self.custom.iter().enumerate().any(|(position, printer)| {
                Some(position) != index && printer.name.to_lowercase() == name
            })
        {
            return Err(Error::Invalid("A printer with this name already exists"));
        }
        let profile = Arc::new(profile);
        let saved = Printer::Custom(Arc::clone(&profile));
        if let Some(index) = index {
            let previous = Printer::Custom(std::mem::replace(&mut self.custom[index], profile));
            if self.default.as_ref() == Some(&previous) {
                self.default = Some(saved.clone());
            }
            if let Some(favorite) = self.favorites.iter_mut().find(|entry| **entry == previous) {
                *favorite = saved.clone();
            }
        } else {
            self.custom.push(profile);
        }
        Ok(saved)
    }

    pub fn validate(&self) -> Result<()> {
        for profile in &self.custom {
            profile.validate()?;
        }
        for printer in self.favorites.iter().chain(&self.default) {
            printer.validate()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Project, example_figure, load, save};

    #[test]
    fn edited_library_defaults_leave_project_snapshots_intact() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let preset = folder.path().join("profile.json");
        let document = folder.path().join("snapshot.tntmesh");
        let mut library = PrinterLibrary::default();
        let mut profile = PrinterProfile {
            name: "Tall resin tower".into(),
            manufacturer: "TNTStudios".into(),
            model: "Tower".into(),
            technology: Technology::Resin,
            size_um: [90_000, 150_000, 225_000],
            shape: BedShape::Rectangle,
            origin: Origin::FrontLeft,
            materials: vec!["Standard resin".into()],
            connector_clearance_um: Some(250),
            nozzle_um: None,
            compensation_um: [120, -40, 0],
            ..PrinterProfile::default()
        };
        write_profile(&preset, &profile)?;
        assert_eq!(read_profile(&preset)?, profile);
        let printer = library.save_profile(None, read_profile(&preset)?)?;
        library.toggle_favorite(printer.clone());
        library.set_default(printer.clone());
        let mut project = Project::default();
        project.printer = library.preferred();
        let part = project.add("Example".into(), example_figure()?, true)?;
        project.object_mut(part).unwrap().print_assignment.printer = Some(printer.clone());
        save(&document, &project)?;
        assert_eq!(&std::fs::read(&document)?[..8], b"TNTM\x05\0\0\0");

        profile.size_um[0] = 120_000;
        let updated = library.save_profile(Some(&printer), profile)?;
        assert_eq!(library.preferred(), updated);
        assert!(library.is_favorite(&updated));
        assert!(!library.is_favorite(&printer));
        assert_eq!(library.choices()[0], updated);

        let reopened = load(&document)?;
        assert_eq!(reopened.printer, printer);
        let part = reopened.object(part).unwrap();
        assert_eq!(reopened.part_printer(part).size().x, 90.0);
        assert_eq!(library.preferred().size().x, 120.0);
        assert_eq!(
            reopened.part_printer(part).bed().origin_shift(),
            DVec3::new(45.0, 75.0, 0.0)
        );
        Ok(())
    }

    #[test]
    fn rejects_out_of_range_or_oversized_profile_files() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("bad.json");
        let profile = PrinterProfile {
            name: "Bad circle".into(),
            shape: BedShape::Circle,
            size_um: [100_000, 101_000, 150_000],
            ..PrinterProfile::default()
        };
        assert!(write_profile(&path, &profile).is_err());
        assert!(!path.exists());
        std::fs::write(&path, " ".repeat(MAX_PROFILE_BYTES as usize + 32))?;
        assert!(read_profile(&path).is_err());
        Ok(())
    }
}
