use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{Error, Result, print_layout::valid_material, printer::Technology};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Family {
    #[default]
    Pla,
    PlaPlus,
    Petg,
    Abs,
    Asa,
    Tpu,
    Nylon,
    CustomFilament,
    StandardResin,
    AbsLikeResin,
    ToughResin,
    FlexibleResin,
    WaterWashableResin,
    ClearResin,
    CustomResin,
}

impl Family {
    pub const ALL: [Self; 15] = [
        Self::Pla,
        Self::PlaPlus,
        Self::Petg,
        Self::Abs,
        Self::Asa,
        Self::Tpu,
        Self::Nylon,
        Self::CustomFilament,
        Self::StandardResin,
        Self::AbsLikeResin,
        Self::ToughResin,
        Self::FlexibleResin,
        Self::WaterWashableResin,
        Self::ClearResin,
        Self::CustomResin,
    ];

    pub fn technology(self) -> Technology {
        match self {
            Self::Pla
            | Self::PlaPlus
            | Self::Petg
            | Self::Abs
            | Self::Asa
            | Self::Tpu
            | Self::Nylon
            | Self::CustomFilament => Technology::Fdm,
            _ => Technology::Resin,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Price {
    pub currency: String,
    pub cents_per_kg: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialProfile {
    pub name: String,
    pub family: Family,
    pub brand: String,
    pub color: Option<[u8; 3]>,
    /// Milligrams per cubic centimeter.
    pub density_mg_cm3: Option<u32>,
    pub price: Option<Price>,
    pub connector_clearance_um: Option<u32>,
    pub compensation_um: [i32; 3],
    pub minimum_wall_um: Option<u32>,
    pub notes: String,
}

impl MaterialProfile {
    pub fn validate(&self) -> Result<()> {
        if self.name.is_empty()
            || self.name.trim() != self.name
            || !valid_material(&self.name)
            || self.brand.trim() != self.brand
            || !valid_material(&self.brand)
        {
            return Err(Error::Invalid("Enter a valid material name and brand"));
        }
        if self
            .density_mg_cm3
            .is_some_and(|v| !(1..=100_000).contains(&v))
            || self.connector_clearance_um.is_some_and(|v| v > 5000)
            || self
                .minimum_wall_um
                .is_some_and(|v| !(1..=100_000).contains(&v))
            || self
                .compensation_um
                .iter()
                .any(|v| v.unsigned_abs() > 100_000)
            || self.notes.chars().count() > 2000
        {
            return Err(Error::Invalid(
                "Check the material properties and reference values",
            ));
        }
        if self.price.as_ref().is_some_and(|price| {
            price.currency.len() != 3
                || !price.currency.bytes().all(|c| c.is_ascii_uppercase())
                || price.cents_per_kg > 100_000_000_000
        }) {
            return Err(Error::Invalid(
                "Use a three-letter currency code and a valid price per kilogram",
            ));
        }
        Ok(())
    }

    pub fn connector_clearance(&self) -> Option<f64> {
        self.connector_clearance_um
            .map(|value| f64::from(value) / 1000.0)
    }

    pub(crate) fn fit_signature(&self) -> MaterialFit {
        MaterialFit {
            family: self.family,
            brand: self.brand.clone(),
            color: self.color,
            density_mg_cm3: self.density_mg_cm3,
            compensation_um: self.compensation_um,
        }
    }
}

/// Price and notes are intentionally outside the identity of a measured fit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MaterialFit {
    family: Family,
    brand: String,
    color: Option<[u8; 3]>,
    density_mg_cm3: Option<u32>,
    compensation_um: [i32; 3],
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct MaterialLibrary(Vec<Arc<MaterialProfile>>);

impl MaterialLibrary {
    pub fn profiles(&self) -> &[Arc<MaterialProfile>] {
        &self.0
    }

    pub fn compatible(
        &self,
        technology: Technology,
    ) -> impl Iterator<Item = &Arc<MaterialProfile>> {
        self.0
            .iter()
            .filter(move |profile| profile.family.technology() == technology)
    }

    pub fn save(&mut self, index: Option<usize>, profile: MaterialProfile) -> Result<usize> {
        profile.validate()?;
        let name = profile.name.to_lowercase();
        if self
            .0
            .iter()
            .enumerate()
            .any(|(i, existing)| Some(i) != index && existing.name.to_lowercase() == name)
        {
            return Err(Error::Invalid("A material with this name already exists"));
        }
        let profile = Arc::new(profile);
        if let Some(index) = index {
            *self
                .0
                .get_mut(index)
                .ok_or(Error::Invalid("Select a material to edit"))? = profile;
            Ok(index)
        } else {
            self.0.push(profile);
            Ok(self.0.len() - 1)
        }
    }

    pub fn validate(&self) -> Result<()> {
        for profile in &self.0 {
            profile.validate()?;
        }
        Ok(())
    }
}
