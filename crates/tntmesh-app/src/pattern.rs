use eframe::egui::{self, RichText};
use glam::DVec3;
use tntmesh_core::{
    Bounds, Error,
    pattern::{
        Axis, INVALID_COUNT, INVALID_PIVOT, INVALID_STEP, INVALID_SWEEP, MAX_COPIES, Pattern,
        STEP_LIMIT_MM,
    },
};

use crate::{
    app::{App, Lang},
    tools::vector_inputs,
    work::{Job, Outcome},
};

pub struct PatternDraft {
    source: Option<u64>,
    circular: bool,
    copies: u16,
    step: DVec3,
    pivot: DVec3,
    axis: Axis,
    sweep: f64,
    rotate: bool,
}

impl Default for PatternDraft {
    fn default() -> Self {
        Self {
            source: None,
            circular: false,
            copies: 3,
            step: DVec3::ZERO,
            pivot: DVec3::ZERO,
            axis: Axis::Z,
            sweep: 360.0,
            rotate: true,
        }
    }
}

impl App {
    pub(crate) fn pattern_controls(&mut self, ui: &mut egui::Ui, source: u64) {
        let Some(bounds) = self.selected_bounds else {
            return;
        };
        let lang = self.lang;
        let duplicate_step = DVec3::X * (bounds.size().x + 3.0).min(STEP_LIMIT_MM);
        if ui
            .button(lang.t("Duplicate", "Duplicar"))
            .on_hover_text(lang.t(
                "Place a copy to the right of this model",
                "Coloca una copia a la derecha de la pieza",
            ))
            .clicked()
        {
            self.create_pattern(
                ui.ctx(),
                source,
                Pattern::Linear {
                    copies: 1,
                    step_mm: duplicate_step,
                },
                true,
            );
        }
        if self.pattern.source != Some(source) {
            self.pattern.source = Some(source);
            self.pattern.step = duplicate_step;
            self.pattern.pivot = default_pivot(bounds, self.pattern.axis);
        }

        let mut pattern = None;
        ui.collapsing(lang.t("Pattern", "Patrón"), |ui| {
            let draft = &mut self.pattern;
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut draft.circular, false, lang.t("Linear", "Lineal"));
                ui.selectable_value(&mut draft.circular, true, lang.t("Circular", "Circular"));
            });
            ui.horizontal_wrapped(|ui| {
                let label = ui.label(lang.t("New copies", "Copias nuevas"));
                ui.add(egui::DragValue::new(&mut draft.copies).range(1..=MAX_COPIES))
                    .labelled_by(label.id);
            });
            if draft.circular {
                ui.horizontal_wrapped(|ui| {
                    ui.label(lang.t("Axis", "Eje"));
                    let previous = draft.axis;
                    for (axis, label) in Axis::ALL.into_iter().zip(["X", "Y", "Z"]) {
                        ui.selectable_value(&mut draft.axis, axis, label);
                    }
                    if previous != draft.axis
                        && draft
                            .axis
                            .direction()
                            .cross(bounds.center() - draft.pivot)
                            .length()
                            < 0.001
                    {
                        draft.pivot = default_pivot(bounds, draft.axis);
                    }
                });
                ui.label(lang.t("Pivot (mm)", "Centro de giro (mm)"));
                vector_inputs(ui, &mut draft.pivot, 0.5, -1_000_000.0..=1_000_000.0);
                ui.horizontal_wrapped(|ui| {
                    let label = ui.label(lang.t("Sweep", "Ángulo total"));
                    ui.add(
                        egui::DragValue::new(&mut draft.sweep)
                            .range(-360.0..=360.0)
                            .suffix("°")
                            .speed(0.5),
                    )
                    .labelled_by(label.id);
                });
                ui.checkbox(
                    &mut draft.rotate,
                    lang.t("Rotate each copy", "Girar cada copia"),
                );
            } else {
                ui.label(lang.t("Step between copies (mm)", "Paso entre copias (mm)"));
                vector_inputs(ui, &mut draft.step, 0.5, -STEP_LIMIT_MM..=STEP_LIMIT_MM);
            }
            if ui
                .button(RichText::new(lang.t("Create pattern", "Crear patrón")).strong())
                .clicked()
            {
                pattern = Some(if draft.circular {
                    Pattern::Circular {
                        copies: draft.copies,
                        pivot_mm: draft.pivot,
                        axis: draft.axis,
                        sweep_deg: draft.sweep,
                        rotate: draft.rotate,
                    }
                } else {
                    Pattern::Linear {
                        copies: draft.copies,
                        step_mm: draft.step,
                    }
                });
            }
        });
        if let Some(pattern) = pattern {
            self.create_pattern(ui.ctx(), source, pattern, false);
        }
    }

    fn create_pattern(
        &mut self,
        ctx: &egui::Context,
        source: u64,
        pattern: Pattern,
        select_copy: bool,
    ) {
        let mut project = self.project.clone();
        let name = self.t("Copy", "Copia");
        self.start(ctx, Job::Pattern, move |cancel| {
            let copies = project.apply_pattern(source, pattern, name, || cancel.checkpoint())?;
            let selection = if select_copy {
                copies.first().copied()
            } else {
                Some(source)
            };
            Ok(Outcome::Edited(project, selection, true))
        });
    }
}

fn default_pivot(bounds: Bounds, axis: Axis) -> DVec3 {
    let radial = if axis == Axis::X { DVec3::Y } else { DVec3::X };
    bounds.center() - radial * (bounds.size().max_element() + 4.0)
}

pub(crate) fn pattern_message(lang: Lang, error: &Error) -> Option<&'static str> {
    match error {
        Error::Invalid(INVALID_COUNT) => Some(lang.t(INVALID_COUNT, "Elige entre 1 y 128 copias.")),
        Error::Invalid(INVALID_STEP) => Some(lang.t(
            INVALID_STEP,
            "Indica un paso distinto de cero dentro del intervalo permitido.",
        )),
        Error::Invalid(INVALID_SWEEP) => Some(lang.t(
            INVALID_SWEEP,
            "Indica un ángulo de 0,1° a 360° en cualquier sentido.",
        )),
        Error::Invalid(INVALID_PIVOT) => Some(lang.t(
            INVALID_PIVOT,
            "Separa el centro de giro del centro de la pieza.",
        )),
        _ => None,
    }
}
