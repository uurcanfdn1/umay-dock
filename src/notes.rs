use super::*;
use std::{
    cell::{Ref, RefCell},
    io::Write,
    ops::Range,
};

const X: f32 = 31.;
const Y: f32 = 84.;
const WIDTH: f32 = 698.;
const HEIGHT: f32 = 279.;
const PADDING: f32 = 13.;
const TEXT_WIDTH: f32 = WIDTH - 2. * PADDING;
const LIMIT: usize = 12_000;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    bold: bool,
    italic: bool,
    size: u8,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            size: 14,
        }
    }
}

impl Style {
    fn size(self) -> u8 {
        self.size.clamp(12, 24)
    }
    fn row(self) -> f32 {
        f32::from(self.size()) + 6.
    }
    fn visible(self) -> usize {
        ((HEIGHT - 18.) / self.row()) as usize
    }
}

struct NoteFont {
    font: *mut GpFont,
    format: *mut GpStringFormat,
}

impl NoteFont {
    unsafe fn new(style: Style) -> Self {
        let mut family = null_mut();
        let mut font = null_mut();
        let mut format = null_mut();
        GdipCreateFontFamilyFromName(wide("Segoe UI").as_ptr(), null_mut(), &mut family);
        GdipCreateFont(
            family,
            f32::from(style.size()),
            i32::from(style.bold) | i32::from(style.italic) * 2,
            UnitPixel,
            &mut font,
        );
        GdipDeleteFontFamily(family);
        GdipStringFormatGetGenericTypographic(&mut format);
        GdipSetStringFormatFlags(
            format,
            StringFormatFlagsNoWrap
                | StringFormatFlagsMeasureTrailingSpaces
                | StringFormatFlagsNoClip,
        );
        Self { font, format }
    }

    unsafe fn width(&self, c: &Canvas, text: &str) -> f32 {
        if text.is_empty() {
            return 0.;
        }
        let text: Vec<_> = text.encode_utf16().collect();
        let mut measured = RectF::default();
        GdipMeasureString(
            c.g,
            text.as_ptr(),
            text.len() as i32,
            self.font,
            &RectF {
                X: 0.,
                Y: 0.,
                Width: 0.,
                Height: 0.,
            },
            self.format,
            &mut measured,
            null_mut(),
            null_mut(),
        );
        measured.Width
    }

    unsafe fn draw(&self, c: &Canvas, text: &str, x: f32, y: f32, color: u32) {
        if text.is_empty() {
            return;
        }
        let text: Vec<_> = text.encode_utf16().collect();
        let mut brush = null_mut();
        GdipCreateSolidFill(color, &mut brush);
        GdipDrawString(
            c.g,
            text.as_ptr(),
            text.len() as i32,
            self.font,
            &RectF {
                X: x,
                Y: y,
                Width: 0.,
                Height: 0.,
            },
            self.format,
            brush.cast(),
        );
        GdipDeleteBrush(brush.cast());
    }
}

impl Drop for NoteFont {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteFont(self.font);
            GdipDeleteStringFormat(self.format);
        }
    }
}

#[derive(Default)]
pub struct Notes {
    edit: search_edit::Edit,
    layout: RefCell<Option<RowLayout>>,
    offset: usize,
    status: &'static str,
    confirm_clear: bool,
    drag_anchor: Option<usize>,
}

struct RowLayout {
    text: String,
    style: Style,
    rows: Vec<Range<usize>>,
}

fn lines(text: &str, measure: impl Fn(&str) -> f32) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut base = 0;
    for paragraph in text.split('\n') {
        let ends: Vec<_> = paragraph
            .char_indices()
            .map(|(i, ch)| i + ch.len_utf8())
            .collect();
        let mut start = 0;
        let mut first = 0;
        while first < ends.len() {
            let mut count = 1;
            while first + count < ends.len()
                && measure(&paragraph[start..ends[first + count - 1]]) <= TEXT_WIDTH
            {
                count = (count * 2).min(ends.len() - first);
            }
            let fit = ends[first..first + count]
                .partition_point(|&end| measure(&paragraph[start..end]) <= TEXT_WIDTH)
                .max(1);
            let mut end = ends[first + fit - 1];
            if end < paragraph.len() {
                if let Some((at, ch)) = paragraph[start..end]
                    .char_indices()
                    .rfind(|(at, ch)| *at > 0 && ch.is_whitespace())
                {
                    end = start + at + ch.len_utf8();
                }
            }
            rows.push(base + start..base + end);
            start = end;
            first += ends[first..].partition_point(|&offset| offset <= end);
        }
        if paragraph.is_empty() {
            rows.push(base..base);
        }
        base += paragraph.len() + 1;
    }
    rows
}

