use crate::tray_icons::TrayImage;
use std::{mem::zeroed, ptr::*};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Gdi::*, GdiPlus::*},
    UI::WindowsAndMessaging::*,
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_icon_keeps_its_transparency_and_opaque_black_artwork() {
        unsafe {
            let mut token = 0;
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                ..zeroed()
            };
            assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
            {
                let mut and_mask = [0xffu8; 32];
                for row in 4..12 {
                    and_mask[row * 2] = 0xf0;
                    and_mask[row * 2 + 1] = 0x0f;
                }
                let icon = CreateIcon(
                    null_mut(),
                    16,
                    16,
                    1,
                    1,
                    and_mask.as_ptr(),
                    [0u8; 32].as_ptr(),
                );
                let image = AppIcon::from_icon(icon).expect("valid dock icon");
                DestroyIcon(icon);
                let canvas = Canvas::new(40, 40, 1.);
                let background = 0xff233347;
                canvas.rect(0., 0., 40., 40., 0., background);
                canvas.app_icon(&image, 12., 12., 16.);
                GdipFlush(canvas.g, FlushIntentionSync);
                let mut pixel = 0;
                assert_eq!(GdipBitmapGetPixel(canvas.image, 12, 12, &mut pixel), 0);
                assert_eq!(pixel, background, "transparent corner");
                assert_eq!(GdipBitmapGetPixel(canvas.image, 20, 20, &mut pixel), 0);
                assert_eq!(pixel, 0xff000000, "opaque black centre");
            }
            GdiplusShutdown(token);
        }
    }

    #[test]
    fn dock_surface_paints_its_first_pixel_row() {
        unsafe {
            let mut token = 0;
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                ..zeroed()
            };
            assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
            for scale in [1.0_f32, 1.25, 1.5] {
                let canvas = Canvas::new((160. * scale) as i32, (60. * scale) as i32, scale);
                let outline = dock_outline(160., 60., 18., scale, 1.);
                canvas.fill(outline, 0xff18232e);
                GdipDeletePath(outline);
                GdipFlush(canvas.g, FlushIntentionSync);

                let mut pixel = 0;
                assert_eq!(
                    GdipBitmapGetPixel(canvas.image, canvas.w / 2, 0, &mut pixel),
                    0
                );
                assert_eq!(pixel, 0xff18232e, "scale {scale}");
            }
            GdiplusShutdown(token);
        }
    }

    #[test]
    fn top_bar_reaches_screen_top_and_both_side_edges_at_fractional_dpi() {
        unsafe {
            let mut token = 0;
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                ..zeroed()
            };
            assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
            for scale in [1.0_f32, 1.25, 1.5, 2.0] {
                let width = (320. * scale) as i32;
                let height = (160. * scale) as i32;
                for expanded in [false, true] {
                    let canvas = Canvas::new(width, height, scale);
                    let outline = if expanded {
                        top_outline(320., 175., 135., 36., 1., scale)
                    } else {
                        top_bar_outline(320., 36., scale)
                    };
                    canvas.fill(outline, 0xff18232e);
                    GdipDeletePath(outline);
                    GdipFlush(canvas.g, FlushIntentionSync);
                    for (x, y) in [
                        (0, 0),
                        (width / 2, 0),
                        (width - 1, 0),
                        (0, (15. * scale) as i32),
                        (width - 1, (15. * scale) as i32),
                    ] {
                        let mut pixel = 0;
                        assert_eq!(GdipBitmapGetPixel(canvas.image, x, y, &mut pixel), 0);
                        assert_eq!(pixel, 0xff18232e, "scale {scale}, expanded {expanded}, at ({x}, {y})");
                    }
                }
            }
            GdiplusShutdown(token);
        }
    }

    #[test]
    fn tray_image_preserves_native_pixels_at_fractional_dpi() {
        unsafe {
            let mut token = 0;
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                ..zeroed()
            };
            assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
            {
                let canvas = Canvas::new(40, 40, 1.25);
                let mut icon = null_mut();
                assert_eq!(
                    GdipCreateBitmapFromScan0(16, 16, 0, 0xE200B, null(), &mut icon),
                    0
                );
                for x in 0..16 {
                    for y in 0..16 {
                        let color = if x % 2 == 0 { 0xffff0000 } else { 0xff00ff00 };
                        assert_eq!(GdipBitmapSetPixel(icon, x, y, color), 0);
                    }
                }
                canvas.draw_tray_image(icon, 1.1, 1.1, 12.8);
                GdipFlush(canvas.g, FlushIntentionSync);
                for x in 0..18 {
                    let mut actual = 0;
                    assert_eq!(GdipBitmapGetPixel(canvas.image, x, 10, &mut actual), 0);
                    let color = match x {
                        0 | 17 => 0,
                        x if x % 2 == 1 => 0xffff0000,
                        _ => 0xff00ff00,
                    };
                    assert_eq!(actual, color, "column {x}");
                }
                GdipDisposeImage(icon.cast());
            }
            GdiplusShutdown(token);
        }
    }

    #[test]
    fn notification_text_keeps_two_lines_on_a_fractional_scale() {
        unsafe {
            let mut token = 0;
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                ..zeroed()
            };
            assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
            {
                let render = |y| {
                    let canvas = Canvas::new(270, 90, 0.89);
                    canvas.pixel_aligned_text(
                        "Birinci satır\nİkinci satır",
                        RectF {
                            X: 9.1,
                            Y: y,
                            Width: 236.,
                            Height: 52.,
                        },
                        19.,
                        0xffffffff,
                        false,
                        true,
                    );
                    GdipFlush(canvas.g, FlushIntentionSync);
                    (0..62)
                        .map(|row| {
                            (0..160)
                                .filter(|&col| {
                                    let mut color = 0;
                                    GdipBitmapGetPixel(canvas.image, col, row, &mut color);
                                    color >> 24 >= 220
                                })
                                .count()
                        })
                        .collect::<Vec<_>>()
                };
                let pixels = render(6.0);
                assert!(pixels[..28].iter().any(|&count| count > 4));
                assert!(pixels[28..].iter().any(|&count| count > 4));
                assert_eq!(pixels, render(6.1));
            }
            GdiplusShutdown(token);
        }
    }

    #[test]
    fn scrollable_text_can_reach_the_end_and_clips_to_its_viewport() {
        unsafe {
            let mut token = 0;
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                ..zeroed()
            };
            assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
            {
                let text = format!("{}SON", "i\n".repeat(100));
                let canvas = Canvas::new(240, 120, 0.89);
                let bounds = RectF {
                    X: 12.,
                    Y: 12.,
                    Width: 205.,
                    Height: 80.,
                };
                let max = canvas.scrollable_text(&text, bounds, 17., 0xffffffff, f32::MAX);
                assert!(max > 1000.);
                GdipFlush(canvas.g, FlushIntentionSync);
                let mut ink = Vec::new();
                for y in 0..120 {
                    for x in 0..60 {
                        let mut color = 0;
                        GdipBitmapGetPixel(canvas.image, x, y, &mut color);
                        if color >> 24 > 128 {
                            ink.push((x, y));
                        }
                    }
                }
                assert!(
                    ink.iter().any(|&(x, _)| x > 27),
                    "the final wide word must be visible"
                );
                assert!(ink.iter().all(|&(_, y)| (11..82).contains(&y)));
            }
            GdiplusShutdown(token);
        }
    }
}

