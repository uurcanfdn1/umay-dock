//! Compositor-backed glass clipped to Umay Dock's drawn outlines.
use super::*;
use std::{cell::RefCell, collections::HashMap};
use windows::{
    core::{implement, Interface, Ref, Result},
    Graphics::{IGeometrySource2D, IGeometrySource2D_Impl},
    System::DispatcherQueueController,
    Win32::{
        Foundation::{E_INVALIDARG, HWND as WinHwnd},
        Graphics::Direct2D::{Common::*, *},
        System::WinRT::{
            Composition::ICompositorDesktopInterop,
            CreateDispatcherQueueController, DispatcherQueueOptions,
            Graphics::Direct2D::{IGeometrySource2DInterop, IGeometrySource2DInterop_Impl},
            DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
        },
    },
    UI::Composition::{
        CompositionBorderMode, CompositionPath, Compositor, Desktop::DesktopWindowTarget,
        SpriteVisual,
    },
};
use windows_numerics::Vector2;
use windows_sys::Win32::Graphics::GdiPlus::{
    PathPointTypeBezier as PATH_BEZIER, PathPointTypeLine as PATH_LINE,
    PathPointTypeStart as PATH_START,
};

#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct GeometrySource {
    geometry: ID2D1Geometry,
    points: Vec<Vector2>,
    types: Vec<u8>,
}

impl IGeometrySource2D_Impl for GeometrySource_Impl {}
impl IGeometrySource2DInterop_Impl for GeometrySource_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.geometry.clone())
    }
    fn TryGetGeometryUsingFactory(&self, factory: Ref<'_, ID2D1Factory>) -> Result<ID2D1Geometry> {
        unsafe { path_geometry(factory.ok()?, &self.points, &self.types) }
    }
}

unsafe fn path_geometry(
    factory: &ID2D1Factory,
    points: &[Vector2],
    types: &[u8],
) -> Result<ID2D1Geometry> {
    let geometry = factory.CreatePathGeometry()?;
    let sink = geometry.Open()?;
    sink.SetFillMode(D2D1_FILL_MODE_WINDING);
    let mut index = 0;
    let mut figure_open = false;
    while index < points.len() {
        let kind = types[index] as i32 & PathPointTypePathTypeMask;
        match kind {
            PATH_START => {
                if figure_open {
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                }
                sink.BeginFigure(points[index], D2D1_FIGURE_BEGIN_FILLED);
                figure_open = true;
            }
            PATH_LINE => sink.AddLine(points[index]),
            PATH_BEZIER if index + 2 < points.len() => {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: points[index],
                    point2: points[index + 1],
                    point3: points[index + 2],
                });
                index += 2;
            }
            _ => return Err(E_INVALIDARG.into()),
        }
        if types[index] as i32 & PathPointTypeCloseSubpath != 0 {
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            figure_open = false;
        }
        index += 1;
    }
    if figure_open {
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
    }
    sink.Close()?;
    geometry.cast()
}

struct Renderer {
    compositor: Compositor,
    factory: ID2D1Factory,
    _dispatcher: DispatcherQueueController,
}
impl Renderer {
    unsafe fn new() -> Result<Self> {
        let dispatcher = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })?;
        Ok(Self {
            compositor: Compositor::new()?,
            factory: D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?,
            _dispatcher: dispatcher,
        })
    }

    unsafe fn clip(&self, sprite: &SpriteVisual, path: *mut GpPath, scale: f32) -> Result<()> {
        let mut count = 0;
        if GdipGetPointCount(path, &mut count) != 0 || count <= 0 {
            return Err(E_INVALIDARG.into());
        }
        let mut raw_points = vec![PointF::default(); count as usize];
        let mut types = vec![0u8; count as usize];
        if GdipGetPathPoints(path, raw_points.as_mut_ptr(), count) != 0
            || GdipGetPathTypes(path, types.as_mut_ptr(), count) != 0
        {
            return Err(E_INVALIDARG.into());
        }
        let points: Vec<_> = raw_points
            .iter()
            .map(|point| Vector2 {
                X: point.X * scale,
                Y: point.Y * scale,
            })
            .collect();
        let source: IGeometrySource2D = GeometrySource {
            geometry: path_geometry(&self.factory, &points, &types)?,
            points,
            types,
        }
        .into();
        let composition_path = CompositionPath::Create(&source)?;
        let geometry = self
            .compositor
            .CreatePathGeometryWithPath(&composition_path)?;
        sprite.SetClip(&self.compositor.CreateGeometricClipWithGeometry(&geometry)?)
    }
}

