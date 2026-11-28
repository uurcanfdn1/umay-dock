use ab_glyph::{Font, FontRef, ScaleFont};
use eframe_029::egui::{self, Color32, Pos2, Rect, Stroke, TextureHandle, Vec2};
use image::{Pixel, Rgba, RgbaImage};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Arrow,
    Line,
    Rect,
    Ellipse,
    Text,
    Highlight,
    Pixelate,
    Number,
    Eraser,
    Picker,
}

impl Tool {
    fn freehand(self) -> bool {
        matches!(self, Self::Pen | Self::Highlight | Self::Eraser)
    }
}

struct Action {
    tool: Tool,
    color: Color32,
    width: u32,
    points: Vec<Pos2>,
    label: String,
}

impl Action {
    fn endpoints(&self) -> (Pos2, Pos2) {
        (self.points[0], self.points[self.points.len() - 1])
    }

    fn add_point(&mut self, point: Pos2) {
        if self.points.last() != Some(&point) {
            if self.tool.freehand() || self.points.len() == 1 {
                self.points.push(point);
            } else {
                self.points[1] = point;
            }
        }
    }

    fn radius(&self) -> i32 {
        (self.width as i32 / 2).max(1)
    }

    fn label_height(&self) -> f32 {
        label_height(self.width)
    }

    fn segments(&self, mut line: impl FnMut(Pos2, Pos2)) {
        let (start, end) = self.endpoints();
        match self.tool {
            Tool::Arrow => {
                line(start, end);
                let delta = end - start;
                let direction = delta.normalized();
                let arm = (12.0 + self.width as f32 * 2.0).min(delta.length() * 0.6);
                let base = end - direction * arm;
                let offset = Vec2::new(-direction.y, direction.x) * arm * 0.55;
                line(end, base + offset);
                line(end, base - offset);
            }
            Tool::Line => line(start, end),
            Tool::Rect => {
                let top_right = Pos2::new(end.x, start.y);
                let bottom_left = Pos2::new(start.x, end.y);
                for (a, b) in [
                    (start, top_right),
                    (top_right, end),
                    (end, bottom_left),
                    (bottom_left, start),
                ] {
                    line(a, b);
                }
            }
            Tool::Ellipse => {
                let rect = Rect::from_two_pos(start, end);
                let center = rect.center();
                let radii = rect.size() / 2.0;
                let count = (radii.max_elem() * 0.7) as usize;
                let count = count.clamp(24, 720);
                let mut last = center + Vec2::new(radii.x, 0.0);
                for index in 1..=count {
                    let angle = std::f32::consts::TAU * index as f32 / count as f32;
                    let point = center + Vec2::new(angle.cos(), angle.sin()) * radii;
                    line(last, point);
                    last = point;
                }
            }
            Tool::Pen | Tool::Highlight | Tool::Eraser => {
                line(start, start);
                for points in self.points.windows(2) {
                    line(points[0], points[1]);
                }
            }
            Tool::Text | Tool::Pixelate | Tool::Number | Tool::Picker => {}
        }
    }

    fn rasterize(&self, image: &mut RgbaImage, base: &RgbaImage) {
        let (start, end) = self.endpoints();
        let radius = self.radius();
        let [r, g, blue, _] = self.color.to_array();
        let color = Rgba([r, g, blue, 255]);
        let size = image.dimensions();
        match self.tool {
            Tool::Eraser => self.segments(|a, b| {
                stroke_pixels(a, b, radius * 2, size, |x, y| {
                    image.put_pixel(x, y, *base.get_pixel(x, y))
                });
            }),
            Tool::Highlight => {
                let mut layer = RgbaImage::new(size.0, size.1);
                self.segments(|a, b| {
                    stroke_pixels(a, b, radius, size, |x, y| {
                        layer.put_pixel(x, y, Rgba([r, g, blue, 100]))
                    });
                });
                image::imageops::overlay(image, &layer, 0, 0);
            }
            Tool::Text => draw_text(image, start, &self.label, self.label_height(), color, false),
            Tool::Number => {
                stroke_pixels(
                    start,
                    start,
                    self.label_height() as i32 / 2 + 3,
                    size,
                    |x, y| image.put_pixel(x, y, color),
                );
                draw_text(
                    image,
                    start,
                    &self.label,
                    self.label_height() * 0.82,
                    Rgba([255, 255, 255, 255]),
                    true,
                );
            }
            Tool::Pixelate => pixelate(
                image,
                Rect::from_two_pos(start, end),
                (self.width * 2).clamp(6, 48),
            ),
            _ => self.segments(|a, b| {
                stroke_pixels(a, b, radius, size, |x, y| image.put_pixel(x, y, color))
            }),
        }
    }

