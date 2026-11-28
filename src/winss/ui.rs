use eframe_029::egui::{self, Color32 as Color, Frame, Pos2, Rect, RichText, Stroke, Ui, Vec2};
use global_hotkey_06::hotkey::HotKey;
use image::RgbaImage;

use super::{
    capture::{drag_bounds, Bounds, Mode, Snapshot},
    editor::{self, Editor},
    settings::{self, Settings},
    shell,
    toolbar::{self, icon_button, Glyph},
};

const BG: Color = Color::from_rgb(17, 21, 30);
const PANEL: Color = Color::from_rgb(26, 32, 45);
const BORDER: Color = Color::from_rgb(49, 59, 77);
const TEXT: Color = Color::from_rgb(239, 244, 252);
const MUTED: Color = Color::from_rgb(164, 177, 200);
const ACCENT: Color = Color::from_rgb(139, 230, 221);
const ERROR: Color = Color::from_rgb(255, 165, 156);

pub fn style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = BG;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = Color::from_rgb(34, 86, 89);
    visuals.widgets.inactive.bg_fill = Color::from_rgb(48, 59, 78);
    visuals.widgets.inactive.weak_bg_fill = PANEL;
    visuals.widgets.hovered.weak_bg_fill = Color::from_rgb(46, 62, 81);
    visuals.widgets.active.weak_bg_fill = Color::from_rgb(55, 75, 92);
    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 9.0);
    ctx.set_style(style);
}

pub fn icon() -> egui::IconData {
    let mut rgba = vec![0; 32 * 32 * 4];
    for y in 1usize..31 {
        for x in 1usize..31 {
            let corner_x = x.min(31 - x);
            let corner_y = y.min(31 - y);
            if corner_x < 5 && corner_y < 5 && (5 - corner_x).pow(2) + (5 - corner_y).pow(2) > 22 {
                continue;
            }
            let edge_x = (8..=9).contains(&x) || (22..=23).contains(&x);
            let edge_y = (8..=9).contains(&y) || (22..=23).contains(&y);
            let horizontal = (8..=13).contains(&x) || (18..=23).contains(&x);
            let vertical = (8..=13).contains(&y) || (18..=23).contains(&y);
            let cross = (x == 15 && (13..=17).contains(&y)) || (y == 15 && (13..=17).contains(&x));
            let color = if (edge_x && vertical) || (edge_y && horizontal) || cross {
                ACCENT
            } else {
                PANEL
            };
            let offset = (y * 32 + x) * 4;
            rgba[offset..offset + 4].copy_from_slice(&color.to_array());
        }
    }
    egui::IconData {
        rgba,
        width: 32,
        height: 32,
    }
}

fn surface(padding: f32) -> Frame {
    Frame::none()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(12.0)
        .inner_margin(padding)
}

fn button(ui: &mut Ui, text: &str, primary: bool) -> egui::Response {
    let text = RichText::new(text)
        .strong()
        .color(if primary { BG } else { TEXT });
    let mut button = egui::Button::new(text)
        .rounding(8.0)
        .min_size(egui::vec2(88.0, 33.0));
    if primary {
        button = button.fill(ACCENT).stroke(Stroke::NONE);
    }
    ui.add(button)
}

fn heading(ui: &mut Ui, name: &str) {
    ui.label(RichText::new(name).size(16.0).strong());
}

fn status_line(ui: &mut Ui, message: &str, error: bool) {
    if !message.is_empty() {
        ui.label(RichText::new(message).color(if error { ERROR } else { MUTED }));
    }
}

