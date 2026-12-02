use manifold_csg::Manifold;
use serde::{Deserialize, Serialize};

use crate::{
    Error, Mesh, Printer, Result,
    calibration::material_label,
    geometry::from_solid,
    material::{MaterialFit, MaterialProfile},
};

pub const DEFAULT_UM: [u32; 3] = [30_000, 20_000, 10_000];
const MIN_UM: [u32; 3] = [20_000, 20_000, 5_000];
const MAX_UM: u32 = 120_000;
pub const MAX_MEASURED_UM: u32 = 200_000;

pub fn nominal_range_mm(axis: usize) -> std::ops::RangeInclusive<f64> {
    mm(MIN_UM[axis])..=mm(MAX_UM)
}

fn mm(microns: u32) -> f64 {
    f64::from(microns) / 1000.0
}

fn valid_nominal(nominal_um: [u32; 3]) -> bool {
    nominal_um
        .iter()
        .zip(MIN_UM)
        .all(|(&v, min)| (min..=MAX_UM).contains(&v))
}

/// Builds a cross with wide caliper faces on X and Y and a center boss for Z.
pub fn build(nominal_um: [u32; 3]) -> Result<Mesh> {
    if !valid_nominal(nominal_um) {
        return Err(Error::Invalid(
            "The dimensional coupon size is outside its supported range",
        ));
    }
    let [x, y, z] = nominal_um.map(mm);
    let beam_x = Manifold::cube(x, 8.0, 3.0, false).translate(-x * 0.5, -4.0, 0.0);
    let beam_y = Manifold::cube(8.0, y, 3.0, false).translate(-4.0, -y * 0.5, 0.0);
    let tower = Manifold::cube(8.0, 8.0, z, false).translate(-4.0, -4.0, 0.0);
    let cross = Manifold::batch_union(&[beam_x, beam_y, tower]);
    let marks = [
        (
            x * 0.5 - 3.0,
            0.0,
            3.0,
            &[([-1.0, -1.0], [1.0, 1.0]), ([-1.0, 1.0], [1.0, -1.0])][..],
        ),
        (
            0.0,
            y * 0.5 - 3.0,
            3.0,
            &[
                ([-1.0, 1.0], [0.0, 0.0]),
                ([1.0, 1.0], [0.0, 0.0]),
                ([0.0, 0.0], [0.0, -1.0]),
            ],
        ),
        (
            0.0,
            0.0,
            z,
            &[
                ([-1.0, 1.0], [1.0, 1.0]),
                ([1.0, 1.0], [-1.0, -1.0]),
                ([-1.0, -1.0], [1.0, -1.0]),
            ],
        ),
    ];
    let mut engravings = Vec::new();
    for (x, y, top, segments) in marks {
        for &([ax, ay], [bx, by]) in segments {
            let (dx, dy): (f64, f64) = (bx - ax, by - ay);
            engravings.push(
                Manifold::cube(dx.hypot(dy) + 0.44, 0.58, 0.65, false)
                    .translate(-0.22, -0.29, 0.0)
                    .rotate(0.0, 0.0, dy.atan2(dx).to_degrees())
                    .translate(x + ax, y + ay, top - 0.45),
            );
        }
    }
    from_solid(&cross.difference(&Manifold::batch_union(&engravings)))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    printer: Printer,
    material: String,
    material_profile: Option<MaterialFit>,
    nominal_um: [u32; 3],
}

impl Key {
    pub fn new(
        printer: &Printer,
        material: &str,
        profile: Option<&MaterialProfile>,
        nominal_um: [u32; 3],
    ) -> Option<Self> {
        let material = material_label(material)?;
        if !valid_nominal(nominal_um)
            || profile.is_some_and(|profile| {
                printer.technology() != profile.family.technology()
                    || profile.name.to_lowercase() != material
            })
        {
            return None;
        }
        Some(Self {
            printer: printer.clone(),
            material,
            material_profile: profile.map(MaterialProfile::fit_signature),
            nominal_um,
        })
    }

    pub fn printer_name(&self) -> &str {
        self.printer.name()
    }