    fn preview(&self, painter: &egui::Painter, rect: Rect, size: Vec2) {
        let point = |p: Pos2| rect.min + (p.to_vec2() / size) * rect.size();
        let scale = rect.width() / size.x;
        let (start, end) = self.endpoints();
        let width = (self.width as f32 * scale).max(1.0);
        match self.tool {
            Tool::Text => {
                painter.text(
                    point(start),
                    egui::Align2::LEFT_TOP,
                    &self.label,
                    egui::FontId::proportional(self.label_height() * scale),
                    self.color,
                );
            }
            Tool::Number => {
                painter.circle_filled(
                    point(start),
                    (self.label_height() * 0.5 + 3.0) * scale,
                    self.color,
                );
                painter.text(
                    point(start),
                    egui::Align2::CENTER_CENTER,
                    &self.label,
                    egui::FontId::proportional(self.label_height() * 0.82 * scale),
                    Color32::WHITE,
                );
            }
            Tool::Pixelate => {
                let region = Rect::from_two_pos(point(start), point(end));
                painter.rect_filled(region, 0.0, Color32::from_black_alpha(95));
                painter.rect_stroke(region, 0.0, Stroke::new(1.0_f32, Color32::WHITE));
            }
            Tool::Eraser => {
                painter.circle_stroke(point(end), width, Stroke::new(1.0_f32, Color32::WHITE));
            }
            _ => {
                let color = if self.tool == Tool::Highlight {
                    self.color.gamma_multiply(0.39)
                } else {
                    self.color
                };
                self.segments(|a, b| {
                    if a == b {
                        painter.circle_filled(point(a), width * 0.5, color);
                    } else {
                        painter.line_segment([point(a), point(b)], Stroke::new(width, color));
                    }
                });
            }
        }
    }
}

fn stroke_pixels(
    start: Pos2,
    end: Pos2,
    radius: i32,
    (width, height): (u32, u32),
    mut put: impl FnMut(u32, u32),
) {
    let delta = end - start;
    let steps = delta.x.abs().max(delta.y.abs()).ceil().max(1.0) as i32;
    for step in 0..=steps {
        let point = start + delta * (step as f32 / steps as f32);
        let (cx, cy) = (point.x.round() as i32, point.y.round() as i32);
        for y in (cy - radius).max(0)..=(cy + radius).min(height as i32 - 1) {
            for x in (cx - radius).max(0)..=(cx + radius).min(width as i32 - 1) {
                if (x - cx).pow(2) + (y - cy).pow(2) <= radius.pow(2) {
                    put(x as u32, y as u32);
                }
            }
        }
    }
}

