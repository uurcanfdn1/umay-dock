use super::*;

pub unsafe fn region_for_path(canvas: &Canvas, path: *mut GpPath) -> HRGN {
    let mut region = null_mut();
    let mut mask = null_mut();
    if GdipCreateRegionPath(path, &mut region) == 0 {
        GdipGetRegionHRgn(region, canvas.g, &mut mask);
        GdipDeleteRegion(region);
    }
    mask
}

#[derive(Default)]
pub struct Frost {
    pub backdrops: backdrop::Backdrops,
}

impl Frost {
    pub fn forget(&self, hwnd: HWND) {
        self.backdrops.forget(hwnd);
    }

    pub unsafe fn present_panel(
        &self,
        hwnd: HWND,
        canvas: &Canvas,
        origin: POINT,
        opacity: u8,
        frost_radius: Option<f32>,
    ) {
        canvas.present_alpha(hwnd, origin.x, origin.y, opacity);
        if let Some(radius) = frost_radius {
            let scale = canvas.scale;
            let path = rounded(
                0.,
                0.,
                canvas.w as f32 / scale,
                canvas.h as f32 / scale,
                radius,
            );
            self.backdrops.sync(
                hwnd,
                canvas,
                origin,
                path,
                scale,
                [radius.to_bits(), scale.to_bits(), 0, 0],
                opacity,
            );
            GdipDeletePath(path);
        } else {
            self.backdrops.hide(hwnd);
        }
    }
}