impl Notes {
    fn layout(&self, text: &str, style: Style) -> Ref<'_, [Range<usize>]> {
        let outdated = self
            .layout
            .borrow()
            .as_ref()
            .is_none_or(|layout| layout.text != text || layout.style != style);
        if outdated {
            let rows = unsafe {
                let canvas = Canvas::new(1, 1, 1.);
                let font = NoteFont::new(style);
                lines(text, |row| font.width(&canvas, row))
            };
            *self.layout.borrow_mut() = Some(RowLayout {
                text: text.to_owned(),
                style,
                rows,
            });
        }
        Ref::map(self.layout.borrow(), |layout| {
            layout.as_ref().unwrap().rows.as_slice()
        })
    }

    fn row(&self, rows: &[Range<usize>]) -> usize {
        rows.partition_point(|row| row.start <= self.edit.cursor())
            .saturating_sub(1)
    }

    fn follow(&mut self, text: &str, style: Style) {
        let row = self.row(&self.layout(text, style));
        self.offset = self
            .offset
            .min(row)
            .max((row + 1).saturating_sub(style.visible()));
    }

    pub fn open(&mut self, text: &str, style: Style) {
        self.edit.position(text.len());
        self.confirm_clear = false;
        self.follow(text, style);
    }

    pub fn scroll(&mut self, text: &str, style: Style, down: bool) {
        if down {
            let max_offset = self
                .layout(text, style)
                .len()
                .saturating_sub(style.visible());
            self.offset = (self.offset + 3).min(max_offset);
        } else {
            self.offset = self.offset.saturating_sub(3);
        }
    }

    pub unsafe fn key(&mut self, hwnd: HWND, text: &mut String, style: Style, key: u16) {
        let changed = if key == 0x56 && GetKeyState(VK_CONTROL as i32) < 0 {
            search_edit::paste_text(hwnd).is_some_and(|s| {
                self.edit.insert_text(
                    text,
                    &s.replace("\r\n", "\n").replace('\r', "\n"),
                    LIMIT,
                    true,
                )
            })
        } else if matches!(key, VK_UP | VK_DOWN) {
            let rows = self.layout(text, style);
            let from = self.row(&rows);
            let to = if key == VK_UP {
                from.saturating_sub(1)
            } else {
                (from + 1).min(rows.len() - 1)
            };
            let column = text[rows[from].start..self.edit.cursor().min(rows[from].end)]
                .chars()
                .count();
            let target = &rows[to];
            let position = text[target.clone()]
                .char_indices()
                .nth(column)
                .map_or(target.end, |(i, _)| target.start + i);
            drop(rows);
            self.edit.position(position);
            false
        } else {
            self.edit.key(text, hwnd, key, LIMIT).unwrap_or(false)
        };
        if changed {
            self.status = "";
            self.confirm_clear = false;
        }
        self.follow(text, style);
    }

    pub fn character(&mut self, text: &mut String, style: Style, key: usize) {
        let changed = match key {
            8 => self.edit.delete(text, true),
            10 | 13 => self.edit.insert_text(text, "\n", LIMIT, true),
            0x20..=0xffff => self.edit.character(text, key as u16, LIMIT),
            _ => false,
        };
        if changed {
            self.status = "";
            self.confirm_clear = false;
            self.follow(text, style);
        }
    }

    pub unsafe fn click(&mut self, text: &mut String, style: &mut Style, x: f32, y: f32) -> bool {
        if (44. ..74.).contains(&y) {
            match x {
                x if (449. ..519.).contains(&x) => style.bold = !style.bold,
                x if (525. ..595.).contains(&x) => style.italic = !style.italic,
                x if (605. ..635.).contains(&x) => {
                    style.size = style.size().saturating_sub(2).max(12)
                }
                x if (699. ..729.).contains(&x) => style.size = (style.size() + 2).min(24),
                _ => return false,
            }
            self.status = "";
            self.confirm_clear = false;
            self.follow(text, *style);
            return true;
        }
        if (375. ..411.).contains(&y) && !text.trim().is_empty() && (560. ..729.).contains(&x) {
            self.status = match export(text) {
                Ok(()) => "Not masaüstüne .txt olarak kaydedildi.",
                Err(_) => "Not masaüstüne kaydedilemedi.",
            };
            self.confirm_clear = false;
        } else if (375. ..411.).contains(&y) && !text.is_empty() && (401. ..550.).contains(&x) {
            if self.confirm_clear {
                text.clear();
                self.open(text, *style);
                self.status = "Not silindi.";
                return true;
            } else {
                self.confirm_clear = true;
            }
        } else if (X..X + WIDTH).contains(&x) && (Y..Y + HEIGHT).contains(&y) {
            self.confirm_clear = false;
            let position = self.position_at(text, *style, x, y);
            self.edit.position(position);
            self.drag_anchor = Some(self.edit.cursor());
            self.follow(text, *style);
        }
        false
    }

    pub fn selecting(&self) -> bool {
        self.drag_anchor.is_some()
    }

    pub fn end_selection(&mut self) {
        self.drag_anchor = None;
    }

    pub unsafe fn drag(&mut self, text: &str, style: Style, x: f32, y: f32) {
        let Some(anchor) = self.drag_anchor else {
            return;
        };
        if y < Y {
            self.offset = self.offset.saturating_sub(1);
        }
        if y >= Y + HEIGHT {
            let max_offset = self
                .layout(text, style)
                .len()
                .saturating_sub(style.visible());
            self.offset = (self.offset + 1).min(max_offset);
        }
        let position = self.position_at(text, style, x, y);
        self.edit.select_to(anchor, position);
    }

    unsafe fn position_at(&self, text: &str, style: Style, x: f32, y: f32) -> usize {
        let c = Canvas::new(1, 1, 1.);
        let font = NoteFont::new(style);
        let rows = self.layout(text, style);
        let row = (((y - Y - 9.).max(0.) / style.row()) as usize).min(style.visible() - 1);
        let range = &rows[(self.offset + row).min(rows.len() - 1)];
        let row = &text[range.clone()];
        let mut left = 0.;
        for (i, ch) in row.char_indices() {
            let right = font.width(&c, &row[..i + ch.len_utf8()]);
            if x - (X + PADDING) < (left + right) / 2. {
                return range.start + i;
            }
            left = right;
        }
        range.end
    }

    pub unsafe fn draw(&self, c: &Canvas, bg: u32, accent: u32, text: &str, style: Style) {
        let fg = theme::foreground(bg);
        let soft = theme::muted(bg);
        c.heavy_text_line("Not", X, 48., WIDTH, 20., fg, false);
        for (label, x, width, active) in [
            ("Kalın", 449., 70., style.bold),
            ("İtalik", 525., 70., style.italic),
            ("−", 605., 30., false),
            ("+", 699., 30., false),
        ] {
            let fill = if active {
                theme::alpha(accent, 125)
            } else {
                theme::alpha(fg, 22)
            };
            c.rect(x, 44., width, 30., 8., fill);
            c.centered_text_line(label, x, 50., width, 13., fg, active);
        }
        c.centered_text_line(
            &format!("{} px", style.size()),
            635.,
            50.,
            64.,
            13.,
            soft,
            false,
        );
        c.rect(X, Y, WIDTH, HEIGHT, 13., theme::alpha(fg, 16));
        c.focus_outline(X, Y, WIDTH, HEIGHT, 13., theme::alpha(fg, 48));
        let font = NoteFont::new(style);
        let rows = self.layout(text, style);
        let caret = self.row(&rows);
        let selection = self.edit.selected_range();
        for (row, range) in rows
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(style.visible())
        {
            let x = X + PADDING;
            let y = Y + 9. + (row - self.offset) as f32 * style.row();
            let at = |index| x + font.width(c, &text[range.start..index]).min(TEXT_WIDTH);
            let left = text
                .floor_char_boundary(selection.start.min(text.len()))
                .max(range.start);
            let right = text.floor_char_boundary(selection.end.min(range.end));
            if left < right {
                let start = at(left);
                let end = at(right);
                c.rect(
                    start,
                    y,
                    end - start,
                    style.row() - 2.,
                    2.,
                    theme::alpha(accent, 105),
                );
            }
            font.draw(c, &text[range.clone()], x, y, fg);
            if row == caret {
                let cursor = text.floor_char_boundary(self.edit.cursor().min(range.end));
                let cursor = at(cursor);
                c.line(cursor, y + 1., cursor, y + style.row() - 2., 1.2, accent);
            }
        }
        if text.is_empty() {
            c.text_line(
                "Notunu buraya yaz…",
                X + 18.,
                Y + 9.,
                WIDTH - 36.,
                14.,
                soft,
                false,
            );
        }
        c.text_line(self.status, X, 386., 355., 13., soft, false);
        for (label, x, w, primary, enabled) in [
            (
                if self.confirm_clear {
                    "Silmeyi onayla"
                } else {
                    "Tamamını sil"
                },
                401.,
                149.,
                false,
                !text.is_empty(),
            ),
            ("Notu kaydet", 560., 169., true, !text.trim().is_empty()),
        ] {
            let fill = if primary && enabled {
                accent
            } else {
                theme::alpha(fg, 21)
            };
            c.rect(x, 375., w, 36., 10., fill);
            let ink = if !enabled {
                soft
            } else if primary {
                theme::foreground(accent)
            } else {
                fg
            };
            c.centered_text_line(label, x, 383., w, 14., ink, true);
        }
    }
}