pub enum SettingsAction {
    Close,
    Capture(Mode),
    Save,
    None,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum SettingsPage {
    #[default]
    Shortcuts,
    Storage,
}

pub fn settings(
    ctx: &egui::Context,
    draft: &mut Settings,
    shortcuts: [Option<HotKey>; 2],
    status: &str,
    error: bool,
) -> SettingsAction {
    let mut action = SettingsAction::None;
    let page_id = egui::Id::new("winss-settings-page");
    let mut page = ctx
        .data(|data| data.get_temp::<SettingsPage>(page_id))
        .unwrap_or_default();

    egui::TopBottomPanel::top("settings-window-title")
        .frame(
            Frame::none()
                .fill(PANEL)
                .inner_margin(egui::Margin::symmetric(11.0, 6.0)),
        )
        .show(ctx, |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let title_width =
                    (ui.available_width() - 30.0 - ui.spacing().item_spacing.x).max(0.0);
                let (area, drag) =
                    ui.allocate_exact_size(Vec2::new(title_width, 30.0), egui::Sense::drag());
                ui.painter().text(
                    Pos2::new(area.left() + 4.0, area.center().y),
                    egui::Align2::LEFT_CENTER,
                    "Umay Hub · Ekran Görüntüsü",
                    egui::FontId::proportional(13.0),
                    TEXT,
                );
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if icon_button(ui, Glyph::Close, "Ayarları kapat", false).clicked() {
                    action = SettingsAction::Close;
                }
            });
        });

    egui::TopBottomPanel::bottom("settings-footer")
        .frame(
            Frame::none()
                .fill(PANEL)
                .inner_margin(egui::Margin::symmetric(24.0, 13.0)),
        )
        .show(ctx, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, "Ayarları Kaydet", true).clicked() {
                    action = SettingsAction::Save;
                }
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    status_line(ui, status, error);
                });
            });
        });

    egui::CentralPanel::default()
        .frame(Frame::none().fill(BG).inner_margin(24.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.label(RichText::new("Ayarlar").size(32.0).strong());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, "Yeni Yakalama", false).clicked() {
                        action = SettingsAction::Capture(Mode::Area);
                    }
                });
            });
            ui.add_space(11.0);

            ui.horizontal(|ui| {
                settings_tab(ui, &mut page, SettingsPage::Shortcuts, "Kısayollar");
                settings_tab(ui, &mut page, SettingsPage::Storage, "Kayıt");
            });
            ui.add_space(8.0);

            egui::ScrollArea::vertical().show(ui, |ui| {
                match page {
                    SettingsPage::Shortcuts => {
                        shortcut_row(ui, "Alan seçimi", "Dikdörtgen alan seçiciyi açar.",
                            &mut draft.area_mod, &mut draft.area_key, shortcuts[0]);
                        shortcut_row(ui, "Tüm ekranlar", "Tüm monitörleri tek görüntüde yakalar.",
                            &mut draft.full_mod, &mut draft.full_key, shortcuts[1]);
                        if draft.area_key == "PrintScreen" || draft.full_key == "PrintScreen" {
                            ui.add_space(3.0);
                            ui.label(RichText::new("PrtSc Windows’un aracını açıyorsa Ayarlar > Erişilebilirlik > Klavye bölümündeki ekran alıntısı seçeneğini kontrol et.").color(MUTED));
                        }
                    }
                    SettingsPage::Storage => {
                        surface(16.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            heading(ui, "PNG klasörü");
                            ui.horizontal(|ui| {
                                if button(ui, "Klasör Seç", false).clicked() {
                                    if let Some(path) = rfd::FileDialog::new().set_directory(&draft.save_dir).pick_folder() {
                                        draft.save_dir = path;
                                    }
                                }
                                let label = settings::output_dir_label(&draft.save_dir);
                                ui.add(egui::Label::new(RichText::new(&label).color(MUTED)).truncate()).on_hover_text(label);
                            });
                            ui.checkbox(&mut draft.auto_save, "Panoya kopyalarken PNG olarak da kaydet");
                        });
                        surface(16.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            heading(ui, "UmayDock entegrasyonu");
                            ui.label(RichText::new("WinSS, UmayDock ile açılır ve kapanır. Sistem ayarlarından etkinleştirebilirsin.").color(MUTED));
                        });
                    }
                }
            });
        });
    ctx.data_mut(|data| data.insert_temp(page_id, page));
    action
}

fn settings_tab(ui: &mut Ui, page: &mut SettingsPage, tab: SettingsPage, title: &str) {
    let active = *page == tab;
    let fill = if active {
        Color::from_rgb(25, 62, 63)
    } else {
        PANEL
    };
    let label = RichText::new(title)
        .strong()
        .color(if active { ACCENT } else { MUTED });
    let button = egui::Button::new(label)
        .fill(fill)
        .rounding(8.0)
        .stroke(Stroke::new(1.0_f32, if active { ACCENT } else { BORDER }))
        .min_size(egui::vec2(136.0, 35.0));
    if ui.add(button).clicked() {
        *page = tab;
    }
}

