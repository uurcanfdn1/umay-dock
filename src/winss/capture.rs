use eframe_029::egui::{Pos2, Rect};
use image::RgbaImage;
use xcap::{Monitor, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Area,
    Window,
    Monitor,
    Desktop,
}

impl Mode {
    pub const ALL: [Self; 4] = [Self::Area, Self::Window, Self::Monitor, Self::Desktop];

    pub fn label(self) -> &'static str {
        match self {
            Self::Area => "Alan",
            Self::Window => "Pencere",
            Self::Monitor => "Ekran",
            Self::Desktop => "Tüm ekranlar",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Bounds {
    pub fn right(self) -> i32 {
        self.x + self.width as i32
    }
    pub fn bottom(self) -> i32 {
        self.y + self.height as i32
    }

    pub fn contains(self, (x, y): (i32, i32)) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        (right > x && bottom > y).then(|| Self {
            x,
            y,
            width: (right - x) as u32,
            height: (bottom - y) as u32,
        })
    }

    pub fn between(a: (i32, i32), b: (i32, i32)) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            width: a.0.abs_diff(b.0),
            height: a.1.abs_diff(b.1),
        }
    }

    pub fn unproject(self, point: Pos2, canvas: Rect) -> (i32, i32) {
        let fraction = (canvas.clamp(point) - canvas.min) / canvas.size();
        (
            self.x + (fraction.x * self.width as f32).round() as i32,
            self.y + (fraction.y * self.height as f32).round() as i32,
        )
    }

    pub fn project(self, bounds: Self, canvas: Rect) -> Rect {
        let point = |x, y| {
            Pos2::new(
                canvas.left() + (x - self.x) as f32 / self.width as f32 * canvas.width(),
                canvas.top() + (y - self.y) as f32 / self.height as f32 * canvas.height(),
            )
        };
        Rect::from_min_max(
            point(bounds.x, bounds.y),
            point(bounds.right(), bounds.bottom()),
        )
    }
}

pub fn drag_bounds(start: (i32, i32), end: (i32, i32), monitor: Bounds) -> Bounds {
    // A small overshoot is common when dragging toward a physical display edge.
    const EDGE_TOLERANCE: i32 = 12;
    let snap = |value: i32, low: i32, high: i32| {
        if value < low && value >= low.saturating_sub(EDGE_TOLERANCE) {
            low
        } else if value > high && value <= high.saturating_add(EDGE_TOLERANCE) {
            high
        } else {
            value
        }
    };
    let end = (
        snap(end.0, monitor.x, monitor.right()),
        snap(end.1, monitor.y, monitor.bottom()),
    );
    Bounds::between(start, end)
}

pub struct Snapshot {
    pub bounds: Bounds,
    pub frames: Vec<MonitorFrame>,
    pub windows: Vec<WindowTarget>,
}

pub struct MonitorFrame {
    pub bounds: Bounds,
    pub image: RgbaImage,
}

pub struct WindowTarget {
    pub bounds: Bounds,
    pub window: Window,
}

#[derive(Clone, Copy)]
pub struct GpuCapture {
    pub monitor: Bounds,
    pub windowed: bool,
}

fn capture_display(monitor: &Monitor, gpu: Option<GpuCapture>) -> Result<MonitorFrame, String> {
    let (x, y) = (monitor.x(), monitor.y());
    let image = gpu
        .filter(|target| (target.monitor.x, target.monitor.y) == (x, y))
        .and_then(|target| super::dxgi::capture_monitor(x, y, target.windowed).ok())
        .filter(|image| image.dimensions() == (monitor.width(), monitor.height()))
        .map_or_else(
            || monitor.capture_image().map_err(|error| error.to_string()),
            Ok,
        )?;
    let bounds = Bounds {
        x,
        y,
        width: image.width(),
        height: image.height(),
    };
    Ok(MonitorFrame { bounds, image })
}

impl Snapshot {
    pub fn take_monitor(
        pointer: Option<(i32, i32)>,
        gpu: Option<GpuCapture>,
    ) -> Result<RgbaImage, String> {
        let monitors = Monitor::all().map_err(|error| error.to_string())?;
        let monitor = pointer
            .and_then(|point| {
                monitors.iter().find(|monitor| {
                    Bounds {
                        x: monitor.x(),
                        y: monitor.y(),
                        width: monitor.width(),
                        height: monitor.height(),
                    }
                    .contains(point)
                })
            })
            .or_else(|| monitors.iter().find(|monitor| monitor.is_primary()))
            .or_else(|| monitors.first())
            .ok_or("Ekran bulunamadı.")?;
        Ok(capture_display(monitor, gpu)?.image)
    }

    pub fn take(own_window: u32, gpu: Option<GpuCapture>) -> Result<Self, String> {
        let frames = Monitor::all()
            .map_err(|error| error.to_string())?
            .iter()
            .map(|monitor| capture_display(monitor, gpu))
            .collect::<Result<Vec<_>, _>>()?;
        let first = frames.first().ok_or("Ekran bulunamadı.")?.bounds;
        let bounds = frames
            .iter()
            .map(|frame| frame.bounds)
            .fold(first, |bounds, frame| {
                Bounds::between(
                    (bounds.x.min(frame.x), bounds.y.min(frame.y)),
                    (
                        bounds.right().max(frame.right()),
                        bounds.bottom().max(frame.bottom()),
                    ),
                )
            });

        let windows = Window::all()
            .unwrap_or_default()
            .into_iter()
            .filter(|window| window.id() != own_window && !window.is_minimized())
            .filter_map(|window| {
                let screen = Bounds {
                    x: window.x(),
                    y: window.y(),
                    width: window.width(),
                    height: window.height(),
                };
                let bounds = bounds.intersection(screen)?;
                Some(WindowTarget { bounds, window })
            })
            .collect();
        Ok(Self {
            bounds,
            frames,
            windows,
        })
    }

