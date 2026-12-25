use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_PROPERTIES1, ID2D1Bitmap1, ID2D1DeviceContext,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GdiFlush, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyIcon, DrawIconEx, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW,
};
use windows::core::{Error, PCWSTR};

const ICON_PX: u32 = 256;

/// Loads the embedded exe icon at its largest size as a Direct2D bitmap.
pub fn load_app_icon(ctx: &ID2D1DeviceContext) -> Result<ID2D1Bitmap1, String> {
    load(ctx).map_err(|e| format!("Load app icon: {e}"))
}

fn load(ctx: &ID2D1DeviceContext) -> windows::core::Result<ID2D1Bitmap1> {
    let size = ICON_PX as i32;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size, // top-down
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };
    unsafe {
        let module = GetModuleHandleW(None)?;
        let id = PCWSTR(1 as *const u16);
        let icon = HICON(LoadImageW(module, id, IMAGE_ICON, size, size, LR_DEFAULTCOLOR)?.0);

        let dc = CreateCompatibleDC(None);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let result = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0).and_then(|dib| {
            // Drawing onto the zeroed (transparent) DIB yields premultiplied BGRA.
            let old = SelectObject(dc, dib);
            let bitmap = DrawIconEx(dc, 0, 0, icon, size, size, 0, None, DI_NORMAL).and_then(|()| {
                if !GdiFlush().as_bool() {
                    return Err(Error::from_win32());
                }
                let px = D2D_SIZE_U { width: ICON_PX, height: ICON_PX };
                ctx.CreateBitmap(px, Some(bits), ICON_PX * 4, &props)
            });
            SelectObject(dc, old);
            let _ = DeleteObject(dib);
            bitmap
        });
        let _ = DeleteDC(dc);
        let _ = DestroyIcon(icon);
        result
    }
}