fn shortcut_row(
    ui: &mut Ui,
    name: &str,
    description: &str,
    mods: &mut String,
    key: &mut String,
    active: Option<HotKey>,
) {
    surface(16.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            heading(ui, name);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = active.map_or_else(|| "Etkin değil".into(), settings::hotkey_label);
                Frame::none()
                    .rounding(6.0)
                    .fill(BG)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .inner_margin(egui::Margin::symmetric(9.0, 4.0))
                    .show(ui, |ui| {
                        ui.label(RichText::new(label).monospace().color(if active.is_some() {
                            ACCENT
                        } else {
                            MUTED
                        }))
                    });
            });
        });
        ui.label(RichText::new(description).color(MUTED));
        ui.add_space(3.0);
        ui.horizontal_wrapped(|ui| {
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 34.0;
                ui.spacing_mut().button_padding = Vec2::new(10.0, 7.0);
                let widgets = &mut ui.visuals_mut().widgets;
                for (visual, fill, outline) in [
                    (&mut widgets.inactive, BG, Color::from_rgb(73, 88, 111)),
                    (&mut widgets.hovered, Color::from_rgb(31, 45, 58), ACCENT),
                    (&mut widgets.active, Color::from_rgb(27, 54, 57), ACCENT),
                    (&mut widgets.open, Color::from_rgb(27, 54, 57), ACCENT),
                ] {
                    visual.weak_bg_fill = fill;
                    visual.bg_stroke = Stroke::new(1.0_f32, outline);
                    visual.rounding = 7.0.into();
                }
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt((name, "mods"))
                        .width(144.0)
                        .selected_text(match mods.as_str() {
                            "Yok" => "Tuş grubu yok",
                            "Win+Shift" => "Win + Shift",
                            value => value,
                        })
                        .show_ui(ui, |ui| {
                            for (value, label) in [
                                ("Yok", "Tuş grubu yok"),
                                ("Win+Shift", "Win + Shift"),
                                ("Ctrl+Shift", "Ctrl + Shift"),
                                ("Ctrl+Alt", "Ctrl + Alt"),
                                ("Alt+Shift", "Alt + Shift"),
                                ("Ctrl", "Ctrl"),
                                ("Alt", "Alt"),
                            ] {
                                if ui.selectable_value(mods, value.to_owned(), label).clicked()
                                    && value == "Win+Shift"
                                {
                                    *key = "S".into();
                                }
                            }
                        });
                    ui.add_enabled_ui(mods != "Win+Shift", |ui| {
                        egui::ComboBox::from_id_salt((name, "key"))
                            .width(96.0)
                            .selected_text(if key == "PrintScreen" {
                                "PrtSc"
                            } else {
                                key.as_str()
                            })
                            .show_ui(ui, |ui| {
                                for value in
                                    ["PrintScreen", "A", "S", "D", "P", "F8", "F9", "F10", "F11"]
                                {
                                    let label = if value == "PrintScreen" {
                                        "PrtSc"
                                    } else {
                                        value
                                    };
                                    ui.selectable_value(key, value.to_owned(), label);
                                }
                            });
                    })
                    .response
                    .on_disabled_hover_text("Win + Shift + S");
                    let print_screen_only = mods == "Yok" && key == "PrintScreen";
                    let preset = egui::Button::new("Tek tuş PrtSc")
                        .selected(print_screen_only)
                        .min_size(Vec2::new(106.0, 34.0));
                    if ui
                        .add(preset)
                        .on_hover_text("Print Screen tek başına")
                        .clicked()
                    {
                        *mods = "Yok".into();
                        *key = "PrintScreen".into();
                    }
                });
            });
            if settings::hotkey(mods, key) != active {
                ui.label(
                    RichText::new("Seçim etkin tuştan farklı")
                        .small()
                        .color(MUTED),
                );
            }
        });
    });
}

pub struct Selection {
    pub snapshot: Snapshot,
    mode: Mode,
    previews: Vec<(Bounds, egui::TextureHandle)>,
    start: Option<((i32, i32), Bounds)>,
    toolbar_monitor: Bounds,
    editing: Option<(Bounds, Bounds, Editor)>,
    resize: Option<usize>,
}

pub enum SelectionAction {
    Desktop,
    Settings,
    None,
    Cancel,
    Image(RgbaImage),
    Window(Box<xcap::Window>),
    Edit(EditorAction),
}

impl Selection {
    pub fn new(snapshot: Snapshot, mode: Mode, ctx: &egui::Context) -> Self {
        let toolbar_monitor = snapshot.preferred_monitor(shell::cursor()).bounds;
        let previews = snapshot
            .frames
            .iter()
            .map(|frame| {
                (
                    frame.bounds,
                    editor::load_scaled_preview(ctx, "desktop-selection", &frame.image, 1920),
                )
            })
            .collect();
        Self {
            snapshot,
            mode,
            previews,
            start: None,
            toolbar_monitor,
            editing: None,
            resize: None,
        }
    }

    pub fn rendered(&self) -> Option<&RgbaImage> {
        self.editing
            .as_ref()
            .map(|(_, _, editor)| editor.rendered())
    }

