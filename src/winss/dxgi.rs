use image::RgbaImage;
use windows_058::{
    core::{Error, Interface, Result, HRESULT},
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HMODULE, RPC_E_CHANGED_MODE},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::{
                D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
                D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
                D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
            },
            Dxgi::{
                Common::{
                    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_ROTATE180,
                    DXGI_MODE_ROTATION_ROTATE270, DXGI_MODE_ROTATION_ROTATE90,
                },
                CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIOutput1,
                IDXGIOutputDuplication, DXGI_ERROR_NOT_FOUND, DXGI_OUTDUPL_FRAME_INFO,
            },
            Gdi::HMONITOR,
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            RoInitialize, RoUninitialize, RO_INIT_SINGLETHREADED,
        },
    },
};

pub fn capture_monitor(x: i32, y: i32, graphics_first: bool) -> Result<RgbaImage> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for adapter_index in 0.. {
            let adapter = match factory.EnumAdapters1(adapter_index) {
                Ok(adapter) => adapter,
                Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(error) => return Err(error),
            };
            for output_index in 0.. {
                let output = match adapter.EnumOutputs(output_index) {
                    Ok(output) => output,
                    Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(error) => return Err(error),
                };
                let desc = output.GetDesc()?;
                if desc.AttachedToDesktop.as_bool()
                    && (desc.DesktopCoordinates.left, desc.DesktopCoordinates.top) == (x, y)
                {
                    let (device, context) = create_device(&adapter)?;
                    let duplicate = || {
                        output
                            .cast::<IDXGIOutput1>()
                            .and_then(|output| capture_output(&output, &device, &context))
                    };
                    let compositor = || capture_graphics_monitor(desc.Monitor, &device, &context);
                    return if graphics_first {
                        usable_frame(compositor).or_else(|_| usable_frame(duplicate))
                    } else {
                        usable_frame(duplicate).or_else(|_| usable_frame(compositor))
                    };
                }
            }
        }
    }
    Err(Error::new(DXGI_ERROR_NOT_FOUND, "DXGI display not found"))
}

unsafe fn create_device(adapter: &IDXGIAdapter1) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut device = None;
    let mut context = None;
    D3D11CreateDevice(
        adapter,
        D3D_DRIVER_TYPE_UNKNOWN,
        HMODULE::default(),
        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        None,
        D3D11_SDK_VERSION,
        Some(&mut device),
        None,
        Some(&mut context),
    )?;
    let device = device.ok_or_else(|| capture_error("D3D11 device missing"))?;
    let context = context.ok_or_else(|| capture_error("D3D11 context missing"))?;
    Ok((device, context))
}

unsafe fn capture_output(
    output: &IDXGIOutput1,
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
) -> Result<RgbaImage> {
    let duplication = output.DuplicateOutput(device)?;
    let mut frame = None;
    duplication.AcquireNextFrame(350, &mut DXGI_OUTDUPL_FRAME_INFO::default(), &mut frame)?;
    let _frame_guard = FrameGuard(&duplication);
    let texture: ID3D11Texture2D = frame
        .ok_or_else(|| capture_error("DXGI frame missing"))?
        .cast()?;
    let image = read_texture(device, context, &texture)?;
    let rotation = duplication.GetDesc().Rotation;
    Ok(match rotation {
        DXGI_MODE_ROTATION_ROTATE90 => image::imageops::rotate90(&image),
        DXGI_MODE_ROTATION_ROTATE180 => image::imageops::rotate180(&image),
        DXGI_MODE_ROTATION_ROTATE270 => image::imageops::rotate270(&image),
        _ => image,
    })
}

fn usable_frame(capture: impl FnOnce() -> Result<RgbaImage>) -> Result<RgbaImage> {
    let image = capture()?;
    if has_rgb_content(&image) {
        Ok(image)
    } else {
        Err(capture_error("GPU capture produced a black frame"))
    }
}

fn has_rgb_content(image: &RgbaImage) -> bool {
    image
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[..3] != [0, 0, 0])
}

