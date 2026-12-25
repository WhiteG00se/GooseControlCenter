use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_FACTORY_OPTIONS,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory1, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::Foundation::Numerics::Matrix3x2;
use windows::core::{Interface, PCWSTR};

use super::icon::load_app_icon;
use super::widgets::Rect;

#[derive(Clone, Copy)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a)
    }

    fn to_d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.0,
            g: self.1,
            b: self.2,
            a: self.3,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextStyle {
    Title,
    Body,
    BodyMedium,
    Small,
    Caption,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct GlassRenderer {
    _d3d: ID3D11Device,
    _d2d_factory: ID2D1Factory1,
    _d2d_device: ID2D1Device,
    ctx: ID2D1DeviceContext,
    swapchain: IDXGISwapChain1,
    dcomp: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    brush: ID2D1SolidColorBrush,
    app_icon: ID2D1Bitmap1,
    fmt_title: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_body_med: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_caption: IDWriteTextFormat,
    width_px: u32,
    height_px: u32,
    dpi: f32,
}

impl GlassRenderer {
    pub fn new(hwnd: HWND, width_px: u32, height_px: u32, dpi: f32) -> Result<Self, String> {
        let width_px = width_px.max(1);
        let height_px = height_px.max(1);

        let d3d = create_d3d_device()?;
        let dxgi_device: IDXGIDevice = d3d.cast().map_err(|e| format!("DXGI device cast: {e}"))?;
        let adapter = unsafe { dxgi_device.GetAdapter() }
            .map_err(|e| format!("DXGI GetAdapter: {e}"))?;
        let dxgi_factory: IDXGIFactory2 = unsafe { adapter.GetParent() }
            .map_err(|e| format!("DXGI GetParent factory: {e}"))?;

        let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width_px,
            Height: height_px,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };
        let swapchain = unsafe { dxgi_factory.CreateSwapChainForComposition(&d3d, &sc_desc, None) }
            .map_err(|e| format!("CreateSwapChainForComposition: {e}"))?;

        let d2d_factory: ID2D1Factory1 = unsafe {
            D2D1CreateFactory(
                D2D1_FACTORY_TYPE_SINGLE_THREADED,
                Some(&D2D1_FACTORY_OPTIONS::default()),
            )
        }
        .map_err(|e| format!("D2D1CreateFactory: {e}"))?;

        let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi_device) }
            .map_err(|e| format!("D2D CreateDevice: {e}"))?;
        let ctx = unsafe { d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE) }
            .map_err(|e| format!("D2D CreateDeviceContext: {e}"))?;
        unsafe {
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            ctx.SetDpi(dpi, dpi);
        }

        let dcomp: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device) }
            .map_err(|e| format!("DCompositionCreateDevice: {e}"))?;
        let dcomp_target = unsafe { dcomp.CreateTargetForHwnd(hwnd, true) }
            .map_err(|e| format!("DComp CreateTargetForHwnd: {e}"))?;
        let dcomp_visual = unsafe { dcomp.CreateVisual() }
            .map_err(|e| format!("DComp CreateVisual: {e}"))?;
        unsafe {
            dcomp_visual
                .SetContent(&swapchain)
                .map_err(|e| format!("DComp SetContent: {e}"))?;
            dcomp_target
                .SetRoot(&dcomp_visual)
                .map_err(|e| format!("DComp SetRoot: {e}"))?;
            dcomp.Commit().map_err(|e| format!("DComp Commit: {e}"))?;
        }

        let brush = unsafe { ctx.CreateSolidColorBrush(&Rgba(1.0, 1.0, 1.0, 1.0).to_d2d(), None) }
            .map_err(|e| format!("CreateSolidColorBrush: {e}"))?;

        let app_icon = load_app_icon(&ctx)?;

        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
            .map_err(|e| format!("DWriteCreateFactory: {e}"))?;

        let fmt_title = make_format(&dwrite, 16.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        let fmt_body = make_format(&dwrite, 13.0, DWRITE_FONT_WEIGHT_REGULAR)?;
        let fmt_body_med = make_format(&dwrite, 13.0, DWRITE_FONT_WEIGHT_MEDIUM)?;
        let fmt_small = make_format(&dwrite, 12.0, DWRITE_FONT_WEIGHT_MEDIUM)?;
        let fmt_caption = make_format(&dwrite, 11.5, DWRITE_FONT_WEIGHT_REGULAR)?;

        let mut renderer = Self {
            _d3d: d3d,
            _d2d_factory: d2d_factory,
            _d2d_device: d2d_device,
            ctx,
            swapchain,
            dcomp,
            _dcomp_target: dcomp_target,
            _dcomp_visual: dcomp_visual,
            brush,
            app_icon,
            fmt_title,
            fmt_body,
            fmt_body_med,
            fmt_small,
            fmt_caption,
            width_px,
            height_px,
            dpi,
        };
        renderer.bind_backbuffer()?;
        Ok(renderer)
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32, dpi: f32) -> Result<(), String> {
        let w = width_px.max(1);
        let h = height_px.max(1);
        let same_dpi = dpi == self.dpi;
        self.dpi = dpi;
        unsafe {
            self.ctx.SetDpi(dpi, dpi);
        }
        if same_dpi && w == self.width_px && h == self.height_px {
            return Ok(());
        }
        self.width_px = w;
        self.height_px = h;
        unsafe {
            self.ctx.SetTarget(None);
            self.swapchain
                .ResizeBuffers(0, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, Default::default())
                .map_err(|e| format!("ResizeBuffers: {e}"))?;
        }
        self.bind_backbuffer()?;
        unsafe {
            let _ = self.dcomp.Commit();
        }
        Ok(())
    }

    fn bind_backbuffer(&mut self) -> Result<(), String> {
        let surface: IDXGISurface = unsafe { self.swapchain.GetBuffer(0) }
            .map_err(|e| format!("SwapChain GetBuffer: {e}"))?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: self.dpi,
            dpiY: self.dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: Default::default(),
        };
        let bitmap = unsafe { self.ctx.CreateBitmapFromDxgiSurface(&surface, Some(&props)) }
            .map_err(|e| format!("CreateBitmapFromDxgiSurface: {e}"))?;
        unsafe {
            self.ctx.SetTarget(&bitmap);
        }
        Ok(())
    }

    pub fn begin_frame(&self) {
        unsafe {
            self.ctx.BeginDraw();
            self.ctx.SetTransform(&Matrix3x2::identity());
            self.ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    pub fn end_frame(&self) -> Result<(), String> {
        unsafe {
            self.ctx
                .EndDraw(None, None)
                .map_err(|e| format!("D2D EndDraw: {e}"))?;
            self.swapchain
                .Present(1, Default::default())
                .ok()
                .map_err(|e| format!("DXGI Present: {e}"))?;
        }
        Ok(())
    }

    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.ctx.FillRectangle(
                &D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                &self.brush,
            );
        }
    }

    pub fn fill_round_rect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.ctx.FillRoundedRectangle(&rr, &self.brush);
        }
    }

    /// Fills `rect` with a gradient that runs from `from` at its left edge to `to` at `end_x`.
    pub fn fill_round_rect_gradient(&self, rect: Rect, radius: f32, end_x: f32, from: Rgba, to: Rgba) {
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: from.to_d2d() },
            D2D1_GRADIENT_STOP { position: 1.0, color: to.to_d2d() },
        ];
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: rect.x, y: 0.0 },
            endPoint: D2D_POINT_2F { x: end_x, y: 0.0 },
        };
        let shape = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x,
                top: rect.y,
                right: rect.x + rect.w,
                bottom: rect.y + rect.h,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            let target: &ID2D1RenderTarget = &self.ctx;
            let brush = target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .and_then(|stops| target.CreateLinearGradientBrush(&line, None, &stops));
            if let Ok(brush) = brush {
                self.ctx.FillRoundedRectangle(&shape, &brush);
            }
        }
    }

    pub fn stroke_round_rect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        stroke: f32,
        color: Rgba,
    ) {
        let half = stroke * 0.5;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x + half,
                top: y + half,
                right: x + w - half,
                bottom: y + h - half,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.ctx
                .DrawRoundedRectangle(&rr, &self.brush, stroke, None);
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, color: Rgba) {
        let ellipse = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.ctx.FillEllipse(&ellipse, &self.brush);
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Rgba) {
        unsafe {
            self.brush.SetColor(&color.to_d2d());
            self.ctx.DrawLine(
                D2D_POINT_2F { x: x1, y: y1 },
                D2D_POINT_2F { x: x2, y: y2 },
                &self.brush,
                width,
                None,
            );
        }
    }

    pub fn draw_app_icon(&self, x: f32, y: f32, size: f32) {
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + size,
            bottom: y + size,
        };
        unsafe {
            self.ctx.DrawBitmap(
                &self.app_icon,
                Some(&rect),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        }
    }

    pub fn push_clip(&self, x: f32, y: f32, w: f32, h: f32) {
        unsafe {
            self.ctx.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.ctx.PopAxisAlignedClip();
        }
    }

    pub fn draw_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        style: TextStyle,
        align: Align,
        color: Rgba,
    ) {
        let fmt = match style {
            TextStyle::Title => &self.fmt_title,
            TextStyle::Body => &self.fmt_body,
            TextStyle::BodyMedium => &self.fmt_body_med,
            TextStyle::Small => &self.fmt_small,
            TextStyle::Caption => &self.fmt_caption,
        };
        let dw_align = match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            let _ = fmt.SetTextAlignment(dw_align);
            self.brush.SetColor(&color.to_d2d());
            self.ctx.DrawText(
                &wide,
                fmt,
                &rect,
                &self.brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

fn create_d3d_device() -> Result<ID3D11Device, String> {
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    let mut device: Option<ID3D11Device> = None;
    let hw = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    };
    if hw.is_ok() {
        if let Some(d) = device {
            return Ok(d);
        }
    }
    let mut warp: Option<ID3D11Device> = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            None,
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut warp),
            None,
            None,
        )
        .map_err(|e| format!("D3D11CreateDevice (WARP): {e}"))?;
    }
    warp.ok_or_else(|| "D3D11CreateDevice returned null".to_string())
}

fn make_format(
    factory: &IDWriteFactory,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
) -> Result<IDWriteTextFormat, String> {
    let family: Vec<u16> = "Segoe UI Variable Text\0".encode_utf16().collect();
    let locale: Vec<u16> = "en-US\0".encode_utf16().collect();
    let fmt = unsafe {
        factory.CreateTextFormat(
            PCWSTR(family.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            PCWSTR(locale.as_ptr()),
        )
    }
    .map_err(|e| format!("CreateTextFormat: {e}"))?;
    unsafe {
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    }
    Ok(fmt)
}