    pub fn rendered_for_export(&mut self, ctx: &egui::Context) -> Option<&RgbaImage> {
        let (_, _, editor) = self.editing.as_mut()?;
        editor.commit_text(ctx);
        Some(editor.rendered())
    }

    fn show_area_editor(
        &mut self,
        ctx: &egui::Context,
        status: &str,
        error: bool,
    ) -> SelectionAction {
        let Some((bounds, monitor_bounds, editor)) = self.editing.as_mut() else {
            return SelectionAction::None;
        };
        let mut action = editor_keys(ctx, editor);
        let canvas = ctx.screen_rect();
        let desktop = self.snapshot.bounds;
        let selection = desktop.project(*bounds, canvas);
        let monitor = desktop.project(*monitor_bounds, canvas);
        let tools_id = egui::Id::new("area-editor-tools");
        let width = 580.0_f32.min((monitor.width() - 16.0).max(1.0));
        let height = ctx
            .memory(|memory| memory.area_rect(tools_id))
            .map_or(50.0, |rect| rect.height());
        let below = selection.bottom() + height + 16.0 <= monitor.bottom();
        let anchor = Pos2::new(
            selection.center().x,
            if below {
                selection.bottom() + 8.0
            } else {
                selection.top() - 8.0
            },
        );
        let side_x = if selection.right() + 54.0 <= monitor.right() {
            selection.right() + 8.0
        } else if selection.left() - 54.0 >= monitor.left() {
            selection.left() - 46.0
        } else {
            monitor.right() - 46.0
        };
        let side_y = (selection.center().y - 72.0).clamp(
            monitor.top() + 8.0,
            (monitor.bottom() - 154.0).max(monitor.top() + 8.0),
        );

        let tools = egui::Area::new(tools_id)
            .order(egui::Order::Foreground)
            .pivot(if below {
                egui::Align2::CENTER_TOP
            } else {
                egui::Align2::CENTER_BOTTOM
            })
            .default_size(Vec2::new(width, height))
            .fixed_pos(anchor)
            .constrain_to(monitor.shrink(6.0))
            .movable(false)
            .show(ctx, |ui| {
                surface(6.0).show(ui, |ui| {
                    ui.set_max_width(width - 12.0);
                    ui.horizontal_wrapped(|ui| toolbar::tools(ui, editor, monitor));
                    status_line(ui, status, error);
                });
            })
            .response
            .rect;
        let mut reselect = false;
        let controls = egui::Area::new(egui::Id::new("area-editor-actions"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(side_x, side_y))
            .constrain_to(monitor.shrink(6.0))
            .movable(false)
            .show(ctx, |ui| {
                surface(5.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    reselect = icon_button(ui, Glyph::Reselect, "Yeniden Seç", false).clicked();
                    if icon_button(ui, Glyph::Copy, "Panoya kopyala · Ctrl+C", true).clicked() {
                        action = EditorAction::Copy;
                    }
                    if icon_button(ui, Glyph::Save, "PNG Kaydet · Enter", false).clicked() {
                        action = EditorAction::Save;
                    }
                    if icon_button(ui, Glyph::Close, "İptal · Esc", false).clicked() {
                        action = EditorAction::Cancel;
                    }
                });
            })
            .response
            .rect;
        if reselect {
            self.editing = None;
            self.start = None;
            self.resize = None;
            ctx.request_repaint();
            return SelectionAction::None;
        }

        egui::CentralPanel::default()
            .frame(Frame::none())
            .show(ctx, |ui| {
                let handles = [
                    selection.left_top(),
                    selection.right_top(),
                    selection.left_bottom(),
                    selection.right_bottom(),
                ];
                let (pointer, press) = ui.input(|input| {
                    (
                        input.pointer.interact_pos(),
                        input
                            .pointer
                            .press_origin()
                            .filter(|_| input.pointer.primary_pressed()),
                    )
                });
                let corner_at = |pos: Pos2| {
                    if tools.contains(pos)
                        || controls.contains(pos)
                        || toolbar::color_popup_rect(ctx).is_some_and(|rect| rect.contains(pos))
                    {
                        return None;
                    }
                    handles.iter().position(|point| point.distance(pos) <= 9.0)
                };
                if let Some(corner) = pointer.and_then(corner_at).or(self.resize) {
                    ctx.set_cursor_icon(if corner == 0 || corner == 3 {
                        egui::CursorIcon::ResizeNwSe
                    } else {
                        egui::CursorIcon::ResizeNeSw
                    });
                }
                if self.resize.is_none() {
                    self.resize = press.and_then(corner_at);
                }
                let resizing = self.resize.is_some();
                let mut preview = *bounds;
                let mut image_rect = selection;
                if let Some(index) = self.resize {
                    let (point, down) = ui.input(|input| {
                        (input.pointer.interact_pos(), input.pointer.primary_down())
                    });
                    if let Some(point) = point {
                        preview = resized_bounds(*bounds, index, desktop.unproject(point, canvas));
                    }
                    if !down {
                        self.resize = None;
                        if let Some(image) = self.snapshot.crop(preview) {
                            let shift = Vec2::new(
                                (bounds.x - preview.x) as f32,
                                (bounds.y - preview.y) as f32,
                            );
                            *bounds = preview;
                            image_rect = desktop.project(preview, canvas);
                            editor.recrop(image, shift);
                        }
                        ctx.request_repaint();
                    }
                }
                let preview_rect = desktop.project(preview, canvas);
                let painter = ui.painter();
                paint_desktop(painter, canvas, desktop, &self.previews);
                shade_outside(painter, canvas, preview_rect);
                let clip = ui.clip_rect();
                ui.set_clip_rect(clip.intersect(preview_rect));
                editor.draw_on(ui, image_rect, !resizing);
                ui.set_clip_rect(clip);
                let painter = ui.painter();
                paint_selection_outline(painter, preview_rect);
                for point in [
                    preview_rect.left_top(),
                    preview_rect.right_top(),
                    preview_rect.left_bottom(),
                    preview_rect.right_bottom(),
                ] {
                    painter.rect(
                        Rect::from_center_size(point, Vec2::splat(8.0)),
                        1.0,
                        TEXT,
                        Stroke::new(1.0_f32, ACCENT),
                    );
                }
                dimensions(painter, canvas, preview_rect, preview);
            });
        SelectionAction::Edit(action)
    }