pub struct Canvas {
    press: Option<(f32, f32)>,
    pub g: *mut GpGraphics,
    image: *mut GpBitmap,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    pub w: i32,
    pub h: i32,
    pub(crate) scale: f32,
}
pub struct AppIcon {
    source: TrayImage,
    shadow: *mut GpBitmap,
    _pixels: Vec<u8>,
}
fn blur_alpha(mut pixels: Vec<u8>, w: usize, h: usize) -> Vec<u8> {
    for _ in 0..3 {
        let mut horizontal = vec![0u8; w * h];
        let mut vertical = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0u32;
                for d in -2isize..=2 {
                    let xx = x as isize + d;
                    if xx >= 0 && (xx as usize) < w {
                        sum += pixels[y * w + xx as usize] as u32;
                    }
                }
                horizontal[y * w + x] = (sum / 5) as u8;
            }
        }
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0u32;
                for d in -2isize..=2 {
                    let yy = y as isize + d;
                    if yy >= 0 && (yy as usize) < h {
                        sum += horizontal[yy as usize * w + x] as u32;
                    }
                }
                vertical[y * w + x] = (sum / 5) as u8;
            }
        }
        pixels = vertical;
    }
    pixels
}
impl AppIcon {
    pub unsafe fn from_icon(icon: HICON) -> Option<Self> {
        let source = TrayImage::from_icon(icon)?;
        let mut thumb = null_mut();
        let mut mask = vec![0u8; 80 * 80];
        if GdipGetImageThumbnail(source.bitmap.cast(), 64, 64, &mut thumb, 0, null_mut()) == 0 {
            for y in 0..64 {
                for x in 0..64 {
                    let mut pixel = 0;
                    GdipBitmapGetPixel(thumb as _, x, y, &mut pixel);
                    mask[(y as usize + 8) * 80 + x as usize + 8] = (pixel >> 24) as u8;
                }
            }
            GdipDisposeImage(thumb);
        }
        if mask.iter().all(|&alpha| alpha == 0) {
            return None;
        }
        let mask = blur_alpha(mask, 80, 80);
        let mut pixels = vec![0u8; 80 * 80 * 4];
        for (i, a) in mask.into_iter().enumerate() {
            pixels[i * 4 + 3] = (a as f32 * 0.22).round() as u8;
        }
        let mut shadow = null_mut();
        if GdipCreateBitmapFromScan0(80, 80, 320, 0xE200B, pixels.as_ptr(), &mut shadow) != 0 {
            return None;
        }
        Some(Self {
            source,
            shadow,
            _pixels: pixels,
        })
    }
}
impl Drop for AppIcon {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.shadow as _);
        }
    }
}
pub struct Artwork {
    pub bitmap: *mut GpBitmap,
    pub color: u32,
    _stream: Option<windows::core::IUnknown>,
    _pixels: Vec<u8>,
}
impl Artwork {
    pub unsafe fn from_premultiplied(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        let stride = width.checked_mul(4)?;
        if width == 0 || height == 0 || pixels.len() != stride.checked_mul(height)? as usize {
            return None;
        }
        let mut bitmap = null_mut();
        (GdipCreateBitmapFromScan0(
            width.try_into().ok()?,
            height.try_into().ok()?,
            stride.try_into().ok()?,
            0xE200B,
            pixels.as_ptr(),
            &mut bitmap,
        ) == 0)
            .then_some(Self {
                bitmap,
                color: 0xffaaaaaa,
                _stream: None,
                _pixels: pixels,
            })
    }