fn draw_text(
    img: &mut RgbaImage,
    pos: Pos2,
    text: &str,
    size: f32,
    color: Rgba<u8>,
    centered: bool,
) {
    let font =
        FontRef::try_from_slice(epaint_default_fonts_029::UBUNTU_LIGHT).expect("embedded editor font");
    let font = font.as_scaled(size);
    let ids: Vec<_> = text.chars().map(|c| font.glyph_id(c)).collect();
    let text_width: f32 = ids.iter().map(|id| font.h_advance(*id)).sum::<f32>()
        + ids
            .windows(2)
            .map(|ids| font.kern(ids[0], ids[1]))
            .sum::<f32>();
    let mut x = if centered {
        pos.x - text_width / 2.0
    } else {
        pos.x
    };
    let top = if centered {
        pos.y - font.height() / 2.0
    } else {
        pos.y
    };
    let mut previous = None;
    for id in ids {
        if let Some(left) = previous {
            x += font.kern(left, id);
        }
        let glyph = id.with_scale_and_position(size, ab_glyph::point(x, top + font.ascent()));
        if let Some(glyph) = font.outline_glyph(glyph) {
            let bounds = glyph.px_bounds();
            glyph.draw(|gx, gy, coverage| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px >= 0 && py >= 0 && px < img.width() as i32 && py < img.height() as i32 {
                    let overlay = Rgba([color[0], color[1], color[2], (coverage * 255.0) as u8]);
                    img.get_pixel_mut(px as u32, py as u32).blend(&overlay);
                }
            });
        }
        x += font.h_advance(id);
        previous = Some(id);
    }
}

fn pixelate(img: &mut RgbaImage, rect: Rect, block: u32) {
    let left = (rect.left() as u32).min(img.width());
    let top = (rect.top() as u32).min(img.height());
    let right = (rect.right().ceil() as u32).min(img.width());
    let bottom = (rect.bottom().ceil() as u32).min(img.height());
    for y in (top..bottom).step_by(block as usize) {
        for x in (left..right).step_by(block as usize) {
            let end_x = (x + block).min(right);
            let end_y = (y + block).min(bottom);
            let mut channels = [0u32; 4];
            for row in y..end_y {
                for col in x..end_x {
                    for (sum, value) in channels.iter_mut().zip(img.get_pixel(col, row).0) {
                        *sum += u32::from(value);
                    }
                }
            }
            let count = (end_x - x) * (end_y - y);
            let average = Rgba(channels.map(|sum| (sum / count) as u8));
            for row in y..end_y {
                for col in x..end_x {
                    img.put_pixel(col, row, average);
                }
            }
        }
    }
}

const TEXT_FIELD: &str = "winss-inline-text";

struct TextEntry {
    point: Pos2,
    value: String,
    needs_focus: bool,
}

fn label_height(width: u32) -> f32 {
    (width as f32 * 3.0 + 11.0).clamp(14.0, 84.0)
}

pub struct Editor {
    base: Rc<RgbaImage>,
    rendered: Rc<RgbaImage>,
    actions: Vec<Action>,
    redo: Vec<Action>,
    draft: Option<Action>,
    eraser_changed: bool,
    texture: Option<TextureHandle>,
    pub tool: Tool,
    pub color: Color32,
    pub width: u32,
    text_entry: Option<TextEntry>,
}

impl Editor {
    pub fn new(base: RgbaImage) -> Self {
        let base = Rc::new(base);
        Self {
            rendered: base.clone(),
            base,
            actions: Vec::new(),
            redo: Vec::new(),
            draft: None,
            eraser_changed: false,
            texture: None,
            tool: Tool::Pen,
            color: Color32::from_rgb(242, 70, 85),
            width: 5,
            text_entry: None,
        }
    }

    pub fn rendered(&self) -> &RgbaImage {
        &self.rendered
    }

    pub fn has_text_entry(&self) -> bool {
        self.text_entry.is_some()
    }