    fn window_at(&self, pixel: (i32, i32)) -> Option<&super::capture::WindowTarget> {
        self.snapshot
            .windows
            .iter()
            .find(|window| window.bounds.contains(pixel))
    }

    fn drag_selection(&self, end: (i32, i32)) -> Option<(Bounds, Bounds)> {
        let (start, monitor) = self.start?;
        let rect = self
            .snapshot
            .bounds
            .intersection(drag_bounds(start, end, monitor))?;
        Some((rect, monitor))
    }

    pub fn show(&mut self, ctx: &egui::Context, status: &str, error: bool) -> SelectionAction {
        if self.editing.is_some() {
            return self.show_area_editor(ctx, status, error);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return SelectionAction::Cancel;
        }
        let mut action = SelectionAction::None;
        let canvas = ctx.screen_rect();
        let target = self.snapshot.bounds.project(self.toolbar_monitor, canvas);
        let toolbar_width = 400.0_f32.min((target.width() - 12.0).max(120.0));
        let toolbar = egui::Area::new(egui::Id::new("capture-tools"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(Pos2::new(target.center().x, target.top() + 14.0))
            .constrain(false)
            .movable(false)
            .show(ctx, |ui| {
                surface(8.0).show(ui, |ui| {
                    ui.set_max_width(toolbar_width - 16.0);
                    ui.with_layout(
                        egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                        |ui| {
                            for mode in Mode::ALL {
                                let active = mode == self.mode;
                                let label = RichText::new(mode.label()).color(if active {
                                    ACCENT
                                } else {
                                    TEXT
                                });
                                let button = egui::Button::new(label)
                                    .rounding(7.0)
                                    .min_size(Vec2::new(44.0, 30.0))
                                    .fill(if active {
                                        Color::from_rgb(25, 62, 63)
                                    } else {
                                        PANEL
                                    });
                                if ui.add(button).clicked() {
                                    self.start = None;
                                    self.mode = mode;
                                    if mode == Mode::Monitor {
                                        action = SelectionAction::Image(
                                            self.snapshot
                                                .preferred_monitor(shell::cursor())
                                                .image
                                                .clone(),
                                        );
                                    } else if mode == Mode::Desktop {
                                        action = SelectionAction::Desktop;
                                    }
                                }
                            }
                            ui.separator();
                            if icon_button(ui, Glyph::Settings, "Ayarlar", false).clicked() {
                                action = SelectionAction::Settings;
                            }
                            if icon_button(ui, Glyph::Close, "İptal · Esc", false).clicked() {
                                action = SelectionAction::Cancel;
                            }
                        },
                    );
                });
            })
            .response
            .rect;
        if !matches!(action, SelectionAction::None) {
            return action;
        }
        let bounds = self.snapshot.bounds;
        let is_toolbar = |pos| toolbar.contains(pos);
        let (pointer, down, clicks) = ctx.input(|input| {
            let clicks = input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        ..
                    } => Some((*pos, *pressed)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            (
                input.pointer.interact_pos(),
                input.pointer.primary_down(),
                clicks,
            )
        });
        for (pos, pressed) in clicks {
            let pixel = bounds.unproject(pos, canvas);
            if pressed {
                if self.mode == Mode::Area && !is_toolbar(pos) {
                    self.start = self
                        .snapshot
                        .monitor_at(pixel)
                        .map(|monitor| (pixel, monitor));
                }
                continue;
            }
            if self.mode == Mode::Area {
                let completed = self.drag_selection(pixel);
                self.start = None;
                if let Some((selection, monitor)) = completed {
                    if let Some(image) = self.snapshot.crop(selection) {
                        self.editing = Some((selection, monitor, Editor::new(image)));
                        ctx.request_repaint();
                        return self.show_area_editor(ctx, status, error);
                    }
                }
            } else if !is_toolbar(pos) && canvas.contains(pos) {
                match self.mode {
                    Mode::Window => {
                        if let Some(window) = self.window_at(pixel) {
                            return SelectionAction::Window(Box::new(window.window.clone()));
                        }
                    }
                    Mode::Area | Mode::Monitor | Mode::Desktop => {}
                }
            }
        }
        if !down {
            self.start = None;
        }
        let over_toolbar = pointer.is_some_and(is_toolbar);
        let highlight = pointer
            .filter(|pos| canvas.contains(*pos) && !is_toolbar(*pos))
            .map(|pos| bounds.unproject(pos, canvas))
            .or_else(shell::cursor)
            .and_then(|pixel| match self.mode {
                Mode::Area => self.drag_selection(pixel).map(|(rect, _)| rect),
                Mode::Monitor => self.snapshot.monitor_at(pixel),
                Mode::Window => self.window_at(pixel).map(|window| window.bounds),
                Mode::Desktop => Some(bounds),
            });

        egui::CentralPanel::default()
            .frame(Frame::none())
            .show(ctx, |ui| {
                let painter = ui.painter();
                paint_desktop(painter, canvas, bounds, &self.previews);
                if let Some(selected) = highlight {
                    let rect = bounds.project(selected, canvas);
                    shade_outside(painter, canvas, rect);
                    paint_selection_outline(painter, rect);
                    dimensions(painter, canvas, rect, selected);
                } else {
                    painter.rect_filled(canvas, 0.0, Color::from_black_alpha(145));
                }
            });
        if !over_toolbar {
            ctx.set_cursor_icon(if self.mode == Mode::Area {
                egui::CursorIcon::Crosshair
            } else {
                egui::CursorIcon::PointingHand
            });
        }
        SelectionAction::None
    }
}

fn resized_bounds(bounds: Bounds, corner: usize, point: (i32, i32)) -> Bounds {
    let x = if corner.is_multiple_of(2) {
        point.0.min(bounds.right() - 1)
    } else {
        point.0.max(bounds.x + 1)
    };
    let y = if corner < 2 {
        point.1.min(bounds.bottom() - 1)
    } else {
        point.1.max(bounds.y + 1)
    };
    let fixed_x = if corner.is_multiple_of(2) {
        bounds.right()
    } else {
        bounds.x
    };
    let fixed_y = if corner < 2 {
        bounds.bottom()
    } else {
        bounds.y
    };
    Bounds::between((x, y), (fixed_x, fixed_y))
}

fn paint_desktop(
    painter: &egui::Painter,
    canvas: Rect,
    desktop: Bounds,
    previews: &[(Bounds, egui::TextureHandle)],
) {
    painter.rect_filled(canvas, 0.0, BG);
    for (monitor, image) in previews {
        painter.image(
            image.id(),
            desktop.project(*monitor, canvas),
            editor::uv_rect(),
            Color::WHITE,
        );
    }
}

fn selection_edges(rect: Rect) -> [Rect; 4] {
    let width = 2.0_f32.min(rect.width() / 2.0);
    let height = 2.0_f32.min(rect.height() / 2.0);
    [
        Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + height)),
        Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - height), rect.max),
        Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + height),
            Pos2::new(rect.left() + width, rect.bottom() - height),
        ),
        Rect::from_min_max(
            Pos2::new(rect.right() - width, rect.top() + height),
            Pos2::new(rect.right(), rect.bottom() - height),
        ),
    ]
}