struct Layer {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    sprite: SpriteVisual,
    shape: Option<[u32; 4]>,
    rect: [i32; 4],
    opacity: u8,
}
impl Layer {
    unsafe fn new(renderer: &Renderer) -> Result<Self> {
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            wide("UmayDockWindow").as_ptr(),
            wide("Umay Dock · Buzlu cam").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        let bind = || -> Result<_> {
            let native = WinHwnd(hwnd);
            let enabled: BOOL = 1;
            let status = windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                hwnd,
                windows_sys::Win32::Graphics::Dwm::DWMWA_USE_HOSTBACKDROPBRUSH as u32,
                (&enabled as *const BOOL).cast(),
                size_of::<BOOL>() as u32,
            );
            windows::core::HRESULT(status).ok()?;
            let interop: ICompositorDesktopInterop = renderer.compositor.cast()?;
            let target = interop.CreateDesktopWindowTarget(native, true)?;
            let sprite = renderer.compositor.CreateSpriteVisual()?;
            sprite.SetBorderMode(CompositionBorderMode::Soft)?;
            sprite.SetBrush(&renderer.compositor.CreateHostBackdropBrush()?)?;
            target.SetRoot(&sprite)?;
            Ok((target, sprite))
        };
        match bind() {
            Ok((target, sprite)) => Ok(Self {
                hwnd,
                _target: target,
                sprite,
                shape: None,
                rect: [0; 4],
                opacity: 255,
            }),
            Err(error) => {
                DestroyWindow(hwnd);
                Err(error)
            }
        }
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

#[derive(Default)]
pub struct Backdrops {
    layers: RefCell<HashMap<usize, Option<Layer>>>,
    renderer: RefCell<Option<Option<Renderer>>>,
}

impl Backdrops {
    pub fn forget(&self, hwnd: HWND) {
        self.layers.borrow_mut().remove(&(hwnd as usize));
    }

    pub unsafe fn hide(&self, hwnd: HWND) {
        if let Some(Some(layer)) = self.layers.borrow().get(&(hwnd as usize)) {
            if IsWindowVisible(layer.hwnd) == 0 {
                return;
            }
            ShowWindow(layer.hwnd, SW_HIDE);
        }
    }

    pub unsafe fn move_visible(&self, hwnd: HWND, origin: POINT) {
        let mut layers = self.layers.borrow_mut();
        let Some(Some(layer)) = layers.get_mut(&(hwnd as usize)) else {
            return;
        };
        if IsWindowVisible(layer.hwnd) != 0
            && (layer.rect[0] != origin.x || layer.rect[1] != origin.y)
            && SetWindowPos(
                layer.hwnd,
                null_mut(),
                origin.x,
                origin.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            ) != 0
        {
            layer.rect[0] = origin.x;
            layer.rect[1] = origin.y;
        }
    }

    pub unsafe fn sync(
        &self,
        hwnd: HWND,
        canvas: &Canvas,
        origin: POINT,
        path: *mut GpPath,
        scale: f32,
        shape: [u32; 4],
        opacity: u8,
    ) {
        if hwnd.is_null() {
            return;
        }
        let mut renderer = self.renderer.borrow_mut();
        let Some(renderer) = renderer.get_or_insert_with(|| Renderer::new().ok()) else {
            return;
        };
        let mut layers = self.layers.borrow_mut();
        let Some(layer) = layers
            .entry(hwnd as usize)
            .or_insert_with(|| Layer::new(renderer).ok())
        else {
            return;
        };
        if layer.opacity != opacity && layer.sprite.SetOpacity(f32::from(opacity) / 255.).is_ok() {
            layer.opacity = opacity;
        }
        let size_changed = layer.rect[2] != canvas.w || layer.rect[3] != canvas.h;
        if layer.shape != Some(shape) || size_changed {
            if renderer.clip(&layer.sprite, path, scale).is_err()
                || layer
                    .sprite
                    .SetSize(Vector2 {
                        X: canvas.w as f32,
                        Y: canvas.h as f32,
                    })
                    .is_err()
            {
                ShowWindow(layer.hwnd, SW_HIDE);
                return;
            }
            let region = frost::region_for_path(canvas, path);
            if !region.is_null() && SetWindowRgn(layer.hwnd, region, 0) == 0 {
                DeleteObject(region);
            }
            layer.shape = Some(shape);
        }
        let position = [origin.x, origin.y, canvas.w, canvas.h];
        if layer.rect != position || IsWindowVisible(layer.hwnd) == 0 {
            SetWindowPos(
                layer.hwnd,
                hwnd,
                position[0],
                position[1],
                position[2],
                position[3],
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            layer.rect = position;
        }
    }
}
