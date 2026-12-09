use super::*;
use std::ops::Range;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::{
    DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
    Memory::{GlobalLock, GlobalSize, GlobalUnlock},
};

#[derive(Default)]
pub struct Edit {
    cursor: usize,
    anchor: Option<usize>,
    high_surrogate: Option<u16>,
}

impl Edit {
    fn selection(&self) -> Range<usize> {
        let anchor = self.anchor.unwrap_or(self.cursor);
        anchor.min(self.cursor)..anchor.max(self.cursor)
    }

    pub fn selected<'a>(&self, text: &'a str) -> &'a str {
        &text[self.selection()]
    }

    pub fn select_all(&mut self, text: &str) {
        self.cursor = text.len();
        self.anchor = Some(0);
    }

    fn previous(&self, text: &str) -> usize {
        text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }
    fn next(&self, text: &str) -> usize {
        self.cursor + text[self.cursor..].chars().next().map_or(0, char::len_utf8)
    }

    pub fn move_key(&mut self, text: &str, key: u16, extend: bool) {
        let selection = self.selection();
        let old = self.cursor;
        self.cursor = match key {
            VK_HOME => 0,
            VK_END => text.len(),
            VK_LEFT if !extend && !selection.is_empty() => selection.start,
            VK_RIGHT if !extend && !selection.is_empty() => selection.end,
            VK_LEFT => self.previous(text),
            VK_RIGHT => self.next(text),
            _ => return,
        };
        if extend {
            self.anchor.get_or_insert(old);
        } else {
            self.anchor = None;
        }
        self.high_surrogate = None;
    }

    pub fn delete(&mut self, text: &mut String, backward: bool) -> bool {
        let mut range = self.selection();
        if range.is_empty() {
            range = if backward {
                self.previous(text)..self.cursor
            } else {
                self.cursor..self.next(text)
            };
        }
        self.high_surrogate = None;
        if range.is_empty() {
            return false;
        }
        self.cursor = range.start;
        self.anchor = None;
        text.replace_range(range, "");
        true
    }

    pub fn insert(&mut self, text: &mut String, input: &str, limit: usize) -> bool {
        self.insert_text(text, input, limit, false)
    }

    pub fn insert_text(
        &mut self,
        text: &mut String,
        input: &str,
        limit: usize,
        multiline: bool,
    ) -> bool {
        let range = self.selection();
        let remaining = text.chars().count() - text[range.clone()].chars().count();
        let value: String = input
            .chars()
            .filter(|c| !c.is_control() || (multiline && *c == '\n'))
            .take(limit.saturating_sub(remaining))
            .collect();
        if value.is_empty() {
            return false;
        }
        self.cursor = range.start + value.len();
        self.anchor = None;
        text.replace_range(range, &value);
        true
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn position(&mut self, cursor: usize) {
        self.cursor = cursor;
        self.anchor = None;
        self.high_surrogate = None;
    }
    pub fn select_to(&mut self, anchor: usize, cursor: usize) {
        self.position(cursor);
        self.anchor = Some(anchor);
    }
    pub fn selected_range(&self) -> Range<usize> {
        self.selection()
    }

    pub fn character(&mut self, text: &mut String, unit: u16, limit: usize) -> bool {
        if (0xd800..=0xdbff).contains(&unit) {
            self.high_surrogate = Some(unit);
            return false;
        }
        let high = self.high_surrogate.take();
        let ch = if (0xdc00..=0xdfff).contains(&unit) {
            high.and_then(|high| char::decode_utf16([high, unit]).next()?.ok())
        } else {
            char::from_u32(unit.into())
        };
        ch.is_some_and(|ch| self.insert(text, ch.encode_utf8(&mut [0; 4]), limit))
    }

    pub unsafe fn key(
        &mut self,
        text: &mut String,
        hwnd: HWND,
        key: u16,
        limit: usize,
    ) -> Option<bool> {
        let control = GetKeyState(VK_CONTROL as i32) < 0;
        Some(match key {
            VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
                self.move_key(text, key, GetKeyState(VK_SHIFT as i32) < 0);
                false
            }
            VK_DELETE => self.delete(text, false),
            0x41 if control => {
                self.select_all(text);
                false
            }
            0x56 if control => {
                paste_text(hwnd).is_some_and(|value| self.insert(text, &value, limit))
            }
            0x43 | 0x58 if control => {
                let selection = self.selected(text);
                !selection.is_empty()
                    && clipboard::copy_text(hwnd, selection)
                    && key == 0x58
                    && self.delete(text, false)
            }
            _ => return None,
        })
    }

    pub unsafe fn click(&mut self, canvas: &Canvas, text: &str, origin: f32, width: f32, x: f32) {
        self.click_styled(canvas, text, origin, width, x, 14., false);
    }

    pub unsafe fn click_styled(
        &mut self,
        canvas: &Canvas,
        text: &str,
        origin: f32,
        width: f32,
        x: f32,
        font_size: f32,
        bold: bool,
    ) {
        self.anchor = None;
        self.high_surrogate = None;
        let mut previous = 0;
        let mut previous_x = origin;
        for next in text.char_indices().map(|(i, c)| i + c.len_utf8()) {
            let next_x = canvas.caret_x_styled(&text[..next], origin, width, font_size, bold);
            if x < (previous_x + next_x) / 2. {
                self.cursor = previous;
                return;
            }
            previous = next;
            previous_x = next_x;
        }
        self.cursor = text.len();
    }

    pub unsafe fn paint(
        &self,
        canvas: &Canvas,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        color: u32,
        caret: bool,
    ) {
        self.paint_styled(canvas, text, x, y, width, color, caret, 14., false, 0.);
    }

    pub unsafe fn paint_styled(
        &self,
        canvas: &Canvas,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        color: u32,
        caret: bool,
        font_size: f32,
        bold: bool,
        end_caret_gap: f32,
    ) {
        let selection = self.selection();
        if !selection.is_empty() {
            let left = canvas.caret_x_styled(&text[..selection.start], x, width, font_size, bold);
            let right = canvas.caret_x_styled(&text[..selection.end], x, width, font_size, bold);
            if right > left {
                canvas.rect(left, y, right - left, font_size + 5., 2., theme::alpha(color, 58));
            }
        }
        if caret {
            let caret_x = canvas.caret_x_styled(&text[..self.cursor], x, width, font_size, bold)
                + if !text.is_empty() && self.cursor == text.len() {
                    end_caret_gap
                } else {
                    0.
                };
            let caret_x = caret_x.min(x + width);
            canvas.line(caret_x, y, caret_x, y + font_size + 5., 1.5, color);
        }
    }
}