fn paint_selection_outline(painter: &egui::Painter, rect: Rect) {
    for edge in selection_edges(rect) {
        if edge.is_positive() {
            painter.rect_filled(edge, 0.0, ACCENT);
        }
    }
}

fn shade_outside(painter: &egui::Painter, canvas: Rect, rect: Rect) {
    let shade = Color::from_black_alpha(145);
    for region in [
        Rect::from_min_max(canvas.min, Pos2::new(canvas.right(), rect.top())),
        Rect::from_min_max(Pos2::new(canvas.left(), rect.bottom()), canvas.max),
        Rect::from_min_max(
            Pos2::new(canvas.left(), rect.top()),
            Pos2::new(rect.left(), rect.bottom()),
        ),
        Rect::from_min_max(
            Pos2::new(rect.right(), rect.top()),
            Pos2::new(canvas.right(), rect.bottom()),
        ),
    ] {
        painter.rect_filled(region, 0.0, shade);
    }
}

fn dimensions(painter: &egui::Painter, canvas: Rect, selection: Rect, bounds: Bounds) {
    let text = format!("{} × {} px", bounds.width, bounds.height);
    let galley = painter.layout_no_wrap(text, egui::FontId::monospace(12.0), TEXT);
    let size = galley.size() + Vec2::new(14.0, 7.0);
    let pos = Pos2::new(
        selection.left().clamp(
            canvas.left() + 3.0,
            (canvas.right() - size.x).max(canvas.left() + 3.0),
        ),
        (selection.top() - size.y - 5.0).max(canvas.top() + 4.0),
    );
    painter.rect_filled(Rect::from_min_size(pos, size), 5.0, BG);
    painter.galley(pos + Vec2::new(7.0, 3.0), galley, TEXT);
}

