use eframe::egui::{self, RichText};
use tntmesh_core::{
    dimensional::{self, DEFAULT_UM, Key, MAX_MEASURED_UM, Reading},
    stl,
};

use crate::{
    app::{App, Lang},
    tools::measure,
    work::{Job, Outcome},
};

const AXES: [&str; 3] = ["X", "Y", "Z"];

pub struct DimensionalLab {
    nominal_um: [u32; 3],
    measurements: [String; 3],
    key: Option<Key>,
}

impl Default for DimensionalLab {
    fn default() -> Self {
        Self {
            nominal_um: DEFAULT_UM,
            measurements: std::array::from_fn(|_| String::new()),
            key: None,
        }
    }
}

impl App {
    pub fn dimensional_lab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let lab = &mut self.lab.dimensional;
        let mut export = false;
        ui.group(|ui| {
            ui.heading(lang.t("XYZ test coupon", "Probeta XYZ"));
            ui.label(lang.t(
                "Set the nominal dimensions. In the slicer, align the engraved X and Y arms with the printer axes.",
                "Define las dimensiones nominales. En el laminador, alinea los brazos marcados X e Y con los ejes de la impresora.",
            ));
            ui.horizontal_wrapped(|ui| {
                for (i, axis) in AXES.into_iter().enumerate() {
                    let mut size = f64::from(lab.nominal_um[i]) / 1000.0;
                    if measure(ui, axis, &mut size, dimensional::nominal_range_mm(i)) {
                        lab.nominal_um[i] = (size * 1000.0).round() as u32;
                    }
                }
            });
            let [x, y, z] = lab.nominal_um;
            let size = glam::DVec3::new(f64::from(x), f64::from(y), f64::from(z)) / 1000.0;
            if size.cmpgt(self.lab.printer.bed().usable().size()).any() {
                ui.colored_label(ui.visuals().warn_fg_color, lang.t(
                    "The coupon exceeds the usable dimensions of the selected printer.",
                    "La probeta supera las dimensiones útiles de la impresora seleccionada.",
                ));
            }
            export = ui.button(lang.t("Export XYZ coupon STL…", "Exportar probeta XYZ en STL…")).clicked();
        });
        let nominal_um = lab.nominal_um;
        if export {
            self.export_dimensional_coupon(ui.ctx(), nominal_um);
            return;
        }

