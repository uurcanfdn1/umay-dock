use super::editor::Tool;
use eframe_029::egui::{self, Color32, Pos2, Rect, Stroke, Ui, Vec2, WidgetInfo, WidgetType};

#[derive(Clone, Copy)]
pub enum Glyph {
    Tool(Tool),
    Undo,
    Redo,
    Reselect,
    Copy,
    Save,
    Settings,
    Close,
}

pub fn icon_button(ui: &mut Ui, glyph: Glyph, label: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), egui::Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let tint = Color32::from_rgb(119, 232, 211);
    let fill = if selected {
        Color32::from_rgb(26, 70, 67)
    } else if response.hovered() {
        Color32::from_rgb(52, 61, 73)
    } else {
        Color32::from_rgb(37, 45, 56)
    };
    let outline = if response.has_focus() || selected {
        tint
    } else {
        Color32::from_rgb(68, 78, 91)
    };
    let ink = if !ui.is_enabled() {
        Color32::from_gray(111)
    } else if selected {
        tint
    } else {
        Color32::from_rgb(233, 241, 247)
    };
    let painter = ui.painter();
    painter.rect(rect, 7.0, fill, Stroke::new(1.0_f32, outline));
    let center = rect.center();
    let pt = |x, y| center + Vec2::new(x, y);
    let stroke = Stroke::new(1.55_f32, ink);
    let line = |a, b| painter.line_segment([a, b], stroke);
    let path = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().map(|&(x, y)| pt(x, y)).collect(),
            stroke,
        ));
    };
    let square = |width, height| Rect::from_center_size(center, Vec2::new(width, height));
    match glyph {
        Glyph::Tool(Tool::Pen) => {
            path(&[
                (-6.0, 6.0),
                (-4.0, 0.0),
                (3.0, -7.0),
                (7.0, -3.0),
                (0.0, 4.0),
                (-6.0, 6.0),
            ]);
            line(pt(0.0, -4.0), pt(4.0, 0.0));
        }
        Glyph::Tool(Tool::Arrow) => path(&[
            (-6.0, 5.0),
            (6.0, -5.0),
            (0.0, -5.0),
            (6.0, -5.0),
            (6.0, 1.0),
        ]),
        Glyph::Tool(Tool::Line) => {
            line(pt(-6.0, 6.0), pt(6.0, -6.0));
        }
        Glyph::Tool(Tool::Rect) => {
            painter.rect_stroke(square(13.0, 11.0), 1.0, stroke);
        }
        Glyph::Tool(Tool::Ellipse) => {
            painter.circle_stroke(center, 6.5, stroke);
        }
        Glyph::Tool(Tool::Text) => {
            line(pt(-6.0, -5.0), pt(6.0, -5.0));
            line(pt(0.0, -5.0), pt(0.0, 6.0));
            line(pt(-3.0, 6.0), pt(3.0, 6.0));
        }
        Glyph::Tool(Tool::Highlight) => {
            path(&[
                (-6.0, 4.0),
                (-1.0, -1.0),
                (2.0, 2.0),
                (-3.0, 7.0),
                (-6.0, 4.0),
            ]);
            path(&[(-1.0, -1.0), (4.0, -6.0), (7.0, -3.0), (2.0, 2.0)]);
        }
        Glyph::Tool(Tool::Pixelate) => {
            for y in [-4.0, 1.0, 6.0] {
                for x in [-5.0, 0.0, 5.0] {
                    painter.rect_filled(
                        Rect::from_center_size(pt(x, y - 1.0), Vec2::splat(2.8)),
                        0.5,
                        ink,
                    );
                }
            }
        }
        Glyph::Tool(Tool::Number) => {
            painter.circle_stroke(center, 7.0, stroke);
            path(&[(-2.0, -1.0), (0.0, -3.0), (0.0, 3.0)]);
        }
        Glyph::Tool(Tool::Eraser) => {
            path(&[
                (-7.0, 2.0),
                (1.0, -6.0),
                (6.0, -1.0),
                (-1.0, 6.0),
                (-3.0, 6.0),
                (-7.0, 2.0),
            ]);
            line(pt(-3.0, -2.0), pt(2.0, 3.0));
            line(pt(-3.0, 6.0), pt(7.0, 6.0));
        }
        Glyph::Tool(Tool::Picker) => {
            path(&[
                (-6.0, 6.0),
                (-5.0, 2.0),
                (3.0, -6.0),
                (6.0, -3.0),
                (-2.0, 5.0),
                (-6.0, 6.0),
            ]);
            line(pt(-2.0, -2.0), pt(2.0, 2.0));
        }
        Glyph::Undo | Glyph::Redo => {
            let dir = if matches!(glyph, Glyph::Undo) {
                1.0
            } else {
                -1.0
            };
            path(&[
                (6.0 * dir, 5.0),
                (6.0 * dir, 1.0),
                (3.0 * dir, -2.0),
                (-6.0 * dir, -2.0),
            ]);
            path(&[(-2.0 * dir, -6.0), (-6.0 * dir, -2.0), (-2.0 * dir, 2.0)]);
        }
        Glyph::Reselect => {
            path(&[(-7.0, -2.0), (-7.0, -7.0), (-2.0, -7.0)]);
            path(&[(2.0, -7.0), (7.0, -7.0), (7.0, -2.0)]);
            path(&[(-7.0, 2.0), (-7.0, 7.0), (-2.0, 7.0)]);
            path(&[(2.0, 7.0), (7.0, 7.0), (7.0, 2.0)]);
            line(pt(-2.0, 0.0), pt(2.0, 0.0));
            line(pt(0.0, -2.0), pt(0.0, 2.0));
        }
        Glyph::Copy => {
            painter.rect_stroke(
                Rect::from_min_max(pt(-2.0, -2.0), pt(7.0, 7.0)),
                1.0,
                stroke,
            );
            path(&[
                (-4.0, 3.0),
                (-7.0, 3.0),
                (-7.0, -7.0),
                (3.0, -7.0),
                (3.0, -4.0),
            ]);
        }
        Glyph::Save => {
            path(&[(-6.0, 2.0), (-6.0, 6.0), (6.0, 6.0), (6.0, 2.0)]);
            line(pt(0.0, -6.0), pt(0.0, 2.0));
            path(&[(-3.0, -1.0), (0.0, 2.0), (3.0, -1.0)]);
        }
        Glyph::Settings => {
            painter.circle_stroke(center, 5.0, stroke);
            painter.circle_filled(center, 1.65, ink);
            for index in 0..8 {
                let angle = std::f32::consts::TAU * index as f32 / 8.0;
                let dir = Vec2::angled(angle);
                line(center + dir * 5.0, center + dir * 7.8);
            }
        }
        Glyph::Close => {
            line(pt(-5.0, -5.0), pt(5.0, 5.0));
            line(pt(-5.0, 5.0), pt(5.0, -5.0));
        }
    }
    response.on_hover_text(label)
}

