use eframe::egui::{self, Color32, RichText};
use tntmesh_core::{
    Error, Project,
    boolean::{EMPTY_TARGET, INVALID_TARGET, INVALID_TOOL, NO_OVERLAP, Operation, Region},
};

use crate::{
    app::{App, Lang, Tool},
    work::{Job, Outcome},
};

#[derive(Default)]
pub struct BooleanDraft {
    operation: Operation,
    tool: Option<u64>,
    pub preview: Option<BooleanPreview>,
}

pub struct BooleanPreview {
    pub project: Project,
    pub pieces: Vec<(u64, Region)>,
    pub isolated: Option<u64>,
}

impl App {
    pub(crate) fn boolean_controls(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.heading(lang.t("Boolean operations", "Operaciones booleanas"));
        ui.add_space(6.0);
        let mut target = self.selected;
        let mut tool = self.boolean.tool.filter(|&id| {
            Some(id) != target && self.project.object(id).is_some_and(|object| object.visible)
        });
        model_choice(
            ui,
            &self.project,
            lang,
            lang.t("Target model", "Pieza objetivo"),
            &mut target,
            tool,
        );
        model_choice(
            ui,
            &self.project,
            lang,
            lang.t("Tool model", "Pieza herramienta"),
            &mut tool,
            target,
        );
        if target.is_some()
            && tool.is_some()
            && ui
                .small_button(lang.t("Swap models", "Intercambiar piezas"))
                .clicked()
        {
            std::mem::swap(&mut target, &mut tool);
        }
        if target != self.selected {
            self.select(target);
        }
        let mut operation = self.boolean.operation;
        let caption = ui.label(lang.t("Operation", "Operación"));
        egui::ComboBox::from_id_salt("boolean-operation")
            .selected_text(operation_name(lang, operation))
            .show_ui(ui, |ui| {
                for choice in Operation::ALL {
                    ui.selectable_value(&mut operation, choice, operation_name(lang, choice));
                }
            })
            .response
            .labelled_by(caption.id);
        if (tool, operation) != (self.boolean.tool, self.boolean.operation) {
            self.boolean.preview = None;
            self.boolean.tool = tool;
            self.boolean.operation = operation;
        }
        ui.label(operation_summary(lang, operation));
        ui.add_space(8.0);

        if let Some(preview) = &mut self.boolean.preview {
            ui.separator();
            ui.strong(lang.t("Preview results", "Resultados de vista previa"));
            let before = preview.isolated;
            for &(id, region) in &preview.pieces {
                let Some(part) = preview.project.object(id) else {
                    continue;
                };
                let [r, g, b] = region_tint(region);
                ui.horizontal_wrapped(|ui| {
                    let (swatch, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(11.0), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(swatch.center(), 4.0, Color32::from_rgb(r, g, b));
                    let isolated = preview.isolated == Some(id);
                    if ui
                        .selectable_label(isolated, region_name(lang, region))
                        .on_hover_text(
                            lang.t("Toggle isolated view", "Activar o desactivar vista aislada"),
                        )
                        .clicked()
                    {
                        preview.isolated = (!isolated).then_some(id);
                    }
                });
                let size = part.bounds().size();
                ui.monospace(format!("{:.2} × {:.2} × {:.2} mm", size.x, size.y, size.z));
            }
            if preview.isolated.is_some()
                && ui
                    .small_button(lang.t("Show all results", "Mostrar todos los resultados"))
                    .clicked()
            {
                preview.isolated = None;
            }
            let view_changed = before != preview.isolated;
            ui.add_space(6.0);
            let mut apply = false;
            let mut close = false;
            ui.horizontal_wrapped(|ui| {
                apply = ui
                    .button(RichText::new(lang.t("Apply operation", "Aplicar operación")).strong())
                    .clicked();
                close = ui
                    .button(lang.t("Close preview", "Cerrar vista previa"))
                    .clicked();
            });
            if apply && let Some(preview) = self.boolean.preview.take() {
                let selected = preview.pieces.first().map(|piece| piece.0);
                self.replace(preview.project, selected);
                self.boolean.tool = None;
                if before.is_some() {
                    self.fit();
                }
                self.report(
                    lang.t("Boolean operation applied", "Operación booleana aplicada"),
                    false,
                );
            } else if close {
                self.boolean.preview = None;
                if view_changed || before.is_some() {
                    self.fit();
                }
            } else if view_changed {
                self.fit();
            }
            return;
        }

        if ui
            .add_enabled(
                target.is_some() && tool.is_some(),
                egui::Button::new(lang.t("Preview operation", "Previsualizar operación")),
            )
            .clicked()
            && let (Some(target), Some(tool)) = (target, tool)
        {
            let mut project = self.project.clone();
            self.start(ui.ctx(), Job::Boolean, move |cancel| {
                let pieces = project.apply_boolean(
                    target,
                    tool,
                    operation,
                    |region| region_name(lang, region).to_owned(),
                    || cancel.checkpoint(),
                )?;
                Ok(Outcome::BooleanPreview(project, pieces))
            });
        }
        if self
            .project
            .objects
            .iter()
            .filter(|object| object.visible)
            .take(2)
            .count()
            < 2
        {
            ui.weak(lang.t(
                "Add a second visible model to combine solids.",
                "Añade una segunda pieza visible para combinar sólidos.",
            ));
        }
        if let Some(id) = self.selected
            && let Some(edit) = self
                .project
                .boolean_edits()
                .iter()
                .find(|edit| edit.results.contains(&id))
            && let (Some(base), Some(cutter)) = (
                self.project.object(edit.target),
                self.project.object(edit.tool),
            )
        {
            ui.separator();
            ui.strong(lang.t("Saved operation", "Operación guardada"));
            ui.label(operation_name(lang, edit.operation));
            ui.label(format!("{} · {}", lang.t("Target", "Objetivo"), base.name));
            ui.label(format!(
                "{} · {}",
                lang.t("Tool", "Herramienta"),
                cutter.name
            ));
        }
    }

    pub(crate) fn boolean_tint(&self, id: u64) -> Option<[u8; 3]> {
        if self.tool != Tool::Boolean {
            return None;
        }
        if let Some(preview) = &self.boolean.preview {
            return preview
                .pieces
                .iter()
                .find(|(piece, _)| *piece == id)
                .map(|&(_, region)| region_tint(region));
        }
        (self.boolean.tool == Some(id)).then_some(region_tint(Region::Tool))
    }
}

fn model_choice(
    ui: &mut egui::Ui,
    project: &Project,
    lang: Lang,
    caption: &str,
    value: &mut Option<u64>,
    exclude: Option<u64>,
) {
    let label = ui.label(caption);
    egui::ComboBox::from_id_salt(caption)
        .width(ui.available_width().max(120.0))
        .truncate()
        .selected_text(
            value
                .and_then(|id| project.object(id))
                .map_or(lang.t("Choose a model", "Selecciona una pieza"), |object| {
                    object.name.as_str()
                }),
        )
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, lang.t("None", "Ninguna"));
            for object in project
                .objects
                .iter()
                .filter(|object| object.visible && Some(object.id) != exclude)
            {
                ui.selectable_value(value, Some(object.id), &object.name);
            }
        })
        .response
        .labelled_by(label.id);
}

