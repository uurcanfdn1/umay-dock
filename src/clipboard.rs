use super::*;
use std::sync::mpsc;
use windows::{
    ApplicationModel::DataTransfer::{
        Clipboard, ClipboardHistoryItem, ClipboardHistoryItemsResultStatus,
        SetHistoryItemAsContentStatus, StandardDataFormats,
    },
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
        BitmapTransform, ColorManagementMode, ExifOrientationMode,
    },
    Storage::Streams::{DataReader, IRandomAccessStream, IRandomAccessStreamWithContentType},
    Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
    Win32::System::Ole::{CF_BITMAP, CF_UNICODETEXT},
};
use windows_sys::Win32::System::{
    DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard, SetClipboardData,
    },
    Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
};

const WIDTH: f32 = hover::WIDE_NOTCH_WIDTH;
const ROWS: usize = 5;
const TOP: f32 = 90.;
const STEP: f32 = 56.;
const LEFT: f32 = 24.;
const RIGHT: f32 = WIDTH - LEFT;
const CONTENT_WIDTH: f32 = RIGHT - LEFT;
const INSPECT_X: f32 = RIGHT - 111.;
const IMAGE_HEIGHT: f32 = 288.;
const FOOTER: f32 = 390.;
const DETAIL_LINES: usize = 12;

fn list_hit(offset: usize, count: usize, x: f32, y: f32) -> Option<(usize, bool)> {
    if !(LEFT..RIGHT).contains(&x) || !(TOP..TOP + STEP * ROWS as f32).contains(&y) {
        return None;
    }
    let index = offset + ((y - TOP) / STEP) as usize;
    (index < count && (y - TOP) % STEP < STEP - 4.).then_some((index, x >= INSPECT_X))
}

enum Content {
    Text(String),
    Image,
}

enum History {
    Disabled,
    Unavailable,
    Items(Vec<(ClipboardHistoryItem, Content)>),
}

struct Row {
    item: ClipboardHistoryItem,
    id: String,
    label: String,
    image: Option<Artwork>,
    thumbnail_attempted: bool,
    content: Content,
}