pub unsafe fn paste_text(hwnd: HWND) -> Option<String> {
    if OpenClipboard(hwnd) == 0 {
        return None;
    }
    let handle = GetClipboardData(CF_UNICODETEXT.0.into());
    let mut result = None;
    if !handle.is_null() {
        let size = (GlobalSize(handle) / size_of::<u16>()).min(1024);
        let data = GlobalLock(handle).cast::<u16>();
        if !data.is_null() {
            let contents = std::slice::from_raw_parts(data, size);
            let len = contents
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(contents.len());
            result = Some(String::from_utf16_lossy(&contents[..len]));
            GlobalUnlock(handle);
        }
    }
    CloseClipboard();
    result
}

pub fn fold_search(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|&ch| ch != '\u{307}')
        .flat_map(|ch| match ch {
            'İ' | 'ı' => 'i'.to_lowercase(),
            _ => ch.to_lowercase(),
        })
        .collect()
}

pub fn encode_query_value(query: &str) -> String {
    use std::fmt::Write;

    let mut output = String::new();
    for byte in query.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            output.push(char::from(byte));
        } else {
            let _ = write!(output, "%{byte:02X}");
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_ignores_turkish_i_case_and_surrounding_spaces() {
        assert_eq!(fold_search(" İndirilenler "), "indirilenler");
        assert_eq!(fold_search("Kayıt"), fold_search("KAYIT"));
    }

    #[test]
    fn editing_preserves_unicode_boundaries_and_replaces_selection() {
        let mut edit = Edit::default();
        let mut text = String::new();
        assert!(edit.insert(&mut text, "ÇAĞ", 3));
        edit.move_key(&text, VK_LEFT, false);
        assert!(edit.delete(&mut text, true));
        assert!(edit.insert(&mut text, "Ö", 3));
        assert_eq!(text, "ÇÖĞ");
        edit.select_all(&text);
        assert!(edit.insert(&mut text, "İzmir", 4));
        assert_eq!(text, "İzmi");
    }
}