#[derive(Clone, Copy)]
pub enum EditorAction {
    None,
    Cancel,
    Copy,
    Save,
}

fn editor_keys(ctx: &egui::Context, editor: &mut Editor) -> EditorAction {
    if editor.has_text_entry() {
        if ctx.input(|input| input.key_pressed(egui::Key::Escape))
            && toolbar::color_popup_rect(ctx).is_none()
        {
            editor.cancel_text(ctx);
        } else if ctx.input(|input| input.modifiers.ctrl && input.key_pressed(egui::Key::S)) {
            editor.commit_text(ctx);
            return EditorAction::Save;
        }
        return EditorAction::None;
    }
    if ctx.input(|input| input.key_pressed(egui::Key::Escape))
        && toolbar::color_popup_rect(ctx).is_none()
    {
        return EditorAction::Cancel;
    }

    let action = ctx.input(|input| {
        if input
            .events
            .iter()
            .any(|event| matches!(event, egui::Event::Copy))
            || input.modifiers.ctrl && input.key_pressed(egui::Key::C)
        {
            EditorAction::Copy
        } else if input.key_pressed(egui::Key::Enter)
            || input.modifiers.ctrl && input.key_pressed(egui::Key::S)
        {
            EditorAction::Save
        } else {
            EditorAction::None
        }
    });
    if ctx.input(|input| {
        input.modifiers.ctrl && !input.modifiers.shift && input.key_pressed(egui::Key::Z)
    }) {
        editor.undo();
    }
    if ctx.input(|input| {
        input.modifiers.ctrl
            && (input.key_pressed(egui::Key::Y)
                || input.modifiers.shift && input.key_pressed(egui::Key::Z))
    }) {
        editor.redo();
    }
    action
}

fn export_buttons(ui: &mut Ui, editor: &Editor, action: &mut EditorAction) {
    if button(ui, "Kopyala", true)
        .on_hover_text("Ctrl+C")
        .clicked()
    {
        *action = EditorAction::Copy;
    }
    if button(ui, "PNG Kaydet", false)
        .on_hover_text("Enter · Ctrl+S")
        .clicked()
    {
        *action = EditorAction::Save;
    }
    if ui.button("İptal").on_hover_text("Esc").clicked() {
        *action = EditorAction::Cancel;
    }
    ui.label(
        RichText::new(format!(
            "{} × {} px",
            editor.rendered().width(),
            editor.rendered().height()
        ))
        .color(MUTED),
    );
}