struct Thumbnail {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

struct Detail {
    index: usize,
    offset: usize,
    lines: Vec<String>,
    image: Option<Artwork>,
    zoom: u32,
    anchor: (f32, f32),
    contrast: bool,
    request: Option<mpsc::Receiver<Option<Vec<u8>>>>,
}

unsafe fn draw_image(canvas: &Canvas, art: &Artwork, detail: &Detail) {
    let (mut w, mut h) = (0, 0);
    if GdipGetImageWidth(art.bitmap.cast(), &mut w) != 0
        || GdipGetImageHeight(art.bitmap.cast(), &mut h) != 0
        || w == 0
        || h == 0
    {
        return;
    }
    let (w, h) = (w as f32, h as f32);
    let scale = (CONTENT_WIDTH / w).min(IMAGE_HEIGHT / h) * detail.zoom as f32 / 100.;
    let (width, height) = (w * scale, h * scale);
    let x = LEFT
        + (CONTENT_WIDTH - width)
            * if width > CONTENT_WIDTH {
                detail.anchor.0
            } else {
                0.5
            };
    let y = TOP
        + (IMAGE_HEIGHT - height)
            * if height > IMAGE_HEIGHT {
                detail.anchor.1
            } else {
                0.5
            };
    let mut save = 0;
    GdipSaveGraphics(canvas.g, &mut save);
    GdipSetClipRect(
        canvas.g,
        LEFT,
        TOP,
        CONTENT_WIDTH,
        IMAGE_HEIGHT,
        CombineModeIntersect,
    );
    GdipSetInterpolationMode(canvas.g, InterpolationModeHighQualityBicubic);
    let mut attr = null_mut();
    if detail.contrast && GdipCreateImageAttributes(&mut attr) == 0 {
        let mut matrix = ColorMatrix::default();
        for channel in [0, 6, 12] {
            matrix.m[channel] = 2.8;
        }
        matrix.m[18] = 1.;
        matrix.m[24] = 1.;
        GdipSetImageAttributesColorMatrix(
            attr,
            ColorAdjustTypeBitmap,
            1,
            &matrix,
            null(),
            ColorMatrixFlagsDefault,
        );
    }
    GdipDrawImageRectRect(
        canvas.g,
        art.bitmap.cast(),
        x,
        y,
        width,
        height,
        0.,
        0.,
        w,
        h,
        UnitPixel,
        attr,
        0,
        null_mut(),
    );
    if !attr.is_null() {
        GdipDisposeImageAttributes(attr);
    }
    GdipRestoreGraphics(canvas.g, save);
}

#[derive(Default)]
pub struct Pane {
    request: Option<mpsc::Receiver<History>>,
    thumbnails: Option<mpsc::Receiver<(String, Option<Thumbnail>)>>,
    entries: Vec<Row>,
    detail: Option<Detail>,
    message: &'static str,
    feedback: &'static str,
    clear: clear_list::ClearList,
    offset: usize,
    sequence: u32,
    next: u64,
}

fn image_stream(item: &ClipboardHistoryItem) -> Option<IRandomAccessStreamWithContentType> {
    item.Content()
        .ok()?
        .GetBitmapAsync()
        .ok()?
        .join()
        .ok()?
        .OpenReadAsync()
        .ok()?
        .join()
        .ok()
}

fn image_data(item: &ClipboardHistoryItem) -> Option<Vec<u8>> {
    let stream = image_stream(item)?;
    let count = u32::try_from(stream.Size().ok()?).ok()?;
    if count == 0 || count > 96 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    if reader.LoadAsync(count).ok()?.join().ok()? != count {
        return None;
    }
    let mut bytes = vec![0; count as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

fn decode_thumbnail(stream: impl windows::core::Param<IRandomAccessStream>) -> Option<Thumbnail> {
    let decoder = BitmapDecoder::CreateAsync(stream).ok()?.join().ok()?;
    let (width, height) = (decoder.PixelWidth().ok()?, decoder.PixelHeight().ok()?);
    let longest = width.max(height);
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 64 * 1024 * 1024 {
        return None;
    }
    let side = longest.min(80);
    let width = (width * side / longest).max(1);
    let height = (height * side / longest).max(1);
    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(width).ok()?;
    transform.SetScaledHeight(height).ok()?;
    transform
        .SetInterpolationMode(BitmapInterpolationMode::Fant)
        .ok()?;
    let pixels = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?
        .join()
        .ok()?
        .DetachPixelData()
        .ok()?
        .to_vec();
    Some(Thumbnail {
        width,
        height,
        pixels,
    })
}

fn detail_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut width = 0;
        for ch in paragraph.trim_end_matches('\r').chars() {
            let cells = if ch.len_utf8() >= 3 { 2 } else { 1 };
            if width + cells > 68 {
                lines.push(std::mem::take(&mut line));
                width = 0;
            }
            line.push(ch);
            width += cells;
        }
        lines.push(line);
    }
    lines
}

unsafe fn transfer_clipboard(hwnd: HWND, format: u32, handle: HANDLE) -> bool {
    if OpenClipboard(hwnd) == 0 {
        return false;
    }
    let copied = EmptyClipboard() != 0 && !SetClipboardData(format, handle).is_null();
    CloseClipboard();
    copied
}

pub(crate) unsafe fn copy_text(hwnd: HWND, text: &str) -> bool {
    let text = wide(text);
    let memory = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(text.as_slice()));
    if memory.is_null() {
        return false;
    }
    let buffer = GlobalLock(memory);
    if !buffer.is_null() {
        std::ptr::copy_nonoverlapping(text.as_ptr(), buffer.cast(), text.len());
        GlobalUnlock(memory);
        if transfer_clipboard(hwnd, CF_UNICODETEXT.0.into(), memory) {
            return true;
        }
    }
    windows_sys::Win32::Foundation::GlobalFree(memory);
    false
}

unsafe fn copy_image(hwnd: HWND, art: &Artwork) -> bool {
    let mut bitmap = null_mut();
    if GdipCreateHBITMAPFromBitmap(art.bitmap, &mut bitmap, 0) != 0 {
        return false;
    }
    if transfer_clipboard(hwnd, CF_BITMAP.0.into(), bitmap) {
        return true;
    }
    DeleteObject(bitmap);
    false
}