    pub unsafe fn icon(bytes: &[u8]) -> Option<Self> {
        let mut image = Self::decode(bytes)?;
        let mut small = null_mut();
        if GdipGetImageThumbnail(image.bitmap as _, 128, 128, &mut small, 0, null_mut()) == 0 {
            GdipDisposeImage(image.bitmap as _);
            image.bitmap = small as _;
        }
        Some(image)
    }

    pub unsafe fn decode(bytes: &[u8]) -> Option<Self> {
        use windows::core::Interface;
        let stream =
            windows_sys::Win32::UI::Shell::SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
        if stream.is_null() {
            return None;
        }
        let owned = windows::core::IUnknown::from_raw(stream);
        let mut bitmap = null_mut();
        let webp = bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP");
        let (backing, pixels) = if webp {
            let (decoded, pixels) = Self::decode_webp(&owned)?;
            bitmap = decoded;
            (None, pixels)
        } else {
            if GdipCreateBitmapFromStream(stream, &mut bitmap) != 0 {
                return None;
            }
            (Some(owned), Vec::new())
        };
        let mut thumb = null_mut();
        let mut buckets = [(0u32, 0u64, 0u64, 0u64); 512];
        if GdipGetImageThumbnail(bitmap as _, 24, 24, &mut thumb, 0, null_mut()) == 0 {
            for y in 0..24 {
                for x in 0..24 {
                    let mut col = 0;
                    GdipBitmapGetPixel(thumb as _, x, y, &mut col);
                    let (r, g, b) = ((col >> 16) & 255, (col >> 8) & 255, col & 255);
                    let hi = r.max(g).max(b);
                    let lo = r.min(g).min(b);
                    if col >> 24 < 128 || hi < 35 || lo > 235 {
                        continue;
                    }
                    let weight = 1 + (hi - lo) / 20;
                    let idx = ((r / 32) * 64 + (g / 32) * 8 + b / 32) as usize;
                    let q = &mut buckets[idx];
                    q.0 += weight;
                    q.1 += r as u64 * weight as u64;
                    q.2 += g as u64 * weight as u64;
                    q.3 += b as u64 * weight as u64;
                }
            }
            GdipDisposeImage(thumb);
        }
        let color = if let Some(q) = buckets.iter().filter(|q| q.0 > 0).max_by_key(|q| q.0) {
            0xff000000
                | (((q.1 / q.0 as u64) as u32) << 16)
                | (((q.2 / q.0 as u64) as u32) << 8)
                | (q.3 / q.0 as u64) as u32
        } else {
            0xffaaaaaa
        };
        Some(Self {
            bitmap,
            color: super::theme::normalize_accent(color),
            _stream: backing,
            _pixels: pixels,
        })
    }

    unsafe fn decode_webp(stream: &windows::core::IUnknown) -> Option<(*mut GpBitmap, Vec<u8>)> {
        use windows::{
            core::Interface,
            Win32::{
                Graphics::Imaging::*,
                System::Com::{CoCreateInstance, IStream, CLSCTX_INPROC_SERVER},
            },
        };
        let stream = stream.cast::<IStream>().ok()?;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).ok()?;
        if !(1..=2048).contains(&width) || !(1..=2048).contains(&height) {
            return None;
        }
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let stride = width * 4;
        let mut pixels = vec![0; (stride * height) as usize];
        converter.CopyPixels(null(), stride, &mut pixels).ok()?;
        let mut bitmap = null_mut();
        (GdipCreateBitmapFromScan0(
            width as i32,
            height as i32,
            stride as i32,
            0xE200B,
            pixels.as_ptr(),
            &mut bitmap,
        ) == 0)
            .then_some((bitmap, pixels))
    }
}
impl Drop for Artwork {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.bitmap as _);
        }
    }
}
impl Canvas {
    pub unsafe fn new(w: i32, h: i32, scale: f32) -> Self {
        let dc = CreateCompatibleDC(null_mut());
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old = SelectObject(dc, bitmap);
        let mut image = null_mut();
        GdipCreateBitmapFromScan0(w, h, w * 4, 0xE200B, bits as *const u8, &mut image);
        let mut g = null_mut();
        GdipGetImageGraphicsContext(image as _, &mut g);
        GdipGraphicsClear(g, 0);
        if GdipSetSmoothingMode(g, SmoothingModeAntiAlias8x8) != 0 {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        }
        GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
        GdipScaleWorldTransform(g, scale, scale, MatrixOrderPrepend);
        Self {
            press: None,
            g,
            image,
            dc,
            bitmap,
            old,
            w,
            h,
            scale,
        }
    }
    // Reuse a canvas's backing DIB and GDI+ context between settings frames.
    // The DPI transform stays unchanged, so clearing does not need to reset it.
    pub unsafe fn clear(&self) {
        GdipGraphicsClear(self.g, 0);
    }

    // A cached static layer costs one GDI+ blit instead of dozens of large
    // blended shapes and image-resampling operations on each hover/wheel event.
    pub unsafe fn draw_canvas(&self, source: &Canvas) {
        GdipFlush(source.g, FlushIntentionSync);
        let mut state = 0;
        GdipSaveGraphics(self.g, &mut state);
        GdipSetInterpolationMode(self.g, InterpolationModeNearestNeighbor);
        GdipSetPixelOffsetMode(self.g, PixelOffsetModeHalf);
        GdipDrawImageRect(
            self.g,
            source.image.cast(),
            0., 0.,
            source.w as f32 / source.scale,
            source.h as f32 / source.scale,
        );
        GdipRestoreGraphics(self.g, state);
    }
    pub fn with_press(mut self, point: Option<(i32, i32)>) -> Self {
        self.press = point.map(|(x, y)| (x as f32 / self.scale, y as f32 / self.scale));
        self
    }