fn export_content(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

fn export(text: &str) -> std::io::Result<()> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
    };
    let desktop = unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)
            .map_err(std::io::Error::other)?;
        let result = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        PathBuf::from(result.map_err(std::io::Error::other)?)
    };
    let content = export_content(text);
    for index in 1..=1000 {
        let name = if index == 1 {
            "Umay Not.txt".to_owned()
        } else {
            format!("Umay Not ({index}).txt")
        };
        let path = desktop.join(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                let result = file.write_all(content.as_bytes());
                if result.is_err() {
                    drop(file);
                    let _ = std::fs::remove_file(path);
                }
                return result;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::other("No available note filename"))
}

impl App {
    pub unsafe fn drag_note_selection(&mut self, hwnd: HWND, x: f32, y: f32, end: bool) -> bool {
        let Some(i) = self.notes_surface(hwnd) else {
            return false;
        };
        let surface = &mut self.surfaces[i];
        if !surface.notes.selecting() {
            return false;
        }
        let dpi = surface.monitor.scale;
        let width = (surface.monitor.rect.right - surface.monitor.rect.left) as f32 / dpi;
        let layout = surface.monitor.notch_layout(&self.config, NotchView::Notes);
        let (x, y) = layout.point(width, self.config.bar_height, x / dpi, y / dpi);
        surface
            .notes
            .drag(&self.config.note_text, self.config.note_style, x, y);
        if end {
            surface.notes.end_selection();
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
        }
        self.draw_top(i);
        true
    }
    pub fn notes_surface(&self, hwnd: HWND) -> Option<usize> {
        self.surfaces
            .iter()
            .position(|s| s.top == hwnd && s.expanded && s.notch_tab == Some(NotchView::Notes))
    }
    pub unsafe fn persist_note(&mut self) {
        if self.note_dirty && self.config.save() {
            self.note_dirty = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_wrap_uses_measured_width_and_keeps_blank_lines() {
        let text = format!("{}\n\nson\n", "ı".repeat(100));
        let narrow = lines(&text, |row| row.chars().count() as f32 * 6.);
        assert_eq!(narrow.len(), 4);
        assert_eq!(&text[narrow[0].clone()], "ı".repeat(100));
        assert!(narrow[1].is_empty() && narrow[3].is_empty());
        let wide = lines(&text, |row| row.chars().count() as f32 * 13.);
        assert_eq!(text[wide[0].clone()].chars().count(), 51);
        assert_eq!(text[wide[1].clone()].chars().count(), 49);
    }

    #[test]
    fn note_uses_native_text_width_and_enter_inserts_real_line_breaks() {
        unsafe {
            let mut token = 0;
            let startup = GdiplusStartupInput {
                GdiplusVersion: 1,
                ..zeroed()
            };
            assert_eq!(GdiplusStartup(&mut token, &startup, null_mut()), 0);
            {
                let style = Style::default();
                let canvas = Canvas::new(1, 1, 1.);
                let font = NoteFont::new(style);
                assert!(font.width(&canvas, "WWWW") > font.width(&canvas, "iiii"));
                assert!(font.width(&canvas, "not ") > font.width(&canvas, "not"));
                let mut panel = Notes::default();
                let mut text = String::new();
                for ch in [b'a', 13, 10, b'b'] {
                    panel.character(&mut text, style, usize::from(ch));
                }
                assert_eq!(export_content(&text), "a\r\n\r\nb");
            }
            GdiplusShutdown(token);
        }
    }

    #[test]
    fn text_export_preserves_explicit_line_breaks_and_unicode() {
        let text = "Çağrı\r\n\r\n{not}\\\n😀\rson\n";
        assert_eq!(
            export_content(text),
            "Çağrı\r\n\r\n{not}\\\r\n😀\r\nson\r\n"
        );
    }
}