pub fn tools(ui: &mut Ui, editor: &mut super::editor::Editor, monitor: Rect) {
    ui.spacing_mut().item_spacing.x = 4.0;
    for (tool, label) in [
        (Tool::Pen, "Kalem"),
        (Tool::Arrow, "Ok"),
        (Tool::Line, "Çizgi"),
        (Tool::Rect, "Dikdörtgen"),
        (Tool::Ellipse, "Elips"),
        (Tool::Text, "Metin"),
        (Tool::Highlight, "Fosforlu kalem"),
        (Tool::Pixelate, "Mozaik"),
        (Tool::Number, "Numaralandır"),
        (Tool::Eraser, "Silgi · Basılı tutup çizimin üzerinden geç"),
        (Tool::Picker, "Renk seçici"),
    ] {
        if icon_button(ui, Glyph::Tool(tool), label, editor.tool == tool).clicked() {
            editor.commit_text(ui.ctx());
            editor.tool = tool;
        }
    }
    ui.separator();
    color_swatch(ui, &mut editor.color, monitor);
    ui.add(
        egui::DragValue::new(&mut editor.width)
            .range(1..=30)
            .suffix(" px"),
    )
    .on_hover_text("Çizgi kalınlığı, metin boyutu ve mozaik yoğunluğu");
    ui.separator();
    if ui
        .add_enabled_ui(editor.can_undo(), |ui| {
            icon_button(ui, Glyph::Undo, "Geri Al · Ctrl+Z", false)
        })
        .inner
        .clicked()
    {
        editor.undo();
    }
    if ui
        .add_enabled_ui(editor.can_redo(), |ui| {
            icon_button(ui, Glyph::Redo, "Yinele · Ctrl+Y", false)
        })
        .inner
        .clicked()
    {
        editor.redo();
    }
}