        let key = Key::new(
            &self.lab.printer,
            &self.lab.material,
            self.lab.material_profile.as_deref(),
            nominal_um,
        );
        let saved = key
            .as_ref()
            .and_then(|key| self.dimensional_measurements.result(key));
        let lab = &mut self.lab.dimensional;
        if key != lab.key {
            lab.key.clone_from(&key);
            lab.measurements = std::array::from_fn(|i| {
                saved
                    .and_then(|reading| reading.0[i])
                    .map_or_else(String::new, |value| {
                        format!("{:.3}", f64::from(value) / 1000.0)
                    })
            });
        }
        ui.add_space(8.0);
        let mut record = None;
        ui.group(|ui| {
            ui.heading(lang.t("Record measured dimensions", "Registrar dimensiones medidas"));
            ui.label(lang.t(
                "Measure the ends of each arm and the total Z height on the flat surfaces beside the marks.",
                "Mide entre los extremos de cada brazo y mide la altura total Z en las superficies planas junto a las marcas.",
            ));
            let Some(key) = key else {
                ui.weak(lang.t("Enter the material name to record measurements.", "Indica el material para registrar las mediciones."));
                return;
            };
            let axis_readings = lab.measurements.each_ref().map(|value| parse_measurement(value));
            let all_valid = axis_readings.iter().all(Option::is_some);
            let reading = Reading(axis_readings.map(Option::flatten));
            let deviations = reading.deviation_mm(&key);
            egui::Grid::new("xyz-readings").num_columns(4).spacing([16.0, 8.0]).striped(true).show(ui, |ui| {
                ui.strong(lang.t("Axis", "Eje"));
                ui.strong(lang.t("Nominal", "Nominal"));
                ui.strong(lang.t("Measured (mm)", "Medido (mm)"));
                ui.strong(lang.t("Deviation", "Desviación"));
                ui.end_row();
                for (i, axis) in AXES.into_iter().enumerate() {
                    let label = ui.label(axis);
                    ui.monospace(format!("{:.3} mm", f64::from(nominal_um[i]) / 1000.0));
                    ui.add(egui::TextEdit::singleline(&mut lab.measurements[i]).desired_width(100.0).char_limit(9))
                        .labelled_by(label.id);
                    if axis_readings[i].is_none() {
                        ui.colored_label(ui.visuals().error_fg_color, lang.t("Invalid", "Inválida"));
                    } else {
                        ui.label(RichText::new(deviations[i].map_or_else(|| "—".to_owned(), |value| format!("{value:+.3} mm"))).monospace());
                    }
                    ui.end_row();
                }
            });
            let valid = all_valid && reading.validate();
            let label = if saved.is_some() { lang.t("Update measurements", "Actualizar mediciones") }
                else { lang.t("Save measurements", "Guardar mediciones") };
            if ui.add_enabled(valid && saved != Some(reading), egui::Button::new(label)).clicked() {
                record = Some((key, reading));
            }
            if valid && saved == Some(reading) {
                ui.weak(lang.t("Measurements saved for this printer and material", "Mediciones guardadas para esta impresora y material"));
            }
            ui.weak(lang.t(
                "Deviation is the measured size minus the nominal size.",
                "La desviación es la medida real menos la nominal.",
            ));
        });
        if let Some((key, reading)) = record {
            match self.dimensional_measurements.record(key, reading) {
                Ok(()) => {
                    self.measurements_changed = true;
                    self.report(
                        lang.t(
                            "Dimensional measurements saved",
                            "Mediciones dimensionales guardadas",
                        ),
                        false,
                    );
                }
                Err(error) => self.report(error.to_string(), true),
            }
        }
    }

    fn export_dimensional_coupon(&mut self, ctx: &egui::Context, nominal_um: [u32; 3]) {
        let dimensions = nominal_um.map(|v| format!("{:.3}", f64::from(v) / 1000.0));
        let Some(path) = rfd::FileDialog::new()
            .add_filter("STL", &["stl"])
            .set_file_name(format!("TNTMesh-XYZ-{}mm.stl", dimensions.join("x")))
            .save_file()
        else {
            return;
        };
        self.start(ctx, Job::Calibration, move |cancel| {
            let mesh = dimensional::build(nominal_um)?;
            cancel.checkpoint()?;
            stl::write(&path, &mesh, true)?;
            Ok(Outcome::Exported(path))
        });
    }
}

fn parse_measurement(input: &str) -> Option<Option<u32>> {
    let input = input.trim();
    if input.is_empty() {
        return Some(None);
    }
    let normalized = input.replace(',', ".");
    let (whole, decimal) = normalized.split_once('.').unwrap_or((&normalized, ""));
    if whole.is_empty()
        || !whole.bytes().all(|c| c.is_ascii_digit())
        || !decimal.bytes().all(|c| c.is_ascii_digit())
        || decimal.len() > 3
    {
        return None;
    }
    let mm = normalized.parse::<f64>().ok()?;
    let um = (mm * 1000.0).round() as u32;
    (1..=MAX_MEASURED_UM).contains(&um).then_some(Some(um))
}

pub(crate) fn reading_summary(lang: Lang, key: &Key, reading: Reading) -> String {
    let dimensions = key
        .nominal_um()
        .map(|value| format!("{:.3}", f64::from(value) / 1000.0));
    let differences = AXES
        .into_iter()
        .zip(reading.deviation_mm(key))
        .filter_map(|(axis, deviation)| deviation.map(|value| format!("{axis} {value:+.3} mm")))
        .collect::<Vec<_>>();
    format!(
        "{} · {} {} mm · {}",
        key.printer_name(),
        lang.t("Nominal", "Nominal"),
        dimensions.join(" × "),
        differences.join(" · ")
    )
}

#[cfg(test)]
mod tests {
    use super::parse_measurement;

    #[test]
    fn caliper_inputs_accept_millimeters_with_decimal_point_or_comma() {
        assert_eq!(parse_measurement("10,025"), Some(Some(10_025)));
        assert_eq!(parse_measurement(" 20.6 "), Some(Some(20_600)));
        assert_eq!(parse_measurement(""), Some(None));
        for invalid in ["0", "201", "1.0001", "1,2.3", "2e1", "-2.1", "NaN"] {
            assert_eq!(parse_measurement(invalid), None, "{invalid}");
        }
    }
}
