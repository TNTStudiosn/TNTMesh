use manifold_csg::Manifold;
use serde::{Deserialize, Serialize};

use crate::material::{MaterialFit, MaterialProfile};
use crate::{Connector, Error, Mesh, Printer, Result, geometry::from_solid};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    /// Clearance per side in hundredths of a millimeter.
    pub start: u16,
    pub end: u16,
    pub step: u16,
}

impl Default for Range {
    fn default() -> Self {
        Self {
            start: 0,
            end: 40,
            step: 5,
        }
    }
}

impl Range {
    pub fn samples(self) -> Result<Vec<u16>> {
        if self.step == 0 || self.end < self.start || self.end > 500 {
            return Err(Error::Invalid(
                "Enter a valid clearance range and a positive increment",
            ));
        }
        let count = (self.end - self.start) / self.step + 1;
        if count > 25 {
            return Err(Error::Invalid("Use at most 25 samples per calibration"));
        }
        Ok((0..count)
            .map(|index| self.start + index * self.step)
            .collect())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fit {
    NoEntry,
    Partial,
    Tight,
    Correct,
    SlightlyLoose,
    Loose,
}

impl Fit {
    pub const ALL: [Self; 6] = [
        Self::NoEntry,
        Self::Partial,
        Self::Tight,
        Self::Correct,
        Self::SlightlyLoose,
        Self::Loose,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    printer: Printer,
    material: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    material_profile: Option<MaterialFit>,
    hexagonal: bool,
    width: u16,
    length: u16,
    axial_clearance: u16,
}

impl Key {
    pub fn vertical(printer: &Printer, material: &str, connector: Connector) -> Option<Self> {
        connector.validate().ok()?;
        let material = material_label(material)?;
        let hundredths = |value: f64| (value * 100.0).round() as u16;
        Some(Self {
            printer: printer.clone(),
            material,
            material_profile: None,
            hexagonal: connector.hexagonal,
            width: hundredths(connector.diameter),
            length: hundredths(connector.length),
            axial_clearance: hundredths(connector.axial_clearance),
        })
    }

    pub fn with_material_profile(mut self, profile: Option<&MaterialProfile>) -> Option<Self> {
        if let Some(profile) = profile {
            if self.printer.technology() != profile.family.technology()
                || self.material != profile.name.to_lowercase()
            {
                return None;
            }
            self.material_profile = Some(profile.fit_signature());
        }
        Some(self)
    }

    pub fn printer_name(&self) -> &str {
        self.printer.name()
    }
}

pub(crate) fn material_label(material: &str) -> Option<String> {
    let material = material.trim();
    (!material.is_empty() && crate::print_layout::valid_material(material))
        .then(|| material.to_lowercase())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Measurement {
    key: Key,
    value: u16,
    fit: Fit,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Measurements(Vec<Measurement>);

impl Measurements {
    pub fn for_material<'a>(
        &'a self,
        profile: &MaterialProfile,
    ) -> impl Iterator<Item = (&'a Key, u16, Fit)> + use<'a> {
        let name = profile.name.to_lowercase();
        let signature = profile.fit_signature();
        self.0.iter().rev().filter_map(move |sample| {
            (sample.key.material == name
                && sample.key.material_profile.as_ref() == Some(&signature))
            .then_some((&sample.key, sample.value, sample.fit))
        })
    }

    pub fn record(&mut self, key: Key, value: u16, fit: Fit) -> Result<()> {
        if value > 500 {
            return Err(Error::Invalid(
                "The measured clearance is outside its supported range",
            ));
        }
        if let Some(index) = self
            .0
            .iter()
            .position(|sample| sample.key == key && sample.value == value)
        {
            self.0.remove(index);
        }
        if self.0.len() == 4096 {
            return Err(Error::Invalid("The calibration library is full"));
        }
        self.0.push(Measurement { key, value, fit });
        Ok(())
    }

    pub fn result(&self, key: &Key, value: u16) -> Option<Fit> {
        self.0
            .iter()
            .rev()
            .find(|sample| &sample.key == key && sample.value == value)
            .map(|sample| sample.fit)
    }

    pub fn clearance(&self, key: &Key) -> Option<f64> {
        self.0
            .iter()
            .rev()
            .find(|sample| &sample.key == key && sample.fit == Fit::Correct && sample.value <= 500)
            .map(|sample| f64::from(sample.value) * 0.01)
    }
}

pub struct Kit {
    pub pin: Mesh,
    pub sockets: Vec<(u16, Mesh)>,
}

/// Builds separate vertical pieces so the pin and sockets can be placed independently in a slicer.
pub fn build(connector: Connector, range: Range) -> Result<Kit> {
    connector.validate()?;
    let values = range.samples()?;
    let width =
        (connector.diameter * 1.2 + f64::from(range.end) * 0.024 + 2.4 * connector.wall.max(2.0))
            .max(12.0);
    let pin_base =
        Manifold::cube(width, width, 3.0, false).translate(-width * 0.5, -width * 0.5, 0.0);
    let pin = pin_base.union(
        &connector
            .gauge(connector.length + 0.25, 0.0)
            .translate(0.0, 0.0, 2.75),
    );
    let depth = connector.length + connector.axial_clearance;
    let height = depth + connector.wall.max(2.0);
    let coupon = Manifold::cube(width, width + 7.0, height, false).translate(
        -width * 0.5,
        -width * 0.5 - 7.0,
        0.0,
    );
    let mut sockets = Vec::with_capacity(values.len());
    for value in values {
        let cavity = connector
            .gauge(depth + 0.25, f64::from(value) * 0.01)
            .translate(0.0, 0.0, height - depth);
        let mut socket = coupon.difference(&cavity);
        for (index, glyph) in format!("{:.2}", f64::from(value) * 0.01)
            .bytes()
            .enumerate()
        {
            let x = -4.55 + index as f64 * 2.52;
            let y = -width * 0.5 - 5.4;
            if glyph == b'.' {
                socket = socket.union(&Manifold::cube(0.68, 0.68, 0.66, false).translate(
                    x + 0.92,
                    y,
                    height - 0.16,
                ));
            } else {
                socket = add_digit(socket, glyph, x, y, height);
            }
        }
        if socket.decompose().len() != 1 {
            return Err(Error::Invalid(
                "A calibration label failed to attach to its sample",
            ));
        }
        sockets.push((value, from_solid(&socket)?));
    }
    Ok(Kit {
        pin: from_solid(&pin)?,
        sockets,
    })
}

fn add_digit(mut body: Manifold, digit: u8, x: f64, y: f64, height: f64) -> Manifold {
    const MASKS: [u8; 10] = [63, 6, 91, 79, 102, 109, 125, 7, 127, 111];
    let segments = [
        (0.35, 3.85, 1.45, 0.58),
        (1.63, 2.35, 0.58, 1.38),
        (1.63, 0.66, 0.58, 1.38),
        (0.35, 0.0, 1.45, 0.58),
        (0.0, 0.66, 0.58, 1.38),
        (0.0, 2.35, 0.58, 1.38),
        (0.35, 1.92, 1.45, 0.58),
    ];
    let mask = MASKS[usize::from(digit - b'0')];
    for (index, (dx, dy, width, length)) in segments.into_iter().enumerate() {
        if mask & (1 << index) != 0 {
            let mark =
                Manifold::cube(width, length, 0.66, false).translate(x + dx, y + dy, height - 0.16);
            body = body.union(&mark);
        }
    }
    body
}

#[cfg(test)]
mod tests {
    use glam::DVec3;

    use super::*;
    use crate::{Plane, Project, example_figure, stl, validate_solid};

    #[test]
    fn round_and_hexagonal_gauges_export_as_closed_stl()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        for hexagonal in [false, true] {
            let connector = Connector {
                hexagonal,
                ..Connector::default()
            };
            let kit = build(
                connector,
                Range {
                    start: 10,
                    end: 20,
                    step: 5,
                },
            )?;
            assert_eq!(
                kit.sockets
                    .iter()
                    .map(|sample| sample.0)
                    .collect::<Vec<_>>(),
                [10, 15, 20]
            );
            let volumes: Vec<f64> = kit
                .sockets
                .iter()
                .map(|(_, mesh)| validate_solid(mesh))
                .collect::<Result<_>>()?;
            for (clearance, mesh) in &kit.sockets {
                let radius = mesh
                    .vertices()
                    .iter()
                    .filter(|point| (point.z - 2.0).abs() < 1e-8)
                    .map(|point| point.truncate().length())
                    .reduce(f64::max)
                    .expect("cavity floor");
                let factor = if hexagonal {
                    1.0 / (std::f64::consts::PI / 6.0).cos()
                } else {
                    1.0
                };
                assert!(
                    (radius - (connector.diameter * 0.5 + f64::from(*clearance) * 0.01) * factor)
                        .abs()
                        < 1e-8
                );
            }
            let pin = folder.path().join(format!("pin-{hexagonal}.stl"));
            stl::write(&pin, &kit.pin, false)?;
            assert!(validate_solid(&stl::read(&pin)?)? > 0.0);
            let gauge = folder.path().join(format!("gauge-{hexagonal}.stl"));
            stl::write(&gauge, &kit.sockets[1].1, false)?;
            assert!((validate_solid(&stl::read(&gauge)?)? - volumes[1]).abs() < 0.001);
        }
        Ok(())
    }

    #[test]
    fn material_measurements_follow_physical_parameters() -> Result<()> {
        use crate::material::{Family, Price};

        let mut material = MaterialProfile {
            name: "Standard resin".into(),
            family: Family::StandardResin,
            color: Some([100, 100, 100]),
            ..MaterialProfile::default()
        };
        let printer = Printer::Mars5Ultra;
        let key = Key::vertical(&printer, &material.name, Connector::default()).unwrap();
        let mut measurements = Measurements::default();
        measurements.record(key.clone(), 30, Fit::Correct)?;
        let profiled = key.clone().with_material_profile(Some(&material)).unwrap();
        assert_eq!(measurements.clearance(&profiled), None);
        measurements.record(profiled.clone(), 20, Fit::Correct)?;

        let bytes = serde_json::to_vec(&measurements)?;
        let restored: Measurements = serde_json::from_slice(&bytes)?;
        assert_eq!(restored.for_material(&material).count(), 1);
        assert_eq!(restored.clearance(&key), Some(0.30));
        material.price = Some(Price {
            currency: "MXN".into(),
            cents_per_kg: 60_000,
        });
        assert_eq!(
            restored.clearance(&key.clone().with_material_profile(Some(&material)).unwrap()),
            Some(0.20)
        );
        material.color = Some([80, 20, 50]);
        assert_eq!(restored.for_material(&material).count(), 0);
        assert_eq!(
            restored.clearance(&key.with_material_profile(Some(&material)).unwrap()),
            None
        );
        Ok(())
    }

    #[test]
    fn stored_measurement_applies_only_to_matching_printer_material_and_dimensions() -> Result<()> {
        let mut connector = Connector::default();
        let material = "Standard resin";
        let printer = Printer::Mars5Ultra;
        let key = Key::vertical(&printer, material, connector).expect("valid key");
        let mut profile = Measurements::default();
        profile.record(key.clone(), 10, Fit::Tight)?;
        profile.record(key.clone(), 25, Fit::Correct)?;
        profile.record(key.clone(), 30, Fit::Loose)?;
        let persisted = serde_json::to_string(&profile)?;
        let restored: Measurements = serde_json::from_str(&persisted)?;
        assert_eq!(restored.result(&key, 30), Some(Fit::Loose));
        assert!(
            restored
                .clearance(
                    &Key::vertical(&printer, "ABS-like resin", connector).expect("valid key")
                )
                .is_none()
        );
        assert!(
            restored
                .clearance(
                    &Key::vertical(&Printer::BambuA1Mini, material, connector).expect("valid key")
                )
                .is_none()
        );
        let different = Connector {
            length: 6.0,
            ..connector
        };
        assert!(
            restored
                .clearance(&Key::vertical(&printer, material, different).expect("valid key"))
                .is_none()
        );
        connector.radial_clearance = restored.clearance(&key).expect("stored correct fit");
        let mut project = Project::default();
        let model = project.add("Figure".to_owned(), example_figure()?, false)?;
        let origin = DVec3::Z * 70.0;
        let [piece, _] = project.cut(model, Plane::through(DVec3::Z, origin)?)?;
        project.add_connector(piece, origin, connector)?;
        assert_eq!(
            project.joints[0]
                .connector
                .expect("connector placed")
                .1
                .radial_clearance,
            0.25
        );
        Ok(())
    }
}