unsafe fn capture_graphics_monitor(
    monitor: HMONITOR,
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
) -> Result<RgbaImage> {
    let _apartment = RuntimeApartment::init()?;
    let factory = windows_058::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = factory.CreateForMonitor(monitor)?;
    let dxgi_device: IDXGIDevice = device.cast()?;
    let winrt_device: IDirect3DDevice =
        CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)?.cast()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &winrt_device,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        1,
        item.Size()?,
    )?;
    let session = pool.CreateCaptureSession(&item)?;
    let capture = CaptureSession { session, pool };
    let _ = capture.session.SetIsCursorCaptureEnabled(false);
    capture.session.StartCapture()?;
    let end = std::time::Instant::now() + std::time::Duration::from_millis(250);
    loop {
        if let Ok(frame) = capture.pool.TryGetNextFrame() {
            let surface: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            let texture: ID3D11Texture2D = surface.GetInterface()?;
            let image = read_texture(device, context, &texture);
            let _ = frame.Close();
            return image;
        }
        if std::time::Instant::now() >= end {
            return Err(capture_error(
                "Windows Graphics Capture did not produce a frame",
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

struct CaptureSession {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
}
impl Drop for CaptureSession {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

struct RuntimeApartment(bool);
impl RuntimeApartment {
    unsafe fn init() -> Result<Self> {
        match RoInitialize(RO_INIT_SINGLETHREADED) {
            Ok(()) => Ok(Self(true)),
            Err(error) if error.code() == RPC_E_CHANGED_MODE => Ok(Self(false)),
            Err(error) => Err(error),
        }
    }
}
impl Drop for RuntimeApartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                RoUninitialize();
            }
        }
    }
}

struct FrameGuard<'a>(&'a IDXGIOutputDuplication);

impl Drop for FrameGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.ReleaseFrame();
        }
    }
}

unsafe fn read_texture(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    texture: &ID3D11Texture2D,
) -> Result<RgbaImage> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    texture.GetDesc(&mut desc);
    if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
        || desc.Width == 0
        || desc.Height == 0
        || u64::from(desc.Width) * u64::from(desc.Height) > 100_000_000
    {
        return Err(capture_error("Unsupported DXGI frame size or format"));
    }
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
    desc.MiscFlags = 0;
    let mut staging = None;
    device.CreateTexture2D(&desc, None, Some(&mut staging))?;
    let staging = staging.ok_or_else(|| capture_error("D3D11 staging texture missing"))?;
    context.CopyResource(&staging, texture);
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
    let guard = MappedTexture {
        context,
        staging: &staging,
    };
    let row_bytes = desc.Width as usize * 4;
    let row_pitch = mapped.RowPitch as usize;
    if mapped.pData.is_null()
        || row_pitch < row_bytes
        || row_pitch
            .checked_mul(desc.Height as usize)
            .is_none_or(|length| length > isize::MAX as usize)
    {
        return Err(capture_error("Invalid D3D11 row pitch"));
    }
    let mut pixels = Vec::with_capacity(row_bytes * desc.Height as usize);
    for y in 0..desc.Height as usize {
        let row =
            std::slice::from_raw_parts(mapped.pData.cast::<u8>().add(y * row_pitch), row_bytes);
        for pixel in row.as_chunks::<4>().0 {
            pixels.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
        }
    }
    drop(guard);
    RgbaImage::from_raw(desc.Width, desc.Height, pixels)
        .ok_or_else(|| capture_error("Invalid D3D11 image buffer"))
}

struct MappedTexture<'a> {
    context: &'a ID3D11DeviceContext,
    staging: &'a ID3D11Texture2D,
}

impl Drop for MappedTexture<'_> {
    fn drop(&mut self) {
        unsafe {
            self.context.Unmap(self.staging, 0);
        }
    }
}

fn capture_error(message: &str) -> Error {
    Error::new(HRESULT(0x80004005_u32 as i32), message)
}