fn operation_name(lang: Lang, operation: Operation) -> &'static str {
    match operation {
        Operation::Union => lang.t("Union", "Unión"),
        Operation::Difference => lang.t("Difference", "Diferencia"),
        Operation::Intersection => lang.t("Intersection", "Intersección"),
        Operation::Divide => lang.t("Divide target", "Dividir objetivo"),
        Operation::Extract => lang.t("Extract shared region", "Extraer región común"),
    }
}

fn operation_summary(lang: Lang, operation: Operation) -> &'static str {
    match operation {
        Operation::Union => lang.t(
            "Combine both models as one piece.",
            "Combina ambos modelos en una pieza.",
        ),
        Operation::Difference => lang.t(
            "Remove the tool volume from the target.",
            "Sustrae de la pieza objetivo el volumen de la herramienta.",
        ),
        Operation::Intersection => lang.t(
            "Keep the shared volume as one piece.",
            "Conserva únicamente el volumen que comparten las piezas.",
        ),
        Operation::Divide => lang.t(
            "Split the target into the part inside the tool and the part outside.",
            "Divide el objetivo en una pieza dentro de la herramienta y otra fuera.",
        ),
        Operation::Extract => lang.t(
            "Separate the shared volume and keep the remaining parts of both models.",
            "Separa el volumen común y conserva las partes restantes de ambos modelos.",
        ),
    }
}

fn region_name(lang: Lang, region: Region) -> &'static str {
    match region {
        Region::Merged => lang.t("Combined solid", "Sólido combinado"),
        Region::Target => lang.t("Target exterior", "Exterior del objetivo"),
        Region::Shared => lang.t("Shared volume", "Volumen común"),
        Region::Tool => lang.t("Tool exterior", "Exterior de la herramienta"),
    }
}

fn region_tint(region: Region) -> [u8; 3] {
    match region {
        Region::Merged | Region::Target => [239, 162, 109],
        Region::Shared => [170, 144, 227],
        Region::Tool => [91, 199, 215],
    }
}

pub(crate) fn boolean_message(lang: Lang, error: &Error) -> Option<&'static str> {
    match error {
        Error::Invalid(NO_OVERLAP) => {
            Some(lang.t(NO_OVERLAP, "Las piezas seleccionadas no comparten volumen."))
        }
        Error::Invalid(EMPTY_TARGET) => Some(lang.t(
            EMPTY_TARGET,
            "La herramienta cubre por completo la pieza objetivo.",
        )),
        Error::Invalid(INVALID_TARGET) => Some(lang.t(
            INVALID_TARGET,
            "La pieza objetivo debe ser un sólido cerrado.",
        )),
        Error::Invalid(INVALID_TOOL) => Some(lang.t(
            INVALID_TOOL,
            "La pieza herramienta debe ser un sólido cerrado.",
        )),
        _ => None,
    }
}
