use arboard::{Clipboard, ImageData};
use chrono::Local;
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder, RgbaImage};
use std::{
    borrow::Cow,
    fs::{self, OpenOptions},
    io::BufWriter,
    path::{Path, PathBuf},
};

pub fn copy(img: &RgbaImage) -> Result<(), String> {
    Clipboard::new()
        .and_then(|mut clipboard| {
            clipboard.set_image(ImageData {
                width: img.width() as usize,
                height: img.height() as usize,
                bytes: Cow::Borrowed(img.as_raw()),
            })
        })
        .map_err(|e| format!("Panoya kopyalanamadı: {e}"))
}

pub fn save(img: &RgbaImage, dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("Kayıt klasörü açılamadı: {e}"))?;
    let stamp = Local::now().format("%Y-%m-%d_%H-%M-%S_%3f").to_string();
    for suffix in 0..1000 {
        let name = if suffix == 0 {
            format!("Umay_{stamp}.png")
        } else {
            format!("Umay_{stamp}_{suffix}.png")
        };
        let path = dir.join(name);
        let file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Dosya oluşturulamadı: {e}")),
        };
        let mut writer = BufWriter::new(file);
        let result = PngEncoder::new(&mut writer)
            .write_image(
                img.as_raw(),
                img.width(),
                img.height(),
                ExtendedColorType::Rgba8,
            )
            .map_err(|e| e.to_string())
            .and_then(|()| std::io::Write::flush(&mut writer).map_err(|e| e.to_string()));
        drop(writer);
        if let Err(error) = result {
            let _ = fs::remove_file(&path);
            return Err(format!("PNG kaydedilemedi: {error}"));
        }
        return Ok(path);
    }
    Err("Benzersiz dosya adı oluşturulamadı.".into())
}
