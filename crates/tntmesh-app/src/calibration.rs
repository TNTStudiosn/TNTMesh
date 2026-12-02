use std::sync::Arc;

use eframe::egui::{self, RichText};
use tntmesh_core::{
    Connector, Printer,
    calibration::{Fit, Key, Range, build},
    material::MaterialProfile,
    stl,
};

use crate::{
    app::{App, Lang},
    dimensional::DimensionalLab,
    tools::measure,
    work::{Job, Outcome},
};

#[derive(Default)]
pub struct Lab {
    pub printer: Printer,
    pub material: String,
    pub material_profile: Option<Arc<MaterialProfile>>,
    pub dimensional: DimensionalLab,
    dimensional_tab: bool,
    connector: Connector,
    range: Range,
    sample: Option<u16>,
    fit: Option<Fit>,
    result_key: Option<Key>,
}

impl App {
    pub fn calibration_lab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.set_max_width(650.);
        ui.heading(
            RichText::new(lang.t("Calibration Lab", "Laboratorio de calibración"))
                .size(26.)
                .strong(),
        );
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut self.lab.dimensional_tab,
                false,
                lang.t("Connector fit", "Ajuste de conectores"),
            );
            ui.selectable_value(
                &mut self.lab.dimensional_tab,
                true,
                lang.t("Dimensional accuracy", "Precisión dimensional"),
            );
        });
        ui.add_space(16.);
        ui.group(|ui| {
            ui.heading(lang.t("Printer and material", "Impresora y material"));
            ui.horizontal_wrapped(|ui| {
                let lab = &mut self.lab;
                egui::ComboBox::from_id_salt("calibration-printer")
                    .selected_text(lab.printer.name())
                    .show_ui(ui, |ui| {
                        for printer in self.printers.choices() {
                            let name = printer.name().to_owned();
                            ui.selectable_value(&mut lab.printer, printer, name);
                        }
                    });
                ui.label(lang.t("Material", "Material"));
                if lab
                    .material_profile
                    .as_ref()
                    .is_some_and(|profile| profile.family.technology() != lab.printer.technology())
                {
                    lab.material_profile = None;
                    lab.material.clear();
                }
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut lab.material)
                            .char_limit(80)
                            .desired_width(210.)
                            .hint_text(lang.t("e.g. Standard resin", "Ej. Resina estándar")),
                    )
                    .changed()
                {
                    lab.material_profile = None;
                }
                if self
                    .materials
                    .compatible(lab.printer.technology())
                    .next()
                    .is_some()
                {
                    ui.menu_button(lang.t("Saved materials", "Materiales guardados"), |ui| {
                        for profile in self.materials.compatible(lab.printer.technology()) {
                            if ui.button(&profile.name).clicked() {
                                lab.material.clone_from(&profile.name);
                                lab.material_profile = Some(profile.clone());
                                ui.close();
                            }
                        }
                    });
                }
                if !lab.printer.material_names().is_empty() {
                    ui.menu_button(
                        lang.t("Use profile material", "Usar material del perfil"),
                        |ui| {
                            for material in lab.printer.material_names() {
                                if ui.button(material).clicked() {
                                    lab.material.clone_from(material);
                                    lab.material_profile = None;
                                    ui.close();
                                }
                            }
                        },
                    );
                }
            });
        });
        ui.add_space(8.);
        if self.lab.dimensional_tab {
            self.dimensional_lab(ui);
            return;
        }

        ui.label(lang.t(
            "Print a reference pin and labeled sockets. Test the fit by hand, then record each result.",
            "Imprime una espiga de referencia y cavidades etiquetadas. Prueba el ajuste a mano y registra cada resultado.",
        ));
        ui.group(|ui| {
            ui.heading(lang.t("Sample geometry", "Geometría de la muestra"));
            let spec = &mut self.lab.connector;
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut spec.hexagonal, false, lang.t("Round", "Circular"));
                ui.selectable_value(&mut spec.hexagonal, true, lang.t("Hexagonal", "Hexagonal"));
            });
            let width = if spec.hexagonal {
                lang.t("Across flats", "Entre caras")
            } else {
                lang.t("Pin diameter", "Diámetro de espiga")
            };
            ui.horizontal_wrapped(|ui| {
                measure(ui, width, &mut spec.diameter, 0.5..=100.0);
                measure(
                    ui,
                    lang.t("Pin length", "Largo de espiga"),
                    &mut spec.length,
                    0.5..=100.0,
                );
                measure(
                    ui,
                    lang.t("Axial clearance", "Holgura axial"),
                    &mut spec.axial_clearance,
                    0.0..=10.0,
                );
            });
            ui.label(lang.t("Clearance per side", "Holgura por lado"));
            let range = &mut self.lab.range;
            ui.horizontal_wrapped(|ui| {
                hundredths(ui, lang.t("Start", "Inicio"), &mut range.start, 0.0);
                hundredths(ui, lang.t("End", "Fin"), &mut range.end, 0.0);
                hundredths(ui, lang.t("Increment", "Incremento"), &mut range.step, 0.01);
            });
            ui.weak(lang.t(
                "Keep the reference pin and sockets upright in the slicer.",
                "Mantén la espiga de referencia y las cavidades en vertical en el slicer.",
            ));
        });
        ui.add_space(8.);
        let samples = self.lab.range.samples();
        let key = Key::vertical(&self.lab.printer, &self.lab.material, self.lab.connector)
            .and_then(|key| key.with_material_profile(self.lab.material_profile.as_deref()));
        if self.lab.result_key != key {
            self.lab.result_key = key.clone();
            self.lab.sample = None;
            self.lab.fit = None;
        }
        ui.group(|ui| {
            ui.heading(lang.t("Print the samples", "Imprime las muestras"));
            match &samples {
                Ok(values) => {
                    ui.label(format!(
                        "{} {}",
                        values.len(),
                        lang.t(
                            "labeled sockets and one reference pin",
                            "cavidades etiquetadas y una espiga de referencia"
                        )
                    ));
                    if ui
                        .button(lang.t("Export calibration STLs…", "Exportar STL de calibración…"))
                        .clicked()
                    {
                        self.export_calibration(ui.ctx());
                    }
                }
                Err(error) => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("{} · {error}", lang.t("Invalid range", "Rango inválido")),
                    );
                }
            }
        });
        ui.add_space(8.);
        ui.group(|ui| {
            ui.heading(lang.t("Record a test", "Registra una prueba"));
            let (Ok(samples), Some(key)) = (samples, key) else {
                ui.weak(lang.t(
                    "Enter the material name and a valid sample range.",
                    "Indica el material y un rango de muestras válido.",
                ));
                return;
            };
            let previous = self.lab.sample;
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("calibration-sample")
                    .selected_text(self.lab.sample.map_or_else(
                        || {
                            lang.t("Select a sample", "Selecciona una muestra")
                                .to_owned()
                        },
                        label,
                    ))
                    .show_ui(ui, |ui| {
                        for &sample in &samples {
                            let text = match self.measurements.result(&key, sample) {
                                Some(fit) => format!("{} · {}", label(sample), fit_name(lang, fit)),
                                None => label(sample),
                            };
                            ui.selectable_value(&mut self.lab.sample, Some(sample), text);
                        }
                    });
                if self.lab.sample != previous
                    || self
                        .lab
                        .sample
                        .is_some_and(|sample| !samples.contains(&sample))
                {
                    self.lab.fit = self
                        .lab
                        .sample
                        .and_then(|sample| self.measurements.result(&key, sample));
                    self.lab.sample = self.lab.sample.filter(|sample| samples.contains(sample));
                }
                egui::ComboBox::from_id_salt("calibration-fit")
                    .selected_text(
                        self.lab
                            .fit
                            .map_or(lang.t("Select fit", "Selecciona el ajuste"), |fit| {
                                fit_name(lang, fit)
                            }),
                    )
                    .show_ui(ui, |ui| {
                        for fit in Fit::ALL {
                            ui.selectable_value(&mut self.lab.fit, Some(fit), fit_name(lang, fit));
                        }
                    });
            });
            if let (Some(sample), Some(fit)) = (self.lab.sample, self.lab.fit)
                && ui
                    .button(lang.t("Save measurement", "Guardar medición"))
                    .clicked()
            {
                match self.measurements.record(key.clone(), sample, fit) {
                    Ok(()) => {
                        self.measurements_changed = true;
                        self.report(lang.t("Measurement saved", "Medición guardada"), false);
                    }
                    Err(error) => self.report(error.to_string(), true),
                }
            }
            if let Some(clearance) = self.measurements.clearance(&key) {
                ui.label(format!(
                    "{} · {clearance:.2} mm",
                    lang.t("Measured clearance per side", "Holgura medida por lado")
                ));
                if ui
                    .button(lang.t(
                        "Use printer and material in project",
                        "Usar impresora y material en el proyecto",
                    ))
                    .clicked()
                {
                    let mut project = self.project.clone();
                    project.printer = self.lab.printer.clone();
                    project
                        .material_profile
                        .clone_from(&self.lab.material_profile);
                    project.material = if project.material_profile.is_some() {
                        String::new()
                    } else {
                        self.lab.material.trim().to_owned()
                    };
                    if project.printer != self.project.printer
                        || project.material != self.project.material
                        || project.material_profile != self.project.material_profile
                    {
                        self.replace(project, self.selected);
                    }
                    self.report(
                        lang.t(
                            "Project material selected",
                            "Material seleccionado en el proyecto",
                        ),
                        false,
                    );
                }
            }
        });
    }

    fn export_calibration(&mut self, ctx: &egui::Context) {
        let Some(parent) = rfd::FileDialog::new()
            .set_title(self.t(
                "Choose a folder for calibration samples",
                "Elige una carpeta para las muestras de calibración",
            ))
            .pick_folder()
        else {
            return;
        };
        let spec = self.lab.connector;
        let range = self.lab.range;
        self.start(ctx, Job::Calibration, move |_| {
            let kit = build(spec, range)?;
            let dir = tempfile::Builder::new()
                .prefix("TNTMesh-Calibration-")
                .tempdir_in(parent)?;
            stl::write(&dir.path().join("Reference-pin.stl"), &kit.pin, false)?;
            for (clearance, mesh) in kit.sockets {
                stl::write(
                    &dir.path()
                        .join(format!("Socket-{:.2}mm.stl", f64::from(clearance) * 0.01)),
                    &mesh,
                    false,
                )?;
            }
            Ok(Outcome::Exported(dir.keep()))
        });
    }
}

fn hundredths(ui: &mut egui::Ui, text: &str, value: &mut u16, minimum: f64) {
    let mut millimeters = f64::from(*value) * 0.01;
    if measure(ui, text, &mut millimeters, minimum..=5.0) {
        *value = (millimeters * 100.0).round() as u16;
    }
}

fn label(sample: u16) -> String {
    format!("{:.2} mm", f64::from(sample) * 0.01)
}

pub(crate) fn fit_name(lang: Lang, fit: Fit) -> &'static str {
    match fit {
        Fit::NoEntry => lang.t("Does not enter", "No entra"),
        Fit::Partial => lang.t("Enters partly", "Entra parcialmente"),
        Fit::Tight => lang.t("Too tight", "Demasiado ajustado"),
        Fit::Correct => lang.t("Correct fit", "Ajuste correcto"),
        Fit::SlightlyLoose => lang.t("Slightly loose", "Ligeramente suelto"),
        Fit::Loose => lang.t("Too loose", "Demasiado suelto"),
    }
}