    pub fn cancel_text(&mut self, ctx: &egui::Context) {
        self.text_entry = None;
        ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::new(TEXT_FIELD)));
    }

    pub fn commit_text(&mut self, ctx: &egui::Context) {
        let Some(entry) = self.text_entry.take() else {
            return;
        };
        ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::new(TEXT_FIELD)));
        if entry.value.trim().is_empty() {
            return;
        }
        self.apply_action(Action {
            tool: Tool::Text,
            color: self.color,
            width: self.width,
            points: vec![entry.point],
            label: entry.value,
        });
    }

    fn apply_action(&mut self, action: Action) {
        action.rasterize(Rc::make_mut(&mut self.rendered), &self.base);
        self.actions.push(action);
        self.redo.clear();
        self.texture = None;
    }

    fn text_rect(entry: &TextEntry, canvas: Rect, size: Vec2, width: u32) -> Rect {
        let font_size = label_height(width) * canvas.width() / size.x;
        let point = canvas.min + (entry.point.to_vec2() / size) * canvas.size();
        Rect::from_min_size(
            point,
            Vec2::new(
                (canvas.right() - point.x).max(1.0),
                (font_size * 1.2 + 3.0).max(12.0),
            ),
        )
    }

    fn show_text_entry(&mut self, ui: &mut egui::Ui, canvas: Rect, size: Vec2) {
        let Some(entry) = self.text_entry.as_mut() else {
            return;
        };
        let font_size = label_height(self.width) * canvas.width() / size.x;
        let field = Self::text_rect(entry, canvas, size, self.width);
        let focus_now = entry.needs_focus && !ui.input(|input| input.pointer.primary_down());
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.intersect(canvas));
        let response = ui.put(
            field,
            egui::TextEdit::singleline(&mut entry.value)
                .id(egui::Id::new(TEXT_FIELD))
                .font(egui::FontId::proportional(font_size))
                .margin(egui::Margin::ZERO)
                .frame(false)
                .desired_width(field.width())
                .text_color(self.color)
                .char_limit(100),
        );
        ui.set_clip_rect(clip);
        if focus_now {
            // The canvas owns the opening mouse click. Give the text field focus once it ends.
            response.request_focus();
            entry.needs_focus = false;
        } else if !entry.needs_focus && response.lost_focus() {
            self.commit_text(ui.ctx());
            ui.ctx().request_repaint();
        }
    }

    fn render_history(&mut self) {
        if self.actions.is_empty() {
            self.rendered = self.base.clone();
        } else {
            let rendered = Rc::make_mut(&mut self.rendered);
            rendered.clone_from(&self.base);
            for action in &self.actions {
                action.rasterize(rendered, &self.base);
            }
        }
        self.texture = None;
    }

    pub fn recrop(&mut self, base: RgbaImage, offset: Vec2) {
        self.base = Rc::new(base);
        if let Some(entry) = &mut self.text_entry {
            entry.point += offset;
        }
        for action in self.actions.iter_mut().chain(self.redo.iter_mut()) {
            for point in &mut action.points {
                *point += offset;
            }
        }
        self.render_history();
    }

    pub fn undo(&mut self) {
        if !self.can_undo() {
            return;
        }
        if let Some(action) = self.actions.pop() {
            self.redo.push(action);
            self.render_history();
        }
    }

    pub fn redo(&mut self) {
        if !self.can_redo() {
            return;
        }
        if let Some(action) = self.redo.pop() {
            action.rasterize(Rc::make_mut(&mut self.rendered), &self.base);
            self.actions.push(action);
            self.texture = None;
        }
    }

    pub fn can_undo(&self) -> bool {
        self.draft.is_none() && !self.actions.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        self.draft.is_none() && !self.redo.is_empty()
    }

    fn finish_stroke(&mut self) {
        if let Some(action) = self.draft.take() {
            if action.tool == Tool::Eraser && !self.eraser_changed {
                return;
            }
            if action.tool != Tool::Eraser {
                action.rasterize(Rc::make_mut(&mut self.rendered), &self.base);
                self.texture = None;
            }
            self.actions.push(action);
            self.redo.clear();
        }
    }

    fn erase_segment(&mut self, start: Pos2, end: Pos2, radius: i32) {
        if Rc::ptr_eq(&self.rendered, &self.base) {
            return;
        }
        let size = self.rendered.dimensions();
        let mut dirty = None;
        let rendered = Rc::make_mut(&mut self.rendered);
        stroke_pixels(start, end, radius, size, |x, y| {
            let original = self.base.get_pixel(x, y);
            let pixel = rendered.get_pixel_mut(x, y);
            if pixel != original {
                *pixel = *original;
                let (left, top, right, bottom) = dirty.unwrap_or((x, y, x, y));
                dirty = Some((left.min(x), top.min(y), right.max(x), bottom.max(y)));
            }
        });
        let Some((left, top, right, bottom)) = dirty else {
            return;
        };
        self.eraser_changed = true;
        if let Some(texture) = &mut self.texture {
            if texture.size() == [size.0 as usize, size.1 as usize] {
                let patch = image::imageops::crop_imm(
                    self.rendered.as_ref(),
                    left,
                    top,
                    right - left + 1,
                    bottom - top + 1,
                )
                .to_image();
                texture.set_partial(
                    [left as usize, top as usize],
                    egui::ColorImage::from_rgba_unmultiplied(
                        [patch.width() as usize, patch.height() as usize],
                        patch.as_raw(),
                    ),
                    egui::TextureOptions::LINEAR,
                );
                return;
            }
        }
        self.texture = None;
    }

    pub fn canvas(&mut self, ui: &mut egui::Ui) {
        let size = egui::vec2(self.rendered.width() as f32, self.rendered.height() as f32);
        let available = ui.available_size().max(Vec2::splat(1.0));
        let scale = (available.x / size.x).min(available.y / size.y);
        let area = ui.allocate_space(available).1;
        let rect = Rect::from_center_size(area.center(), size * scale);
        self.draw_on(ui, rect, true);
    }

    pub fn draw_on(&mut self, ui: &mut egui::Ui, rect: Rect, interactive: bool) {
        let size = egui::vec2(self.rendered.width() as f32, self.rendered.height() as f32);
        let response = ui.interact(
            rect,
            ui.id().with("image-canvas"),
            egui::Sense::click_and_drag(),
        );
        let (pressed, down, pos) = ui.input(|input| {
            let pressed = input.events.iter().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } => Some(*pos),
                _ => None,
            });
            (
                pressed,
                input.pointer.primary_down(),
                input.pointer.interact_pos(),
            )
        });
        let image_point = |pos: Pos2| {
            let local = (rect.clamp(pos) - rect.min) / rect.size() * size;
            Pos2::new(local.x.min(size.x - 1.0), local.y.min(size.y - 1.0))
        };
        if interactive && response.contains_pointer() {
            response.ctx.set_cursor_icon(if self.tool == Tool::Eraser {
                egui::CursorIcon::None
            } else if self.tool == Tool::Text {
                egui::CursorIcon::Text
            } else {
                egui::CursorIcon::Crosshair
            });
            if let Some(pos) = pressed.filter(|pos| rect.contains(*pos)) {
                let point = image_point(pos);
                if self.tool == Tool::Text {
                    let in_active_field = self.text_entry.as_ref().is_some_and(|entry| {
                        Self::text_rect(entry, rect, size, self.width).contains(pos)
                    });
                    if !in_active_field {
                        self.commit_text(ui.ctx());
                        self.text_entry = Some(TextEntry {
                            point,
                            value: String::new(),
                            needs_focus: true,
                        });
                    }
                } else {
                    self.start_stroke(point);
                }
                if let Some(radius) = self
                    .draft
                    .as_ref()
                    .filter(|draft| draft.tool == Tool::Eraser)
                    .map(|draft| draft.radius() * 2)
                {
                    self.erase_segment(point, point, radius);
                }
            }
        }
        if let (Some(action), Some(pos)) = (&mut self.draft, pos) {
            if !matches!(action.tool, Tool::Text | Tool::Number) {
                let next = image_point(pos);
                let last = action.endpoints().1;
                action.add_point(next);
                if action.tool == Tool::Eraser && last != next {
                    let radius = action.radius() * 2;
                    self.erase_segment(last, next, radius);
                }
            }
        }
        if !down {
            self.finish_stroke();
        }

        let texture = self
            .texture
            .get_or_insert_with(|| load_preview(ui.ctx(), "capture-editor", &self.rendered));
        let painter = ui.painter().with_clip_rect(rect);
        painter.image(texture.id(), rect, uv_rect(), Color32::WHITE);
        if let Some(action) = &self.draft {
            action.preview(&painter, rect, size);
        }
        self.show_text_entry(ui, rect, size);
    }

    fn start_stroke(&mut self, point: Pos2) {
        if self.tool == Tool::Picker {
            let [r, g, b, _] = self.rendered.get_pixel(point.x as u32, point.y as u32).0;
            self.color = Color32::from_rgb(r, g, b);
            self.tool = Tool::Pen;
            return;
        }
        let label = match self.tool {
            Tool::Text => return,
            Tool::Number => (1 + self
                .actions
                .iter()
                .filter(|action| action.tool == Tool::Number)
                .count())
            .to_string(),
            _ => String::new(),
        };
        let width = if self.tool == Tool::Highlight {
            self.width * 3
        } else {
            self.width
        };
        self.eraser_changed = false;
        self.draft = Some(Action {
            tool: self.tool,
            color: self.color,
            width,
            points: vec![point],
            label,
        });
    }
}