    pub fn pressed(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self.press
            .is_some_and(|(px, py)| (x..x + w).contains(&px) && (y..y + h).contains(&py))
    }
    pub unsafe fn blit(&self, target: HDC) {
        GdipFlush(self.g, FlushIntentionSync);
        BitBlt(target, 0, 0, self.w, self.h, self.dc, 0, 0, SRCCOPY);
    }
    pub unsafe fn blend_layer(&self, layer: &Canvas, x: f32, opacity: f32) {
        if opacity <= 0. {
            return;
        }
        GdipFlush(layer.g, FlushIntentionSync);
        let mut attr = null_mut();
        if GdipCreateImageAttributes(&mut attr) != 0 {
            return;
        }
        let mut matrix = ColorMatrix::default();
        for channel in [0, 6, 12, 24] {
            matrix.m[channel] = 1.;
        }
        matrix.m[18] = opacity.min(1.);
        GdipSetImageAttributesColorMatrix(
            attr,
            ColorAdjustTypeBitmap,
            1,
            &matrix,
            null(),
            ColorMatrixFlagsDefault,
        );
        GdipDrawImageRectRect(
            self.g,
            layer.image.cast(),
            x,
            0.,
            layer.w as f32 / self.scale,
            layer.h as f32 / self.scale,
            0.,
            0.,
            layer.w as f32,
            layer.h as f32,
            UnitPixel,
            attr,
            0,
            null_mut(),
        );
        GdipDisposeImageAttributes(attr);
    }
    pub unsafe fn present(&self, hwnd: HWND, x: i32, y: i32) {
        self.present_alpha(hwnd, x, y, 255);
    }
    pub unsafe fn present_alpha(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) {
        if hwnd.is_null() {
            return;
        }
        GdipFlush(self.g, FlushIntentionSync);
        let pos = POINT { x, y };
        let size = SIZE {
            cx: self.w,
            cy: self.h,
        };
        let source = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            hwnd,
            null_mut(),
            &pos,
            &size,
            self.dc,
            &source,
            0,
            &blend,
            ULW_ALPHA,
        );
    }
    pub unsafe fn save(&self, path: &std::path::Path) -> bool {
        GdipFlush(self.g, FlushIntentionSync);
        let png = windows_sys::core::GUID {
            data1: 0x557cf406,
            data2: 0x1a04,
            data3: 0x11d3,
            data4: [0x9a, 0x73, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e],
        };
        GdipSaveImageToFile(
            self.image as _,
            wide(&path.to_string_lossy()).as_ptr(),
            &png,
            null(),
        ) == 0
    }
    pub unsafe fn text(&self, s: &str, x: f32, y: f32, w: f32, size: f32, color: u32, bold: bool) {
        self.font_text(
            s,
            x,
            y,
            w,
            size * 1.8,
            size,
            color,
            bold,
            "Segoe UI",
            null(),
        );
    }
    pub unsafe fn pixel_aligned_text(
        &self,
        s: &str,
        bounds: RectF,
        size: f32,
        color: u32,
        bold: bool,
        wrap: bool,
    ) {
        self.draw_pixel_text(s, bounds, size, color, bold, wrap, None);
    }

    pub unsafe fn scrollable_text(
        &self,
        s: &str,
        bounds: RectF,
        size: f32,
        color: u32,
        offset: f32,
    ) -> f32 {
        self.draw_pixel_text(s, bounds, size, color, false, true, Some(offset))
    }

    unsafe fn draw_pixel_text(
        &self,
        s: &str,
        bounds: RectF,
        size: f32,
        color: u32,
        bold: bool,
        wrap: bool,
        offset: Option<f32>,
    ) -> f32 {
        if s.is_empty() {
            return 0.;
        }
        let mut points = [
            PointF {
                X: bounds.X,
                Y: bounds.Y,
            },
            PointF {
                X: bounds.X + bounds.Width,
                Y: bounds.Y + bounds.Height,
            },
            PointF {
                X: bounds.X,
                Y: bounds.Y + size,
            },
        ];
        if GdipTransformPoints(
            self.g,
            CoordinateSpaceDevice,
            CoordinateSpaceWorld,
            points.as_mut_ptr(),
            points.len() as i32,
        ) != 0
        {
            return 0.;
        }
        let (x, y) = (points[0].X.round(), points[0].Y.round());
        let width = points[1].X.round() - x;
        let height = points[1].Y.round() - y;
        let scale = (points[2].Y - points[0].Y) / size;
        let font_size = (size * scale).round().max(1.);
        if width <= 0. || height <= 0. {
            return 0.;
        }

        let mut state = 0;
        GdipSaveGraphics(self.g, &mut state);
        GdipResetWorldTransform(self.g);
        let mut format = null_mut();
        let flags = if wrap {
            StringFormatFlagsLineLimit
        } else {
            StringFormatFlagsNoWrap
        };
        if GdipCreateStringFormat(flags, 0, &mut format) == 0 {
            GdipSetStringFormatTrimming(
                format,
                if offset.is_some() {
                    StringTrimmingNone
                } else if wrap {
                    StringTrimmingEllipsisWord
                } else {
                    StringTrimmingEllipsisCharacter
                },
            );
        }
        let max_offset = self.draw_string(
            s,
            RectF {
                X: x,
                Y: y,
                Width: width,
                Height: height,
            },
            font_size,
            color,
            bold,
            "Segoe UI",
            format,
            offset.map(|value| (value * scale).round()),
        );
        if !format.is_null() {
            GdipDeleteStringFormat(format);
        }
        GdipRestoreGraphics(self.g, state);
        max_offset / scale
    }
    pub unsafe fn focus_outline(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: u32) {
        let path = rounded(x + 1., y + 1., w - 2., h - 2., radius);
        self.stroke(path, color, 1.5);
        GdipDeletePath(path);
    }

    pub unsafe fn caret_x(&self, query: &str, x: f32, width: f32) -> f32 {
        self.caret_x_styled(query, x, width, 14., false)
    }
    pub unsafe fn caret_x_styled(
        &self,
        query: &str,
        x: f32,
        width: f32,
        size: f32,
        bold: bool,
    ) -> f32 {
        if query.is_empty() {
            return x + 2.;
        }
        let mut family = null_mut();
        if GdipCreateFontFamilyFromName(wide("Segoe UI").as_ptr(), null_mut(), &mut family) != 0 {
            return x + 2.;
        }
        let mut font = null_mut();
        if GdipCreateFont(family, size, if bold { 1 } else { 0 }, UnitPixel, &mut font) != 0 {
            GdipDeleteFontFamily(family);
            return x + 2.;
        }
        let mut measured = RectF::default();
        let text = wide(query);
        let mut format = null_mut();
        GdipCreateStringFormat(
            StringFormatFlagsNoWrap | StringFormatFlagsMeasureTrailingSpaces,
            0,
            &mut format,
        );
        let measured_ok = GdipMeasureString(
            self.g,
            text.as_ptr(),
            (text.len() - 1) as i32,
            font,
            &RectF {
                X: 0.,
                Y: 0.,
                Width: 8192.,
                Height: size * 2.2,
            },
            format,
            &mut measured,
            null_mut(),
            null_mut(),
        ) == 0;
        if !format.is_null() {
            GdipDeleteStringFormat(format);
        }
        GdipDeleteFont(font);
        GdipDeleteFontFamily(family);
        // MeasureString deliberately adds roughly 1/6 em of overhang space
        // on BOTH sides. That padding is not a typed character, and leaving
        // it in the result places the caret visibly beyond the last glyph.
        let advance = if measured_ok {
            measured.Width - size / 3.
        } else {
            2.
        };
        x + advance.clamp(2., width)
    }

    pub unsafe fn text_line(
        &self,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        size: f32,
        color: u32,
        bold: bool,
    ) {
        self.aligned_text_line(
            s,
            x,
            y,
            w,
            size,
            color,
            bold,
            StringAlignmentNear,
            "Segoe UI",
        );
    }
    pub unsafe fn centered_text_line(
        &self,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        size: f32,
        color: u32,
        bold: bool,
    ) {
        self.aligned_text_line(
            s,
            x,
            y,
            w,
            size,
            color,
            bold,
            StringAlignmentCenter,
            "Segoe UI",
        );
    }
    pub unsafe fn heavy_text_line(
        &self,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        size: f32,
        color: u32,
        centered: bool,
    ) {
        let alignment = if centered {
            StringAlignmentCenter
        } else {
            StringAlignmentNear
        };
        self.aligned_text_line(s, x, y, w, size, color, false, alignment, "Segoe UI Black");
    }
    unsafe fn aligned_text_line(
        &self,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        size: f32,
        color: u32,
        bold: bool,
        alignment: StringAlignment,
        font: &str,
    ) {
        let mut format = null_mut();
        if GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut format) == 0 {
            GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
            GdipSetStringFormatAlign(format, alignment);
        }
        self.font_text(s, x, y, w, size * 1.8, size, color, bold, font, format);
        if !format.is_null() {
            GdipDeleteStringFormat(format);
        }
    }
    pub unsafe fn glyph(&self, s: &str, x: f32, y: f32, size: f32, color: u32) {
        self.font_text(
            s,
            x,
            y,
            size * 2.,
            size * 1.8,
            size,
            color,
            false,
            "Segoe Fluent Icons",
            null(),
        );
    }
    pub unsafe fn bold_glyph(&self, s: &str, x: f32, y: f32, size: f32, color: u32) {
        let mut family = null_mut();
        if GdipCreateFontFamilyFromName(
            wide("Segoe Fluent Icons").as_ptr(),
            null_mut(),
            &mut family,
        ) != 0
        {
            self.glyph(s, x, y, size, color);
            return;
        }
        let mut path = null_mut();
        GdipCreatePath(FillModeWinding, &mut path);
        let text = wide(s);
        let bounds = RectF {
            X: x,
            Y: y,
            Width: size * 2.,
            Height: size * 1.8,
        };
        if GdipAddPathString(
            path,
            text.as_ptr(),
            (text.len() - 1) as i32,
            family,
            0,
            size,
            &bounds,
            null(),
        ) == 0
        {
            self.fill(path, color);
            self.stroke(path, color, 0.85);
        } else {
            self.glyph(s, x, y, size, color);
        }
        GdipDeletePath(path);
        GdipDeleteFontFamily(family);
    }
    unsafe fn font_text(
        &self,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        size: f32,
        color: u32,
        bold: bool,
        name: &str,
        format: *const GpStringFormat,
    ) {
        self.draw_string(
            s,
            RectF {
                X: x,
                Y: y,
                Width: w,
                Height: h,
            },
            size,
            color,
            bold,
            name,
            format,
            None,
        );
    }

    unsafe fn draw_string(
        &self,
        s: &str,
        mut bounds: RectF,
        size: f32,
        color: u32,
        bold: bool,
        name: &str,
        format: *const GpStringFormat,
        offset: Option<f32>,
    ) -> f32 {
        let mut family = null_mut();
        let missing =
            GdipCreateFontFamilyFromName(wide(name).as_ptr(), null_mut(), &mut family) != 0;
        let bold = if missing && name == "Segoe UI Black" {
            GdipCreateFontFamilyFromName(wide("Segoe UI").as_ptr(), null_mut(), &mut family);
            true
        } else {
            bold
        };
        let mut font = null_mut();
        GdipCreateFont(family, size, if bold { 1 } else { 0 }, UnitPixel, &mut font);
        let mut brush = null_mut();
        GdipCreateSolidFill(color, &mut brush);
        let t = wide(s);
        let mut max_offset = 0.;
        if let Some(offset) = offset {
            let viewport = bounds;
            GdipSetClipRect(
                self.g,
                viewport.X,
                viewport.Y,
                viewport.Width,
                viewport.Height,
                CombineModeIntersect,
            );
            bounds.Height = (t.len() as f32 * size * 2.).max(viewport.Height);
            let mut measured = RectF::default();
            if GdipMeasureString(
                self.g,
                t.as_ptr(),
                (t.len() - 1) as i32,
                font,
                &bounds,
                format,
                &mut measured,
                null_mut(),
                null_mut(),
            ) == 0
            {
                max_offset = (measured.Height.ceil() - viewport.Height).max(0.);
                bounds.Y -= offset.clamp(0., max_offset);
            }
        }
        GdipDrawString(
            self.g,
            t.as_ptr(),
            (t.len() - 1) as i32,
            font,
            &bounds,
            format,
            brush as _,
        );
        GdipDeleteBrush(brush as _);
        GdipDeleteFont(font);
        GdipDeleteFontFamily(family);
        max_offset
    }
    pub unsafe fn rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
        let p = rounded(x, y, w, h, r);
        self.fill(p, color);
        GdipDeletePath(p);
    }
    pub unsafe fn line(&self, x: f32, y: f32, xx: f32, yy: f32, width: f32, color: u32) {
        let mut pen = null_mut();
        GdipCreatePen1(color, width, UnitPixel, &mut pen);
        GdipDrawLine(self.g, pen, x, y, xx, yy);
        GdipDeletePen(pen);
    }
    pub unsafe fn circle(&self, x: f32, y: f32, d: f32, color: u32) {
        let mut brush = null_mut();
        GdipCreateSolidFill(color, &mut brush);
        GdipFillEllipse(self.g, brush as _, x, y, d, d);
        GdipDeleteBrush(brush as _);
    }
    pub unsafe fn fill(&self, p: *mut GpPath, color: u32) {
        let mut b = null_mut();
        GdipCreateSolidFill(color, &mut b);
        GdipFillPath(self.g, b as _, p);
        GdipDeleteBrush(b as _);
    }
    pub unsafe fn stroke(&self, p: *mut GpPath, color: u32, width: f32) {
        let mut pen = null_mut();
        GdipCreatePen1(color, width, UnitPixel, &mut pen);
        GdipDrawPath(self.g, pen, p);
        GdipDeletePen(pen);
    }
    pub unsafe fn icon(&self, icon: HICON, x: f32, y: f32, size: f32) {
        if let Some(image) = TrayImage::from_icon(icon) {
            self.draw_icon_image(image.bitmap, x, y, size);
        }
    }
    pub unsafe fn draw_icon_image(&self, image: *mut GpBitmap, x: f32, y: f32, size: f32) {
        let mut state = 0;
        GdipSaveGraphics(self.g, &mut state);
        GdipSetInterpolationMode(self.g, InterpolationModeHighQualityBicubic);
        GdipSetPixelOffsetMode(self.g, PixelOffsetModeHalf);
        GdipSetCompositingQuality(self.g, CompositingQualityHighQuality);
        let x = (x * self.scale).round() / self.scale;
        let y = (y * self.scale).round() / self.scale;
        let size = (size * self.scale).round() / self.scale;
        GdipDrawImageRect(self.g, image as _, x, y, size, size);
        GdipRestoreGraphics(self.g, state);
    }
    pub unsafe fn draw_tray_image(&self, image: *mut GpBitmap, x: f32, y: f32, size: f32) {
        let mut width = 0;
        let mut height = 0;
        if GdipGetImageWidth(image.cast(), &mut width) != 0
            || GdipGetImageHeight(image.cast(), &mut height) != 0
            || width == 0
            || height == 0
        {
            return;
        }
        let side = (size * self.scale).round().max(1.) as i32;
        let (width, height) = (width as i32, height as i32);
        let ratio = side as f32 / width.max(height) as f32;
        let draw_width = (width as f32 * ratio).round().max(1.) as i32;
        let draw_height = (height as f32 * ratio).round().max(1.) as i32;
        let x = (x * self.scale).round() as i32 + (side - draw_width) / 2;
        let y = (y * self.scale).round() as i32 + (side - draw_height) / 2;

        let mut state = 0;
        if GdipSaveGraphics(self.g, &mut state) != 0 {
            return;
        }
        GdipResetWorldTransform(self.g);
        GdipSetPixelOffsetMode(self.g, PixelOffsetModeHalf);
        GdipSetInterpolationMode(
            self.g,
            if ratio >= 1. {
                InterpolationModeNearestNeighbor
            } else {
                InterpolationModeHighQualityBicubic
            },
        );
        GdipDrawImageRectRectI(
            self.g,
            image.cast(),
            x,
            y,
            draw_width,
            draw_height,
            0,
            0,
            width,
            height,
            UnitPixel,
            null_mut(),
            0,
            null_mut(),
        );
        GdipRestoreGraphics(self.g, state);
    }
    pub unsafe fn app_icon(&self, image: &AppIcon, x: f32, y: f32, size: f32) {
        let mut state = 0;
        GdipSaveGraphics(self.g, &mut state);
        GdipSetInterpolationMode(self.g, InterpolationModeHighQualityBicubic);
        GdipSetPixelOffsetMode(self.g, PixelOffsetModeHalf);
        let margin = size * 8. / 64.;
        let side = size * 80. / 64.;
        GdipDrawImageRect(
            self.g,
            image.shadow as _,
            x - margin,
            y - margin + size * 0.04,
            side,
            side,
        );
        GdipRestoreGraphics(self.g, state);
        self.draw_icon_image(image.source.bitmap, x, y, size);
    }
    pub unsafe fn artwork(&self, art: &Artwork, x: f32, y: f32, size: f32) {
        let mut state = 0;
        GdipSaveGraphics(self.g, &mut state);
        let clip = rounded(x, y, size, size, size * 0.18);
        GdipSetClipPath(self.g, clip, CombineModeIntersect);
        GdipSetInterpolationMode(self.g, InterpolationModeHighQualityBicubic);
        GdipDrawImageRect(self.g, art.bitmap as _, x, y, size, size);
        GdipRestoreGraphics(self.g, state);
        GdipDeletePath(clip);
    }
    /// Draw a cropped region of an embedded image in a rounded destination.
    /// This keeps the settings artwork independent of external asset files.
    pub unsafe fn artwork_crop(
        &self,
        art: &Artwork,
        x: f32, y: f32, width: f32, height: f32,
        sx: f32, sy: f32, sw: f32, sh: f32,
        radius: f32,
    ) {
        let mut state = 0;
        GdipSaveGraphics(self.g, &mut state);
        let clip = rounded(x, y, width, height, radius);
        GdipSetClipPath(self.g, clip, CombineModeIntersect);
        GdipSetInterpolationMode(self.g, InterpolationModeHighQualityBicubic);
        GdipSetPixelOffsetMode(self.g, PixelOffsetModeHalf);
        GdipDrawImageRectRect(
            self.g,
            art.bitmap.cast(),
            x, y, width, height,
            sx, sy, sw, sh,
            UnitPixel,
            null_mut(),
            0,
            null_mut(),
        );
        GdipRestoreGraphics(self.g, state);
        GdipDeletePath(clip);
    }
    // Gallery thumbnails are pre-sized once. A cheap 1:1 image draw avoids
    // re-cropping and bicubic-resampling the original large sprite on every
    // wheel event (the settings window repaints synchronously).
    pub unsafe fn artwork_tile(&self, art: &Artwork, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        let mut state = 0;
        GdipSaveGraphics(self.g, &mut state);
        let clip = rounded(x, y, w, h, radius);
        GdipSetClipPath(self.g, clip, CombineModeIntersect);
        GdipSetInterpolationMode(self.g, InterpolationModeBilinear);
        GdipDrawImageRect(self.g, art.bitmap.cast(), x, y, w, h);
        GdipRestoreGraphics(self.g, state);
        GdipDeletePath(clip);
    }
    pub unsafe fn artwork_cover(
        &self, art: &Artwork, x: f32, y: f32, width: f32, height: f32, radius: f32,
    ) {
        let (mut wi, mut he) = (0_u32, 0_u32);
        if GdipGetImageWidth(art.bitmap.cast(), &mut wi) != 0
            || GdipGetImageHeight(art.bitmap.cast(), &mut he) != 0
            || wi == 0 || he == 0 || width <= 0. || height <= 0.
        {
            return;
        }
        let ratio = (width / height).max(0.001);
        let (sw, sh) = if wi as f32 / he as f32 > ratio {
            (he as f32 * ratio, he as f32)
        } else {
            (wi as f32, wi as f32 / ratio)
        };
        self.artwork_crop(art, x, y, width, height,
            (wi as f32 - sw) * 0.5, (he as f32 - sh) * 0.5,
            sw, sh, radius);
    }
    pub unsafe fn wave(
        &self,
        width: f32,
        y: f32,
        progress: f32,
        phase: f32,
        amplitude: f32,
        color: u32,
    ) {
        let mut path = null_mut();
        GdipCreatePath(FillModeWinding, &mut path);
        let steps = (width / 3.).ceil() as i32;
        for n in 0..steps {
            let x = n as f32 * width / steps as f32;
            let xx = (n + 1) as f32 * width / steps as f32;
            let yy = y + amplitude * (x / 10. - phase).sin();
            let yyy = y + amplitude * (xx / 10. - phase).sin();
            GdipAddPathLine(path, x, yy, xx, yyy);
        }
        self.stroke(path, super::theme::alpha(color, 70), 2.);
        let mut state = 0;
        GdipSaveGraphics(self.g, &mut state);
        GdipSetClipRect(
            self.g,
            0.,
            0.,
            width * progress.clamp(0., 1.),
            y * 2. + 3.,
            CombineModeIntersect,
        );
        self.stroke(path, color, 2.5);
        GdipRestoreGraphics(self.g, state);
        GdipDeletePath(path);
        let x = width * progress.clamp(0., 1.);
        self.circle(
            x - 3.,
            y + amplitude * (x / 10. - phase).sin() - 3.,
            6.,
            color,
        );
    }
    pub unsafe fn glow(
        &self,
        clip: *mut GpPath,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: u32,
        intensity: u8,
    ) {
        let mut state = 0;
        GdipSaveGraphics(self.g, &mut state);
        GdipSetClipPath(self.g, clip, CombineModeIntersect);
        let mut p = null_mut();
        GdipCreatePath(FillModeWinding, &mut p);
        GdipAddPathEllipse(p, x, y, w, h);
        let mut brush = null_mut();
        GdipCreatePathGradientFromPath(p, &mut brush);
        GdipSetPathGradientCenterColor(
            brush,
            super::theme::alpha(color, (intensity as f32 * 1.8).min(200.) as u8),
        );
        let surround = super::theme::alpha(color, 0);
        let mut count = 1;
        GdipSetPathGradientSurroundColorsWithCount(brush, &surround, &mut count);
        GdipFillPath(self.g, brush as _, p);
        GdipDeleteBrush(brush as _);
        GdipDeletePath(p);
        GdipRestoreGraphics(self.g, state);
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.g);
            GdipDisposeImage(self.image as _);
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
pub unsafe fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
    let mut p = null_mut();
    GdipCreatePath(FillModeWinding, &mut p);
    if r <= 0. {
        GdipAddPathRectangle(p, x, y, w, h);
    } else {
        GdipAddPathArc(p, x, y, r * 2., r * 2., 180., 90.);
        GdipAddPathArc(p, x + w - r * 2., y, r * 2., r * 2., 270., 90.);
        GdipAddPathArc(p, x + w - r * 2., y + h - r * 2., r * 2., r * 2., 0., 90.);
        GdipAddPathArc(p, x, y + h - r * 2., r * 2., r * 2., 90., 90.);
    }
    GdipClosePathFigure(p);
    p
}