pub fn editor(ctx: &egui::Context, editor: &mut Editor, status: &str, error: bool) -> EditorAction {
    let mut action = editor_keys(ctx, editor);
    egui::TopBottomPanel::top("tools")
        .frame(Frame::none().fill(PANEL).inner_margin(14.0))
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| toolbar::tools(ui, editor, ctx.screen_rect()));
        });
    egui::TopBottomPanel::bottom("export")
        .frame(Frame::none().fill(PANEL).inner_margin(14.0))
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| export_buttons(ui, editor, &mut action));
            status_line(ui, status, error);
        });
    egui::CentralPanel::default()
        .frame(Frame::none().fill(BG).inner_margin(18.0))
        .show(ctx, |ui| editor.canvas(ui));
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_across_two_monitors_previews_and_exports_the_same_pixels() {
        let ctx = egui::Context::default();
        let left = Bounds::between((-640, 0), (0, 360));
        let right = Bounds::between((0, 0), (640, 360));
        let red = image::Rgba([150, 20, 20, 255]);
        let blue = image::Rgba([20, 30, 150, 255]);
        let desktop = Bounds::between((-640, 0), (640, 360));
        let mut selection = Selection::new(
            Snapshot {
                bounds: desktop,
                frames: vec![
                    crate::winss::capture::MonitorFrame {
                        bounds: left,
                        image: RgbaImage::from_pixel(640, 360, red),
                    },
                    crate::winss::capture::MonitorFrame {
                        bounds: right,
                        image: RgbaImage::from_pixel(640, 360, blue),
                    },
                ],
                windows: vec![],
            },
            Mode::Area,
            &ctx,
        );
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 360.0));
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let _ = selection.show(ctx, "", false);
                },
            )
        };
        let start = Pos2::new(520.0, 90.0);
        let end = Pos2::new(800.0, 230.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(vec![]);
        let _ = frame(vec![egui::Event::PointerMoved(start), button(start, true)]);
        let preview = frame(vec![egui::Event::PointerMoved(end)]);
        let expected_edge = selection_edges(Rect::from_two_pos(start, end))[3];
        assert!(
            preview.shapes.iter().any(|entry| match &entry.shape {
                egui::Shape::Rect(shape) => shape.fill == ACCENT && shape.rect == expected_edge,
                _ => false,
            }),
            "right edge must reach the second monitor before the button is released"
        );

        let _ = frame(vec![button(end, false)]);
        let image = selection
            .rendered_for_export(&ctx)
            .expect("released cross-monitor selection");
        assert_eq!(image.dimensions(), (280, 140));
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = image::load_from_memory(png.get_ref()).unwrap().to_rgba8();
        assert_eq!(*png.get_pixel(119, 70), red);
        assert_eq!(*png.get_pixel(120, 70), blue);
        assert_eq!(*png.get_pixel(279, 70), blue);
    }

    #[test]
    fn moving_pointer_paints_all_four_selection_edges_before_release() {
        let ctx = egui::Context::default();
        let monitor = Bounds::between((0, 0), (640, 360));
        let mut selection = Selection::new(
            Snapshot {
                bounds: monitor,
                frames: vec![crate::winss::capture::MonitorFrame {
                    bounds: monitor,
                    image: RgbaImage::new(640, 360),
                }],
                windows: vec![],
            },
            Mode::Area,
            &ctx,
        );
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 360.0));
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let _ = selection.show(ctx, "", false);
                },
            )
        };
        let start = Pos2::new(90.0, 90.0);
        let end = Pos2::new(300.0, 230.0);
        let _ = frame(vec![]);
        let _ = frame(vec![
            egui::Event::PointerMoved(start),
            egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        let output = frame(vec![egui::Event::PointerMoved(end)]);
        let edges = selection_edges(Rect::from_two_pos(start, end));
        for edge in edges {
            assert!(
                output.shapes.iter().any(|clipped| match &clipped.shape {
                    egui::Shape::Rect(shape) => shape.fill == ACCENT && shape.rect == edge,
                    _ => false,
                }),
                "edge was not painted: {edge:?}"
            );
        }
    }

    #[test]
    fn selection_outline_has_four_visible_edges_inside_the_crop() {
        let rect = Rect::from_min_max(Pos2::new(10.0, 14.0), Pos2::new(310.0, 214.0));
        let edges = selection_edges(rect);
        assert!(edges
            .iter()
            .all(|edge| edge.is_positive() && rect.contains_rect(*edge)));
        assert_eq!(edges[0].height(), 2.0);
        assert_eq!(edges[2].width(), 2.0);
        assert_eq!(edges[3].right(), rect.right());
    }

    #[test]
    fn editor_accepts_the_native_copy_event() {
        let ctx = egui::Context::default();
        let mut editor = Editor::new(RgbaImage::new(4, 4));
        let input = egui::RawInput {
            events: vec![egui::Event::Copy],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            assert!(matches!(editor_keys(ctx, &mut editor), EditorAction::Copy));
        });
    }
}