impl Pane {
    pub fn settings_hit(&self, x: f32, y: f32) -> bool {
        self.entries.is_empty() && (24. ..270.).contains(&x) && (112. ..143.).contains(&y)
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    unsafe fn poll_thumbnails(&mut self) -> bool {
        if let Some(request) = &self.thumbnails {
            match request.try_recv() {
                Ok((id, thumbnail)) => {
                    if let Some(row) = self.entries.iter_mut().find(|row| row.id == id) {
                        row.thumbnail_attempted = true;
                        row.image = thumbnail.and_then(|image| {
                            Artwork::from_premultiplied(image.width, image.height, image.pixels)
                        });
                        return row.image.is_some();
                    }
                    return false;
                }
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => self.thumbnails = None,
            }
        }
        let visible: Vec<_> = self
            .entries
            .iter_mut()
            .skip(self.offset)
            .take(ROWS)
            .filter(|row| matches!(row.content, Content::Image) && !row.thumbnail_attempted)
            .map(|row| {
                row.thumbnail_attempted = true;
                (row.id.clone(), row.item.clone())
            })
            .collect();
        if visible.is_empty() {
            return false;
        }
        let (send, receive) = mpsc::channel();
        if std::thread::Builder::new()
            .name("kenar-clipboard-thumbnails".into())
            .spawn(move || {
                let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                if initialized {
                    for (id, item) in visible {
                        let thumbnail =
                            image_stream(&item).and_then(|stream| decode_thumbnail(&stream));
                        if send.send((id, thumbnail)).is_err() {
                            break;
                        }
                    }
                    unsafe { CoUninitialize() };
                }
            })
            .is_ok()
        {
            self.thumbnails = Some(receive);
        }
        false
    }

    pub unsafe fn poll(&mut self, now: u64) -> bool {
        if let Some(detail) = &mut self.detail {
            let Some(request) = &detail.request else {
                return false;
            };
            let bytes = match request.try_recv() {
                Ok(bytes) => bytes,
                Err(mpsc::TryRecvError::Disconnected) => None,
                Err(mpsc::TryRecvError::Empty) => return false,
            };
            detail.request = None;
            detail.image = bytes.as_deref().and_then(|data| Artwork::decode(data));
            return true;
        }
        let thumbnails_changed = self.poll_thumbnails();
        if let Some(request) = &self.request {
            let result = match request.try_recv() {
                Ok(data) => data,
                Err(mpsc::TryRecvError::Disconnected) => History::Unavailable,
                Err(mpsc::TryRecvError::Empty) => return thumbnails_changed,
            };
            self.request = None;
            self.message = match result {
                History::Disabled => "Windows pano geçmişi kapalı.",
                History::Unavailable => "Windows pano geçmişine erişilemedi.",
                History::Items(items) => {
                    let mut thumbnails: std::collections::HashMap<_, _> = self
                        .entries
                        .drain(..)
                        .filter_map(|row| row.image.map(|image| (row.id, image)))
                        .collect();
                    self.entries = items
                        .into_iter()
                        .filter_map(|(item, content)| {
                            let id = item.Id().ok()?.to_string_lossy();
                            let label = match &content {
                                Content::Text(text) => {
                                    let label =
                                        text.split_whitespace().collect::<Vec<_>>().join(" ");
                                    shorten(&label, 220)
                                }
                                Content::Image => "Görsel".into(),
                            };
                            let image = thumbnails.remove(&id);
                            Some(Row {
                                item,
                                id,
                                label,
                                thumbnail_attempted: image.is_some(),
                                image,
                                content,
                            })
                        })
                        .collect();
                    self.offset = self.offset.min(self.entries.len().saturating_sub(ROWS));
                    "Pano geçmişi boş."
                }
            };
            return true;
        }
        let seq = GetClipboardSequenceNumber();
        if now < self.next && self.sequence == seq {
            return thumbnails_changed;
        }
        self.sequence = seq;
        self.next = now + 10000;
        self.message = "Pano okunuyor…";
        let Ok(operation) = Clipboard::GetHistoryItemsAsync() else {
            self.message = "Windows pano geçmişine erişilemedi.";
            return true;
        };
        let (send, receive) = mpsc::channel();
        self.request = std::thread::Builder::new()
            .name("kenar-clipboard".into())
            .spawn(move || {
                let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                let history = (|| {
                    let result = operation.join().ok()?;
                    match result.Status().ok()? {
                        ClipboardHistoryItemsResultStatus::ClipboardHistoryDisabled => {
                            Some(History::Disabled)
                        }
                        ClipboardHistoryItemsResultStatus::Success => {
                            let items = result.Items().ok()?;
                            let mut rows = Vec::new();
                            for index in 0..items.Size().ok()?.min(25) {
                                let Ok(item) = items.GetAt(index) else {
                                    continue;
                                };
                                let Ok(data) = item.Content() else { continue };
                                if data
                                    .Contains(&StandardDataFormats::Bitmap().ok()?)
                                    .unwrap_or(false)
                                {
                                    rows.push((item, Content::Image));
                                } else if let Ok(text) =
                                    data.GetTextAsync().and_then(|task| task.join())
                                {
                                    rows.push((item, Content::Text(text.to_string_lossy())));
                                }
                            }
                            Some(History::Items(rows))
                        }
                        _ => Some(History::Unavailable),
                    }
                })()
                .unwrap_or(History::Unavailable);
                let _ = send.send(history);
                if initialized {
                    unsafe { CoUninitialize() };
                }
            })
            .ok()
            .map(|_| receive);
        if self.request.is_none() {
            self.message = "Windows pano geçmişine erişilemedi.";
        }
        true
    }

    pub fn scroll(&mut self, delta: i16, x: f32, y: f32) {
        if let Some(detail) = &mut self.detail {
            if detail.image.is_some() {
                if (LEFT..RIGHT).contains(&x) && (TOP..TOP + IMAGE_HEIGHT).contains(&y) {
                    detail.zoom = if delta > 0 {
                        (detail.zoom + 25).min(300)
                    } else {
                        detail.zoom.saturating_sub(25).max(100)
                    };
                    detail.anchor = ((x - LEFT) / CONTENT_WIDTH, (y - TOP) / IMAGE_HEIGHT);
                }
                return;
            }
            detail.offset = if delta < 0 {
                (detail.offset + 3).min(detail.lines.len().saturating_sub(DETAIL_LINES))
            } else {
                detail.offset.saturating_sub(3)
            };
            return;
        }
        if delta < 0 {
            self.offset = (self.offset + 1).min(self.entries.len().saturating_sub(ROWS));
        } else {
            self.offset = self.offset.saturating_sub(1);
        }
    }

    unsafe fn inspect(&mut self, index: usize) {
        let row = &self.entries[index];
        let mut detail = Detail {
            index,
            offset: 0,
            lines: Vec::new(),
            image: None,
            zoom: 100,
            anchor: (0.5, 0.5),
            contrast: false,
            request: None,
        };
        match &row.content {
            Content::Text(text) => detail.lines = detail_lines(text),
            Content::Image => {
                let item = row.item.clone();
                let (send, receive) = mpsc::channel();
                if std::thread::Builder::new()
                    .name("kenar-clipboard-image".into())
                    .spawn(move || {
                        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok() {
                            let _ = send.send(image_data(&item));
                            unsafe { CoUninitialize() };
                        }
                    })
                    .is_ok()
                {
                    detail.request = Some(receive);
                }
            }
        }
        self.detail = Some(detail);
        self.feedback = "";
    }

    unsafe fn copy(&mut self, hwnd: HWND, index: usize) -> bool {
        let row = &self.entries[index];
        let copied = Clipboard::SetHistoryItemAsContent(&row.item).ok()
            == Some(SetHistoryItemAsContentStatus::Success)
            || match &row.content {
                Content::Text(text) => copy_text(hwnd, text),
                Content::Image => self
                    .detail
                    .as_ref()
                    .and_then(|detail| detail.image.as_ref())
                    .is_some_and(|art| copy_image(hwnd, art)),
            };
        if !copied && self.detail.is_none() && matches!(row.content, Content::Image) {
            self.inspect(index);
        }
        self.feedback = if copied {
            "Panoya alındı · Ctrl+V ile yapıştır"
        } else if self
            .detail
            .as_ref()
            .is_some_and(|detail| detail.request.is_some())
        {
            "Görsel hazır olduğunda Panoya al düğmesine bas"
        } else {
            "Bu öğe panoya alınamadı. Tekrar dene."
        };
        copied
    }

    pub unsafe fn select(&mut self, hwnd: HWND, x: f32, y: f32) -> bool {
        if let Some(detail) = &mut self.detail {
            if !(44. ..80.).contains(&y) {
                return false;
            }
            if (LEFT..124.).contains(&x) {
                self.detail = None;
                self.feedback = "";
            } else if (RIGHT - 132. ..RIGHT).contains(&x) {
                let index = detail.index;
                return self.copy(hwnd, index);
            } else if detail.image.is_some() && (268. ..430.).contains(&x) {
                detail.contrast = !detail.contrast;
            }
            return false;
        }
        match self.clear.click(x, y, !self.entries.is_empty()) {
            clear_list::Click::Clear => {
                let success = Clipboard::ClearHistory().unwrap_or(false);
                self.clear.completed(success);
                if success {
                    self.request = None;
                    self.thumbnails = None;
                    self.entries.clear();
                    self.offset = 0;
                    self.next = 0;
                    self.message = "Pano geçmişi yenileniyor…";
                    self.feedback = "";
                }
                return false;
            }
            clear_list::Click::Handled => return false,
            clear_list::Click::Miss => {}
        }
        let Some((index, inspect)) = list_hit(self.offset, self.entries.len(), x, y) else {
            return false;
        };
        if inspect {
            self.inspect(index);
            return false;
        }
        self.copy(hwnd, index)
    }

    pub unsafe fn draw(&self, canvas: &Canvas, surface: u32) {
        let fg = theme::foreground(surface);
        let row_color = theme::alpha(theme::mix(surface, fg, 0.09), 226);
        let button_color = theme::mix(surface, fg, 0.18);
        let active_color = theme::mix(surface, fg, 0.29);
        if let Some(detail) = &self.detail {
            canvas.rect(LEFT, 44., 100., 36., 8., button_color);
            canvas.text_line("‹ Liste", 36., 51., 80., 16., fg, true);
            canvas.rect(RIGHT - 132., 44., 132., 36., 8., button_color);
            canvas.text_line("Panoya al", RIGHT - 118., 51., 107., 16., fg, true);
            if let Some(image) = &detail.image {
                canvas.rect(
                    268.,
                    44.,
                    162.,
                    36.,
                    8.,
                    if detail.contrast {
                        active_color
                    } else {
                        button_color
                    },
                );
                canvas.text_line("Kontrastı artır", 282., 51., 138., 16., fg, true);
                draw_image(canvas, image, detail);
            } else if detail.lines.is_empty() {
                canvas.text_line(
                    if detail.request.is_some() {
                        "Görsel yükleniyor…"
                    } else {
                        "Görsel önizlenemedi."
                    },
                    LEFT,
                    TOP,
                    CONTENT_WIDTH,
                    17.,
                    fg,
                    false,
                );
            } else {
                for (n, line) in detail
                    .lines
                    .iter()
                    .skip(detail.offset)
                    .take(DETAIL_LINES)
                    .enumerate()
                {
                    canvas.text_line(
                        line,
                        LEFT,
                        TOP + n as f32 * 23.,
                        CONTENT_WIDTH,
                        17.,
                        fg,
                        false,
                    );
                }
            }
            let footer = if !self.feedback.is_empty() {
                self.feedback
            } else if detail.image.is_some() {
                "Yakınlaştırmak için tekerleği kullan"
            } else if detail.lines.len() > DETAIL_LINES {
                "Metnin devamı için kaydır"
            } else {
                "Panoya aldıktan sonra Ctrl+V ile yapıştır"
            };
            canvas.text_line(footer, LEFT, FOOTER, CONTENT_WIDTH - 88., 14., fg, false);
            if detail.image.is_some() {
                canvas.text_line(
                    &format!("%{}", detail.zoom),
                    RIGHT - 70.,
                    FOOTER,
                    70.,
                    14.,
                    fg,
                    true,
                );
            }
            return;
        }
        canvas.text_line("Pano", 24., 48., 250., 20., fg, true);
        self.clear.draw(
            canvas,
            surface,
            !self.entries.is_empty(),
            "Windows pano geçmişi temizlenir. Sabitlenenler kalır.",
        );
        let shortcut_x = if self.entries.is_empty() {
            RIGHT - 64.
        } else {
            RIGHT - 202.
        };
        canvas.text_line("Win+V", shortcut_x, 52., 57., 15., fg, true);
        if self.entries.is_empty() {
            canvas.text_line(
                if self.message.is_empty() {
                    "Pano okunuyor…"
                } else {
                    self.message
                },
                24.,
                87.,
                CONTENT_WIDTH,
                17.,
                fg,
                false,
            );
            canvas.text_line("Windows pano ayarları  ↗", 24., 117., 320., 16., fg, true);
        }
        for (n, row) in self.entries.iter().skip(self.offset).take(ROWS).enumerate() {
            let y = TOP + n as f32 * STEP;
            canvas.rect(LEFT, y, CONTENT_WIDTH, STEP - 4., 8., row_color);
            if let Some(image) = &row.image {
                let (mut width, mut height) = (0, 0);
                GdipGetImageWidth(image.bitmap.cast(), &mut width);
                GdipGetImageHeight(image.bitmap.cast(), &mut height);
                if width > 0 && height > 0 {
                    let scale = 40. / width.max(height) as f32;
                    let (w, h) = (width as f32 * scale, height as f32 * scale);
                    GdipDrawImageRect(
                        canvas.g,
                        image.bitmap.cast(),
                        52. - w / 2.,
                        y + 26. - h / 2.,
                        w,
                        h,
                    );
                }
            } else {
                canvas.glyph(
                    if matches!(row.content, Content::Image) {
                        "\u{EB9F}"
                    } else {
                        "\u{E8C8}"
                    },
                    38.,
                    y + 15.,
                    20.,
                    fg,
                );
            }
            canvas.text_line(&row.label, 84., y + 13., INSPECT_X - 97., 17., fg, false);
            canvas.rect(INSPECT_X, y + 8., 101., 36., 7., button_color);
            canvas.text_line("İncele", INSPECT_X + 13., y + 15., 82., 16., fg, true);
        }
        if !self.entries.is_empty() {
            let footer = if !self.feedback.is_empty() {
                self.feedback
            } else if self.entries.len() > ROWS {
                "Panoya almak için tıkla · Diğer öğeler için kaydır"
            } else {
                "Panoya almak için öğeye tıkla"
            };
            canvas.text_line(footer, LEFT, FOOTER, CONTENT_WIDTH, 14., fg, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_decodes_a_bitmap_larger_than_the_previous_limit() {
        use windows::{
            Graphics::Imaging::BitmapEncoder, Storage::Streams::InMemoryRandomAccessStream,
        };

        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
        {
            let stream = InMemoryRandomAccessStream::new().unwrap();
            let encoder =
                BitmapEncoder::CreateAsync(BitmapEncoder::BmpEncoderId().unwrap(), &stream)
                    .unwrap()
                    .join()
                    .unwrap();
            let source = vec![0x77; 1536 * 1024 * 4];
            encoder
                .SetPixelData(
                    BitmapPixelFormat::Bgra8,
                    BitmapAlphaMode::Ignore,
                    1536,
                    1024,
                    96.,
                    96.,
                    &source,
                )
                .unwrap();
            encoder.FlushAsync().unwrap().join().unwrap();
            assert!(stream.Size().unwrap() > 4 * 1024 * 1024);
            stream.Seek(0).unwrap();

            let thumbnail = decode_thumbnail(&stream).unwrap();
            assert_eq!((thumbnail.width, thumbnail.height), (80, 53));
            assert_eq!(thumbnail.pixels.len(), 80 * 53 * 4);
            assert_eq!(&thumbnail.pixels[..4], &[0x77, 0x77, 0x77, 0xff]);
        }
        unsafe { CoUninitialize() };
    }

    #[test]
    fn clipboard_row_and_inspect_button_point_to_the_same_scrolled_item() {
        assert_eq!(list_hit(3, 5, 95., TOP + STEP + 12.), Some((4, false)));
        assert_eq!(
            list_hit(3, 5, INSPECT_X + 12., TOP + STEP + 12.),
            Some((4, true))
        );
        assert_eq!(list_hit(3, 5, 95., TOP + STEP - 1.), None);
        assert_eq!(list_hit(3, 5, INSPECT_X + 12., TOP + STEP * 2. + 12.), None);
    }

    #[test]
    fn clipboard_detail_preserves_text_beyond_the_row_label() {
        let first = "Uzun bir satır 🌤 ".repeat(30);
        let lines = detail_lines(&format!("{first}\r\n\r\nSon satır"));
        assert_eq!(lines[..lines.len() - 2].concat(), first);
        assert_eq!(&lines[lines.len() - 2..], ["", "Son satır"]);
    }
}