    pub fn monitor_at(&self, pointer: (i32, i32)) -> Option<Bounds> {
        self.frames
            .iter()
            .map(|frame| frame.bounds)
            .find(|bounds| bounds.contains(pointer))
    }

    pub fn preferred_monitor(&self, pointer: Option<(i32, i32)>) -> &MonitorFrame {
        pointer
            .and_then(|point| {
                self.frames
                    .iter()
                    .find(|frame| frame.bounds.contains(point))
            })
            .unwrap_or(&self.frames[0])
    }

    pub fn crop(&self, selection: Bounds) -> Option<RgbaImage> {
        let crop = self.bounds.intersection(selection)?;
        if u64::from(crop.width) * u64::from(crop.height) > 100_000_000 {
            return None;
        }
        if let Some(frame) = self
            .frames
            .iter()
            .find(|frame| frame.bounds.intersection(crop) == Some(crop))
        {
            return Some(
                image::imageops::crop_imm(
                    &frame.image,
                    (crop.x - frame.bounds.x) as u32,
                    (crop.y - frame.bounds.y) as u32,
                    crop.width,
                    crop.height,
                )
                .to_image(),
            );
        }
        let mut image =
            RgbaImage::from_pixel(crop.width, crop.height, image::Rgba([18, 20, 24, 255]));
        for frame in &self.frames {
            if let Some(part) = frame.bounds.intersection(crop) {
                for row in 0..part.height {
                    let source_stride = frame.bounds.width as usize * 4;
                    let dest_stride = crop.width as usize * 4;
                    let source = (part.y - frame.bounds.y + row as i32) as usize * source_stride
                        + (part.x - frame.bounds.x) as usize * 4;
                    let dest = (part.y - crop.y + row as i32) as usize * dest_stride
                        + (part.x - crop.x) as usize * 4;
                    let width = part.width as usize * 4;
                    image.as_mut()[dest..dest + width]
                        .copy_from_slice(&frame.image.as_raw()[source..source + width]);
                }
            }
        }
        Some(image)
    }

    pub fn into_desktop(mut self) -> Result<RgbaImage, String> {
        if self.frames.len() == 1 {
            return Ok(self.frames.pop().unwrap().image);
        }
        if u64::from(self.bounds.width) * u64::from(self.bounds.height) > 100_000_000 {
            return Err("Sanal masaüstü yakalama sınırını aşıyor.".into());
        }
        let mut image = RgbaImage::from_pixel(
            self.bounds.width,
            self.bounds.height,
            image::Rgba([18, 20, 24, 255]),
        );
        for frame in self.frames {
            image::imageops::replace(
                &mut image,
                &frame.image,
                i64::from(frame.bounds.x - self.bounds.x),
                i64::from(frame.bounds.y - self.bounds.y),
            );
        }
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_snaps_small_corner_overshoots_but_allows_cross_monitor_selection() {
        let monitor = Bounds::between((-1920, 0), (0, 1080));
        let start = (-1920, 0);
        assert_eq!(drag_bounds(start, (8, 1084), monitor), monitor);
        assert_eq!(drag_bounds(start, (180, 1080), monitor).right(), 180);
    }

    #[test]
    fn position_round_trips_across_scaled_displays_with_negative_origin() {
        let bounds = Bounds::between((-1920, -320), (2560, 1440));
        let canvas = Rect::from_min_size(Pos2::ZERO, eframe_029::egui::vec2(2986.67, 1173.33));
        let selection = Bounds::between((-32, -20), (460, 210));
        let projected = bounds.project(selection, canvas);
        assert_eq!(bounds.unproject(projected.min, canvas), (-32, -20));
        assert_eq!(bounds.unproject(projected.max, canvas), (460, 210));
        assert_eq!(bounds.unproject(canvas.max, canvas), (2560, 1440));
    }

    #[test]
    fn crop_includes_pixels_from_both_monitors() {
        let left = Bounds::between((-4, 0), (0, 3));
        let right = Bounds::between((0, 0), (4, 3));
        let red = image::Rgba([100, 0, 0, 255]);
        let green = image::Rgba([0, 100, 0, 255]);
        let snapshot = Snapshot {
            bounds: Bounds::between((-4, 0), (4, 3)),
            frames: vec![
                MonitorFrame {
                    bounds: left,
                    image: RgbaImage::from_pixel(4, 3, red),
                },
                MonitorFrame {
                    bounds: right,
                    image: RgbaImage::from_pixel(4, 3, green),
                },
            ],
            windows: vec![],
        };
        let selection = Bounds::between((-2, 1), (3, 3));
        let crop = snapshot.crop(selection).unwrap();
        assert_eq!(crop.dimensions(), (5, 2));
        assert_eq!(*crop.get_pixel(1, 0), red);
        assert_eq!(*crop.get_pixel(2, 0), green);
        assert_eq!(*crop.get_pixel(4, 1), green);
        let desktop = snapshot.into_desktop().unwrap();
        assert_eq!(*desktop.get_pixel(3, 1), red);
        assert_eq!(*desktop.get_pixel(4, 1), green);
    }
}
