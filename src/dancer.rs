use super::*;
use std::{
    cell::{Cell, OnceCell},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    time::Duration,
};

#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Indicator {
    #[default]
    Classic,
    Dance,
    Custom,
}

const MAX_BYTES: u64 = 16 * 1024 * 1024;
const BUILTIN_GIF: &[u8] = include_bytes!("../assets/vtuber-shigure-ui.gif");

pub struct DanceGif {
    image: Artwork,
    frame_ends: Vec<u64>,
    frame: Cell<u32>,
    width: f32,
    height: f32,
    top: f32,
}

impl DanceGif {
    unsafe fn load(bytes: &[u8], top: f32) -> Option<Self> {
        let header = bytes.get(..10)?;
        if !matches!(&header[..6], b"GIF87a" | b"GIF89a") {
            return None;
        }
        let width = u16::from_le_bytes([header[6], header[7]]);
        let height = u16::from_le_bytes([header[8], header[9]]);
        if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
            return None;
        }
        let image = Artwork::decode(bytes)?;
        let mut count = 0;
        if GdipImageGetFrameCount(image.bitmap.cast(), &FrameDimensionTime, &mut count) != 0
            || !(1..=600).contains(&count)
            || u64::from(width) * u64::from(height) * u64::from(count) > 30_000_000
        {
            return None;
        }
        let mut time = 0;
        let delays = frame_delays(image.bitmap.cast(), count as usize);
        let frame_ends = (0..count as usize)
            .map(|index| {
                time += delays.get(index).copied().unwrap_or(4).max(1) as u64 * 10;
                time
            })
            .collect();
        Some(Self {
            image,
            frame_ends,
            frame: Cell::new(0),
            width: f32::from(width),
            height: f32::from(height) - top,
            top,
        })
    }

    pub fn fit(&self, height: f32) -> (f32, f32) {
        let scale = (height / self.height).min(height * 1.25 / self.width);
        (self.width * scale, self.height * scale)
    }

    pub unsafe fn draw(&self, canvas: &Canvas, width: f32, height: f32, elapsed: Duration) -> bool {
        let Some(&duration) = self.frame_ends.last() else {
            return false;
        };
        let time = (elapsed.as_millis() % duration as u128) as u64;
        let frame = self.frame_ends.partition_point(|&end| end <= time) as u32;
        let bitmap = self.image.bitmap.cast();
        if frame != self.frame.get() {
            if GdipImageSelectActiveFrame(bitmap, &FrameDimensionTime, frame) != 0 {
                return false;
            }
            self.frame.set(frame);
        }
        GdipSetInterpolationMode(canvas.g, InterpolationModeHighQualityBicubic);
        GdipDrawImageRectRect(
            canvas.g,
            bitmap,
            0.,
            0.,
            width,
            height,
            0.,
            self.top,
            self.width,
            self.height,
            UnitPixel,
            null(),
            0,
            null_mut(),
        ) == 0
    }
}

unsafe fn frame_delays(image: *mut GpImage, count: usize) -> Vec<u32> {
    let mut size = 0;
    if GdipGetPropertyItemSize(image, PropertyTagFrameDelay, &mut size) != 0 || size == 0 {
        return Vec::new();
    }
    // Align the buffer for the PropertyItem header returned by GDI+.
    let mut buffer = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
    let item = buffer.as_mut_ptr().cast::<PropertyItem>();
    if GdipGetPropertyItem(image, PropertyTagFrameDelay, size, item) != 0
        || u32::from((*item).r#type) != PropertyTagTypeLong
        || (*item).value.is_null()
    {
        return Vec::new();
    }
    let count = count.min((*item).length as usize / size_of::<u32>());
    let bytes = (*item).value.cast::<u32>();
    (0..count)
        .map(|index| bytes.add(index).read_unaligned())
        .collect()
}

#[derive(Default)]
pub struct Dancer {
    builtin: OnceCell<Option<DanceGif>>,
    custom: OnceCell<Option<DanceGif>>,
}

impl Dancer {
    pub fn custom_path() -> PathBuf {
        Config::path().with_file_name("music-indicator.gif")
    }

    pub unsafe fn animation(&self, mode: Indicator) -> Option<&DanceGif> {
        if mode == Indicator::Classic {
            return None;
        }
        if mode == Indicator::Custom {
            if let Some(gif) = self.custom.get_or_init(|| {
                let bytes = read_gif(&Self::custom_path()).ok()?;
                DanceGif::load(&bytes, 0.)
            }) {
                return Some(gif);
            }
        }
        self.builtin
            .get_or_init(|| DanceGif::load(BUILTIN_GIF, 26.))
            .as_ref()
    }

    pub unsafe fn import(&mut self, source: &Path) -> Result<(), &'static str> {
        let data = read_gif(source)?;
        let gif = DanceGif::load(&data, 0.).ok_or(
            "GIF okunamadı veya çok büyük. En fazla 1024 × 1024 piksel ve 600 kare kullanılabilir.",
        )?;
        let path = Self::custom_path();
        save_gif(&path, &data).map_err(|_| "GIF ayar klasörüne kaydedilemedi.")?;
        self.custom = OnceCell::from(Some(gif));
        Ok(())
    }
}

fn read_gif(path: &Path) -> Result<Vec<u8>, &'static str> {
    let file = File::open(path).map_err(|_| "GIF dosyası açılamadı.")?;
    let mut data = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|_| "GIF dosyası okunamadı.")?;
    if data.len() as u64 > MAX_BYTES {
        return Err("GIF dosyası 16 MB veya daha küçük olmalı.");
    }
    Ok(data)
}

fn save_gif(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let pending = path.with_file_name(format!("music-indicator-{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&pending)?;
    let written = file.write_all(data);
    drop(file);
    let replaced = written.and_then(|_| fs::rename(&pending, path));
    if replaced.is_err() {
        let _ = fs::remove_file(pending);
    }
    replaced
}
