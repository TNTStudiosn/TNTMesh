use std::mem::discriminant;

use eframe::egui::{self, RichText};
use tntmesh_core::primitive::{MAX_MM, Primitive};

use crate::{
    app::{App, Lang},
    tools::measure,
    work::{Job, Outcome},
};

impl App {
    pub(crate) fn primitive_controls(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let primitive = &mut self.primitive;
        let select_shape = ui.label(lang.t("Shape", "Forma"));
        egui::ComboBox::from_id_salt("solid-shape")
            .selected_text(shape_name(lang, *primitive))
            .height(420.0)
            .show_ui(ui, |ui| {
                for template in Primitive::TEMPLATES {
                    if ui
                        .selectable_label(
                            discriminant(&template) == discriminant(primitive),
                            shape_name(lang, template),
                        )
                        .clicked()
                    {
                        if discriminant(&template) != discriminant(primitive) {
                            *primitive = template;
                        }
                        ui.close();
                    }
                }
            })
            .response
            .labelled_by(select_shape.id);
        ui.add_space(8.0);
        let mut constraint = None;
        let diameter_label = lang.t("Diameter", "Diámetro");
        let height_label = lang.t("Height", "Altura");
        let size = match primitive {
            Primitive::Box { size } => Some((size, height_label)),
            Primitive::Plate { size } => Some((size, lang.t("Thickness", "Grosor"))),
            Primitive::RoundedBox { size, radius } => {
                dimension(
                    ui,
                    lang.t("Corner radius in XY", "Radio de esquina en XY"),
                    radius,
                );
                constraint = Some(lang.t(
                    "Use a corner radius smaller than half the width and depth.",
                    "Usa un radio menor que la mitad del ancho y de la profundidad.",
                ));
                Some((size, height_label))
            }
            Primitive::Sphere { diameter } => {
                dimension(ui, diameter_label, diameter);
                None
            }
            Primitive::Cylinder { diameter, height } | Primitive::Cone { diameter, height } => {
                dimension(ui, diameter_label, diameter);
                dimension(ui, height_label, height);
                None
            }
            Primitive::Prism {
                diameter,
                height,
                sides,
            }
            | Primitive::Pyramid {
                diameter,
                height,
                sides,
            } => {
                let label = ui.label(lang.t("Sides", "Lados"));
                ui.add(egui::DragValue::new(sides).range(3..=24))
                    .labelled_by(label.id);
                dimension(
                    ui,
                    lang.t("Circumscribed diameter", "Diámetro circunscrito"),
                    diameter,
                );
                dimension(ui, height_label, height);
                None
            }
            Primitive::Capsule { diameter, height } => {
                dimension(ui, diameter_label, diameter);
                dimension(ui, lang.t("Total height", "Altura total"), height);
                constraint = Some(lang.t(
                    "The capsule height must be at least its diameter.",
                    "La altura de la cápsula debe ser igual o mayor que su diámetro.",
                ));
                None
            }
            Primitive::Torus { outer, section } => {
                dimension(ui, lang.t("Outside diameter", "Diámetro exterior"), outer);
                dimension(
                    ui,
                    lang.t("Section diameter", "Diámetro de la sección"),
                    section,
                );
                constraint = Some(lang.t(
                    "Leave at least 0.1 mm between twice the section diameter and the outside diameter.",
                    "Deja al menos 0,1 mm entre el doble del diámetro de la sección y el diámetro exterior.",
                ));
                None
            }
            Primitive::Tube {
                outer,
                inner,
                height,
            }
            | Primitive::Ring {
                outer,
                inner,
                height,
            } => {
                dimension(ui, lang.t("Outside diameter", "Diámetro exterior"), outer);
                dimension(ui, lang.t("Inside diameter", "Diámetro interior"), inner);
                dimension(ui, height_label, height);
                if outer > inner {
                    ui.weak(format!(
                        "{} · {:.2} mm",
                        lang.t("Wall", "Pared"),
                        (*outer - *inner) * 0.5
                    ));
                }
                constraint = Some(lang.t(
                    "Leave at least 0.1 mm of wall thickness.",
                    "Deja al menos 0,1 mm de grosor de pared.",
                ));
                None
            }
        };
        if let Some((size, vertical_label)) = size {
            dimension(ui, lang.t("Width (X)", "Ancho (X)"), &mut size.x);
            dimension(ui, lang.t("Depth (Y)", "Profundidad (Y)"), &mut size.y);
            dimension(ui, vertical_label, &mut size.z);
        }
        ui.add_space(6.0);
        let shape = *primitive;
        let valid = shape.validate().is_ok();
        if !valid {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                constraint.unwrap_or(lang.t(
                    "Check the shape dimensions.",
                    "Revisa las dimensiones de la forma.",
                )),
            );
        }
        if ui
            .add_enabled(
                valid,
                egui::Button::new(RichText::new(lang.t("Add shape", "Añadir forma")).strong()),
            )
            .clicked()
        {
            let mut project = self.project.clone();
            let base = shape_name(lang, shape);
            self.start(ui.ctx(), Job::Primitive, move |cancel| {
                let mesh = shape.build()?;
                cancel.checkpoint()?;
                let used = |name: &str| project.objects.iter().any(|object| object.name == name);
                let mut name = base.to_owned();
                let mut index = 2;
                while used(&name) {
                    name = format!("{base} {index}");
                    index += 1;
                }
                let shape = project.add(name, mesh, true)?;
                Ok(Outcome::Edited(project, Some(shape), true))
            });
        }
    }
}

fn dimension(ui: &mut egui::Ui, label: &str, value: &mut f64) {
    measure(ui, label, value, 0.1..=MAX_MM);
}

fn shape_name(lang: Lang, primitive: Primitive) -> &'static str {
    match primitive {
        Primitive::Box { .. } => lang.t("Box", "Caja"),
        Primitive::Sphere { .. } => lang.t("Sphere", "Esfera"),
        Primitive::Cylinder { .. } => lang.t("Cylinder", "Cilindro"),
        Primitive::Cone { .. } => lang.t("Cone", "Cono"),
        Primitive::Torus { .. } => lang.t("Torus", "Toroide"),
        Primitive::Prism { .. } => lang.t("Prism", "Prisma"),
        Primitive::Pyramid { .. } => lang.t("Pyramid", "Pirámide"),
        Primitive::Capsule { .. } => lang.t("Capsule", "Cápsula"),
        Primitive::Tube { .. } => lang.t("Tube", "Tubo"),
        Primitive::Ring { .. } => lang.t("Ring", "Anillo"),
        Primitive::Plate { .. } => lang.t("Plate", "Placa"),
        Primitive::RoundedBox { .. } => lang.t("Rounded box", "Caja redondeada"),
    }
}