const COLOR_POPUP: &str = "winss-color-popup";
const COLOR_POPUP_SIZE: Vec2 = Vec2::new(289.0, 220.0);

pub fn color_popup_rect(ctx: &egui::Context) -> Option<Rect> {
    let id = egui::Id::new(COLOR_POPUP);
    ctx.memory(|memory| {
        memory
            .is_popup_open(id)
            .then(|| memory.area_rect(id))
            .flatten()
    })
}

fn color_swatch(ui: &mut Ui, color: &mut Color32, monitor: Rect) {
    let id = egui::Id::new(COLOR_POPUP);
    let response = ui
        .add(
            egui::Button::new(" ")
                .fill(*color)
                .min_size(Vec2::new(37.0, 26.0))
                .stroke(Stroke::new(1.0_f32, Color32::from_gray(193))),
        )
        .on_hover_text("Çizim rengi");
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Çizim rengi"));
    if response.clicked() {
        ui.memory_mut(|memory| memory.toggle_popup(id));
    }
    if !ui.memory(|memory| memory.is_popup_open(id)) {
        return;
    }
    let area = monitor.shrink(6.0);
    let previous_size = ui
        .memory(|memory| memory.area_rect(id))
        .map_or(COLOR_POPUP_SIZE, |rect| rect.size());
    let below = response.rect.bottom() + previous_size.y + 6.0 <= area.bottom();
    let popup = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .pivot(if below {
            egui::Align2::LEFT_TOP
        } else {
            egui::Align2::LEFT_BOTTOM
        })
        .fixed_pos(Pos2::new(
            response.rect.left(),
            if below {
                response.rect.bottom() + 6.0
            } else {
                response.rect.top() - 6.0
            },
        ))
        .default_size(COLOR_POPUP_SIZE)
        .constrain_to(area)
        .movable(false)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.spacing_mut().slider_width = (area.width() - 20.0).clamp(30.0, 275.0);
                egui::ScrollArea::vertical()
                    .max_height((area.height() - 16.0).max(1.0))
                    .show(ui, |ui| {
                        egui::color_picker::color_picker_color32(
                            ui,
                            color,
                            egui::color_picker::Alpha::Opaque,
                        );
                    });
            });
        })
        .response;
    if !response.clicked()
        && (ui.input(|i| i.key_pressed(egui::Key::Escape)) || popup.clicked_elsewhere())
    {
        ui.memory_mut(|memory| memory.close_popup());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_popup_stays_on_the_selected_monitor_at_the_bottom_right() {
        let ctx = egui::Context::default();
        let desktop = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 750.0));
        let monitor = Rect::from_min_max(Pos2::new(960.0, 140.0), Pos2::new(1920.0, 750.0));
        let mut color = Color32::RED;
        ctx.memory_mut(|memory| memory.open_popup(egui::Id::new(COLOR_POPUP)));
        for _ in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(desktop),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::Area::new(egui::Id::new("test-color-swatch"))
                    .fixed_pos(Pos2::new(1864.0, 704.0))
                    .constrain(false)
                    .show(ctx, |ui| color_swatch(ui, &mut color, monitor));
            });
        }
        let popup = color_popup_rect(&ctx).expect("color popup");
        assert!(monitor.contains_rect(popup), "popup rect: {popup:?}");
        assert!(
            popup.bottom() <= 704.0,
            "popup opens above the swatch: {popup:?}"
        );
    }
}