    pub fn nominal_um(&self) -> [u32; 3] {
        self.nominal_um
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading(pub [Option<u32>; 3]);

impl Reading {
    pub fn validate(self) -> bool {
        self.0.iter().any(Option::is_some)
            && self
                .0
                .iter()
                .flatten()
                .all(|v| (1..=MAX_MEASURED_UM).contains(v))
    }

    pub fn deviation_mm(self, key: &Key) -> [Option<f64>; 3] {
        std::array::from_fn(|i| self.0[i].map(|value| mm(value) - mm(key.nominal_um[i])))
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Measurements(Vec<(Key, Reading)>);

impl Measurements {
    pub fn record(&mut self, key: Key, reading: Reading) -> Result<()> {
        if !reading.validate() {
            return Err(Error::Invalid("Enter at least one valid measurement"));
        }
        if let Some(index) = self.0.iter().position(|(saved, _)| *saved == key) {
            self.0.remove(index);
        }
        if self.0.len() >= 4096 {
            return Err(Error::Invalid(
                "The dimensional calibration library is full",
            ));
        }
        self.0.push((key, reading));
        Ok(())
    }

    pub fn result(&self, key: &Key) -> Option<Reading> {
        self.0
            .iter()
            .rev()
            .find(|(saved, _)| saved == key)
            .map(|(_, reading)| *reading)
    }

    pub fn for_material<'a>(
        &'a self,
        profile: &MaterialProfile,
    ) -> impl Iterator<Item = (&'a Key, Reading)> + use<'a> {
        let material = profile.name.to_lowercase();
        let signature = profile.fit_signature();
        self.0.iter().rev().filter_map(move |(key, reading)| {
            (key.material == material && key.material_profile.as_ref() == Some(&signature))
                .then_some((key, *reading))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{material::Family, stl, validate_solid};

    #[test]
    fn labeled_coupon_checks_all_three_dimensions_after_stl_round_trip() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("XYZ.stl");
        for nominal in [DEFAULT_UM, MIN_UM, [48_130, 39_240, 67_360]] {
            let mesh = build(nominal)?;
            assert!(validate_solid(&mesh)? > 0.0);
            stl::write(&path, &mesh, true)?;
            let doc = stl::read(&path)?;
            let size = doc.bounds().size().to_array();
            assert!(
                size.into_iter()
                    .zip(nominal)
                    .all(|(actual, expected)| (actual - mm(expected)).abs() < 1.0e-5)
            );
            assert!(doc.bounds().min.z.abs() < 1.0e-7);
        }
        Ok(())
    }

    #[test]
    fn stores_independent_axis_errors_only_for_the_matching_coupon_and_profile() -> Result<()> {
        let mut profile = MaterialProfile {
            name: "Resina".into(),
            family: Family::StandardResin,
            ..MaterialProfile::default()
        };
        let key = Key::new(&Printer::Mars5Ultra, " resina ", Some(&profile), DEFAULT_UM).unwrap();
        let reading = Reading([Some(29_850), None, Some(10_050)]);
        let mut measurements = Measurements::default();
        measurements.record(key.clone(), reading)?;
        let errors = reading.deviation_mm(&key);
        assert!((errors[0].unwrap() + 0.15).abs() < 1.0e-10);
        assert_eq!(errors[1], None);
        assert!((errors[2].unwrap() - 0.05).abs() < 1.0e-10);
        let restored: Measurements = serde_json::from_str(&serde_json::to_string(&measurements)?)?;
        assert_eq!(restored.result(&key), Some(reading));
        assert_eq!(restored.for_material(&profile).count(), 1);
        assert!(Key::new(&Printer::BambuA1Mini, "resina", Some(&profile), DEFAULT_UM).is_none());
        profile.compensation_um[0] = 130;
        assert_eq!(restored.for_material(&profile).count(), 0);
        let other = Key::new(
            &Printer::Mars5Ultra,
            "resina",
            Some(&profile),
            [35_000, 23_000, 14_000],
        )
        .unwrap();
        assert_eq!(restored.result(&other), None);
        Ok(())
    }
}
