use std::path::{Path, PathBuf};

use eframe::egui;
use tntmesh_core::decoration::{
    DEFAULT_FONT, Placement, Stencil, SurfaceMode, read_font, read_svg,
};

use crate::{
    app::App,
    render::Hit,
    tools::measure,
    work::{Job, Outcome},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Source {
    #[default]
    Text,
    Svg,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Use {
    #[default]
    Separate,
    Raised,
    Engraved,
    Inlay,
}

pub struct Design {
    source: Source,
    text: String,
    font: Option<PathBuf>,
    svg: Option<PathBuf>,
    text_size: f64,
    svg_width: f64,
    depth: f64,
    usage: Use,
    clearance: f64,
    pub anchor: Option<Hit>,
}

impl Default for Design {
    fn default() -> Self {
        Self {
            source: Source::Text,
            text: String::new(),
            font: None,
            svg: None,
            text_size: 16.0,
            svg_width: 35.0,
            depth: 2.0,
            usage: Use::Separate,
            clearance: 0.2,
            anchor: None,
        }
    }
}

impl Design {
    pub fn uses_surface(&self) -> bool {
        self.usage != Use::Separate
    }
}

enum Input {
    Text {
        value: String,
        font: Option<PathBuf>,
        size: f64,
    },
    Svg {
        path: PathBuf,
        width: f64,
    },
}

impl Input {
    fn generate(self) -> tntmesh_core::Result<(String, Stencil)> {
        match self {
            Self::Text { value, font, size } => {
                let name = value
                    .split_whitespace()
                    .take(8)
                    .collect::<Vec<_>>()
                    .join(" ");
                let font = font.as_deref().map(read_font).transpose()?;
                let stencil = Stencil::text(&value, font.as_deref().unwrap_or(DEFAULT_FONT), size)?;
                Ok((name, stencil))
            }
            Self::Svg { path, width } => {
                let name = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or("SVG")
                    .to_owned();
                Ok((name, read_svg(&path, width)?))
            }
        }
    }
}

impl App {
    pub fn decoration_controls(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let design = &mut self.design;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut design.source, Source::Text, lang.t("Text", "Texto"));
            ui.selectable_value(&mut design.source, Source::Svg, "SVG");
        });
        let ready = match design.source {
            Source::Text => {
                ui.label(lang.t("Text", "Texto"));
                ui.add(
                    egui::TextEdit::multiline(&mut design.text)
                        .char_limit(256)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text(lang.t(
                            "Enter the text to print",
                            "Escribe el texto que quieres imprimir",
                        )),
                );
                ui.label(file_name(design.font.as_deref()).unwrap_or("Ubuntu Light"));
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(lang.t("Choose font…", "Elegir fuente…"))
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("OpenType / TrueType", &["otf", "ttf"])
                            .pick_file()
                    {
                        design.font = Some(path);
                    }
                    if design.font.is_some()
                        && ui
                            .button(lang.t("Reset font", "Restablecer fuente"))
                            .clicked()
                    {
                        design.font = None;
                    }
                });
                measure(
                    ui,
                    lang.t("Font size", "Tamaño de fuente"),
                    &mut design.text_size,
                    0.5..=500.0,
                );
                !design.text.trim().is_empty()
            }
            Source::Svg => {
                if ui.button(lang.t("Choose SVG…", "Elegir SVG…")).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("SVG", &["svg"])
                        .pick_file()
                {
                    design.svg = Some(path);
                }
                if let Some(name) = file_name(design.svg.as_deref()) {
                    ui.label(name);
                }
                measure(
                    ui,
                    lang.t("Width", "Ancho"),
                    &mut design.svg_width,
                    0.5..=500.0,
                );
                design.svg.is_some()
            }
        };
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut design.usage,
                Use::Separate,
                lang.t("Separate", "Independiente"),
            );
            ui.selectable_value(&mut design.usage, Use::Raised, lang.t("Raised", "Relieve"));
            ui.selectable_value(
                &mut design.usage,
                Use::Engraved,
                lang.t("Engraved", "Grabado"),
            );
            ui.selectable_value(
                &mut design.usage,
                Use::Inlay,
                lang.t("Inlay", "Incrustación"),
            );
        });
        let surface = design.uses_surface();
        measure(
            ui,
            if surface {
                lang.t("Depth", "Profundidad")
            } else {
                lang.t("Extrusion depth", "Profundidad de extrusión")
            },
            &mut design.depth,
            0.1..=if surface { 12.0 } else { 100.0 },
        );
        if design.usage == Use::Inlay {
            measure(
                ui,
                lang.t("Clearance per side", "Holgura por lado"),
                &mut design.clearance,
                0.0..=2.0,
            );
        }
        if surface {
            let label = if self.explode != 0.0 {
                lang.t(
                    "Switch to assembled view to place a design.",
                    "Vuelve a la vista ensamblada para colocar el diseño.",
                )
            } else if design.anchor.is_some() {
                lang.t("Surface selected", "Superficie seleccionada")
            } else {
                lang.t(
                    "Click the target surface in the viewport.",
                    "Haz clic en la superficie de destino en el visor.",
                )
            };
            ui.weak(label);
        }
        if ui
            .add_enabled(
                ready && (!surface || design.anchor.is_some() && self.explode == 0.0),
                egui::Button::new(if surface {
                    lang.t("Apply to surface", "Aplicar a superficie")
                } else {
                    lang.t("Create separate piece", "Crear pieza independiente")
                }),
            )
            .clicked()
        {
            self.create_design(ui.ctx());
        }
    }

    fn create_design(&mut self, ctx: &egui::Context) {
        let design = &self.design;
        let mut project = self.project.clone();
        let depth = design.depth;
        let input = match design.source {
            Source::Text => Input::Text {
                value: design.text.clone(),
                font: design.font.clone(),
                size: design.text_size,
            },
            Source::Svg => {
                let Some(path) = design.svg.clone() else {
                    return;
                };
                Input::Svg {
                    path,
                    width: design.svg_width,
                }
            }
        };
        let mode = match design.usage {
            Use::Separate => None,
            Use::Raised => Some(SurfaceMode::Raised),
            Use::Engraved => Some(SurfaceMode::Engraved),
            Use::Inlay => Some(SurfaceMode::Inlay {
                clearance: design.clearance,
            }),
        };
        let anchor = design.anchor;
        self.start(ctx, Job::Decoration, move |cancel| {
            let (name, stencil) = input.generate()?;
            cancel.checkpoint()?;
            let id = if let Some(mode) = mode {
                let hit = anchor.ok_or(tntmesh_core::Error::Invalid(
                    "Choose a surface for the design",
                ))?;
                let placement = Placement::new(hit.point, hit.normal, hit.right)?;
                project.decorate_surface(hit.id, &stencil, placement, mode, depth, &name)?
            } else {
                project.add(name, stencil.extrude(depth)?, true)?
            };
            Ok(Outcome::Edited(project, Some(id), mode.is_none()))
        });
    }
}

fn file_name(path: Option<&Path>) -> Option<&str> {
    path?.file_name()?.to_str()
}