pub fn uv_rect() -> Rect {
    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
}

pub fn load_preview(ctx: &egui::Context, name: &str, image: &RgbaImage) -> TextureHandle {
    load_scaled_preview(ctx, name, image, 8192)
}

pub fn load_scaled_preview(
    ctx: &egui::Context,
    name: &str,
    image: &RgbaImage,
    max_side: u32,
) -> TextureHandle {
    let limit = (ctx.input(|input| input.max_texture_side).max(1) as u32).min(max_side);
    let size = image.width().max(image.height());
    let scaled;
    let image = if size > limit {
        let ratio = limit as f64 / size as f64;
        scaled = image::imageops::resize(
            image,
            (image.width() as f64 * ratio).round().max(1.0) as u32,
            (image.height() as f64 * ratio).round().max(1.0) as u32,
            image::imageops::FilterType::Triangle,
        );
        &scaled
    } else {
        image
    };
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ),
        egui::TextureOptions::LINEAR,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_opens_where_clicked_and_is_baked_only_after_enter() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 90.0));
        let base = RgbaImage::from_pixel(200, 90, Rgba([13, 18, 24, 255]));
        let mut editor = Editor::new(base);
        editor.tool = Tool::Text;
        let frame = |editor: &mut Editor, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::none())
                        .show(ctx, |ui| {
                            editor.draw_on(ui, rect, true);
                        });
                },
            )
        };
        let point = Pos2::new(38.0, 26.0);
        let click = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(&mut editor, vec![egui::Event::PointerMoved(point)]);
        let _ = frame(&mut editor, vec![click(true)]);
        let _ = frame(&mut editor, vec![click(false)]);
        let live = frame(&mut editor, vec![egui::Event::Text("Ölçü".into())]);
        let entry = editor
            .text_entry
            .as_ref()
            .expect("focused text at the image");
        assert!(entry.point.distance(point) < 0.001);
        assert_eq!(entry.value, "Ölçü");
        assert!(live.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) => text.galley.text() == "Ölçü",
            _ => false,
        }));
        assert!(Rc::ptr_eq(&editor.rendered, &editor.base));

        let _ = frame(
            &mut editor,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(editor.text_entry.is_none());
        assert_ne!(editor.rendered, editor.base);
        editor.undo();
        assert!(Rc::ptr_eq(&editor.rendered, &editor.base));
    }

    #[test]
    fn eraser_updates_pixels_while_held_and_undo_restores_the_whole_gesture() {
        let base = RgbaImage::from_pixel(100, 60, Rgba([18, 27, 35, 255]));
        let mut editor = Editor::new(base);
        editor.tool = Tool::Line;
        editor.start_stroke(Pos2::new(12.0, 24.0));
        editor
            .draft
            .as_mut()
            .unwrap()
            .add_point(Pos2::new(88.0, 24.0));
        editor.finish_stroke();
        let before = editor.rendered.clone();
        editor.tool = Tool::Eraser;

        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 60.0));
        let frame = |editor: &mut Editor, events| {
            let input = egui::RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::none())
                    .show(ctx, |ui| {
                        editor.draw_on(ui, rect, true);
                    });
            })
        };
        let start = Pos2::new(35.0, 24.0);
        let end = Pos2::new(65.0, 24.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(&mut editor, vec![egui::Event::PointerMoved(start)]);
        let _ = frame(&mut editor, vec![button(start, true)]);
        let update = frame(&mut editor, vec![egui::Event::PointerMoved(end)]);
        assert!(editor.draft.is_some(), "the mouse button is still held");
        assert_eq!(
            editor.rendered.get_pixel(50, 24),
            editor.base.get_pixel(50, 24)
        );
        assert_eq!(editor.rendered.get_pixel(80, 24), before.get_pixel(80, 24));
        assert!(update
            .textures_delta
            .set
            .iter()
            .any(|(_, delta)| delta.pos.is_some()));

        let _ = frame(&mut editor, vec![button(end, false)]);
        assert!(editor.draft.is_none());
        let erased = editor.rendered.clone();
        editor.undo();
        assert_eq!(editor.rendered, before);
        editor.redo();
        assert_eq!(editor.rendered, erased);
    }

    #[test]
    fn resize_preserves_annotation_and_history() {
        let base = RgbaImage::from_pixel(50, 40, Rgba([14, 21, 31, 255]));
        let mut editor = Editor::new(base);
        editor.tool = Tool::Arrow;
        editor.start_stroke(Pos2::new(10.0, 15.0));
        editor
            .draft
            .as_mut()
            .unwrap()
            .add_point(Pos2::new(35.0, 15.0));
        editor.finish_stroke();
        let arrow = editor.rendered.get_pixel(10, 15).0;
        assert_ne!(arrow, editor.base.get_pixel(10, 15).0);
        let larger = RgbaImage::from_pixel(58, 47, Rgba([14, 21, 31, 255]));
        editor.recrop(larger, Vec2::new(8.0, 7.0));
        assert_eq!(editor.rendered.get_pixel(18, 22).0, arrow);
        editor.undo();
        assert_eq!(editor.rendered, editor.base);
        editor.redo();
        assert_eq!(editor.rendered.get_pixel(18, 22).0, arrow);
    }

    #[test]
    fn mosaic_and_turkish_text_are_drawn_into_output() {
        let base = RgbaImage::from_fn(110, 50, |x, _| Rgba([x as u8, 15, 45, 255]));
        let mut editor = Editor::new(base);
        editor.tool = Tool::Pixelate;
        editor.start_stroke(Pos2::new(1.0, 1.0));
        editor
            .draft
            .as_mut()
            .unwrap()
            .add_point(Pos2::new(19.0, 20.0));
        editor.finish_stroke();
        assert_eq!(
            editor.rendered.get_pixel(1, 1),
            editor.rendered.get_pixel(8, 8)
        );
        assert_eq!(
            editor.rendered.get_pixel(25, 2),
            editor.base.get_pixel(25, 2)
        );

        editor.tool = Tool::Text;
        editor.text_entry = Some(TextEntry {
            point: Pos2::new(28.0, 1.0),
            value: "Ölçü".into(),
            needs_focus: false,
        });
        editor.commit_text(&egui::Context::default());
        editor.finish_stroke();
        assert!((28..100).any(
            |x| (0..30).any(|y| editor.rendered.get_pixel(x, y) != editor.base.get_pixel(x, y))
        ));
    }
}