pub unsafe fn dock_outline(
    width: f32,
    height: f32,
    radius: f32,
    scale: f32,
    inset: f32,
) -> *mut GpPath {
    // Extend past the canvas edge so antialiasing cannot leave a translucent first row.
    let top = -1. / scale;
    rounded(inset, top, width - 2. * inset, height - inset - top, radius)
}

/// Bleed the filled rectangle one physical pixel past the screen boundaries.
/// Otherwise GDI+ antialiasing can leave a thin see-through line at y=0 or x=0.
pub unsafe fn top_bar_outline(w: f32, bar: f32, scale: f32) -> *mut GpPath {
    let bleed = 1. / scale;
    rounded(-bleed, -bleed, w + 2. * bleed, bar + bleed, 0.)
}

// A single outline prevents the seam/stacked-opacity effect between bar and notch.
pub unsafe fn top_outline(
    w: f32,
    nw: f32,
    nh: f32,
    bar: f32,
    rounding: f32,
    scale: f32,
) -> *mut GpPath {
    let mut p = null_mut();
    GdipCreatePath(FillModeWinding, &mut p);
    let l = (w - nw) / 2.;
    let r = l + nw;
    let b = bar;
    let half_body = ((nh - b) / 2.).max(0.);
    let shoulder = half_body.min(18. * rounding).min(l.max(0.));
    let rad = half_body.min(22. * rounding).min(nw / 2.);
    let shoulder_x = shoulder * (4. / 18.);
    let shoulder_y = shoulder * (5. / 18.);
    let curve = rad * (7. / 22.);
    let bleed = 1. / scale;
    GdipAddPathLine(p, -bleed, -bleed, w + bleed, -bleed);
    GdipAddPathLine(p, w + bleed, -bleed, w + bleed, b);
    GdipAddPathLine(p, w + bleed, b, r + shoulder, b);
    GdipAddPathBezier(
        p,
        r + shoulder,
        b,
        r + shoulder_x,
        b,
        r,
        b + shoulder_y,
        r,
        b + shoulder,
    );
    GdipAddPathLine(p, r, b + shoulder, r, nh - rad);
    GdipAddPathBezier(p, r, nh - rad, r, nh - curve, r - curve, nh, r - rad, nh);
    GdipAddPathLine(p, r - rad, nh, l + rad, nh);
    GdipAddPathBezier(p, l + rad, nh, l + curve, nh, l, nh - curve, l, nh - rad);
    GdipAddPathLine(p, l, nh - rad, l, b + shoulder);
    GdipAddPathBezier(
        p,
        l,
        b + shoulder,
        l,
        b + shoulder_y,
        l - shoulder_x,
        b,
        l - shoulder,
        b,
    );
    GdipAddPathLine(p, l - shoulder, b, -bleed, b);
    GdipClosePathFigure(p);
    p
}
