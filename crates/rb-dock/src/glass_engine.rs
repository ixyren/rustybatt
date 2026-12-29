use crate::layered::present_layered_window;
use rb_core::HyperGlassParams;
use rb_icons::Canvas;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::CStr;
use std::mem::size_of;
use std::time::{Duration, Instant};
use windows::core::{Interface, PCSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_SRV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device,
    ID3D11DeviceContext, ID3D11PixelShader, ID3D11RasterizerState, ID3D11RenderTargetView,
    ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD,
    D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_CPU_ACCESS_WRITE,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CULL_NONE, D3D11_DEPTH_STENCIL_DESC,
    D3D11_FILL_SOLID, D3D11_FILTER_ANISOTROPIC, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_WRITE_DISCARD, D3D11_RASTERIZER_DESC,
    D3D11_RENDER_TARGET_VIEW_DESC, D3D11_RENDER_TARGET_VIEW_DESC_0, D3D11_RTV_DIMENSION_TEXTURE2D,
    D3D11_SAMPLER_DESC, D3D11_SDK_VERSION, D3D11_SHADER_RESOURCE_VIEW_DESC,
    D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_TEX2D_RTV, D3D11_TEX2D_SRV, D3D11_TEXTURE2D_DESC,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270,
    DXGI_MODE_ROTATION_ROTATE90, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, IDXGIAdapter1, IDXGIDevice, IDXGIFactory2, IDXGIOutput1,
    IDXGIOutputDuplication, IDXGISwapChain1, DXGI_CREATE_FACTORY_FLAGS, DXGI_ERROR_ACCESS_LOST,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, MonitorFromPoint,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HMONITOR,
    MONITOR_DEFAULTTOPRIMARY, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, WINDOW_EX_STYLE,
    WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP,
};

const SHADER_SOURCE: &str = include_str!("hyperglass.hlsl");
const MAX_MIPS: usize = 9;
const REGION_PAD_CSS: f32 = 28.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassSurfaceKind {
    DockIsland,
    Flyout,
    Toast,
}

#[derive(Debug, Clone, Copy)]
pub struct GlassRenderSpec {
    /// Card rectangle inside the window `(x, y, w, h)` in device pixels.
    pub card_rect: (f32, f32, f32, f32),
    /// Corner radius in device pixels.
    pub corner_radius_px: f32,
    /// Window DPI scale (`dpi / 96.0`).
    pub dpi_scale: f32,
    /// Theme tint color in sRGB 0..1.
    pub tint_rgb: [f32; 3],
    /// Live RustyFiles HyperGlass parameters.
    pub params: HyperGlassParams,
    /// Window role (tunes bezel width, rim gain, and outer drop shadow).
    pub kind: GlassSurfaceKind,
    /// Suppresses redundant outer drop shadow when embedded inside RustyFiles's dock bar.
    pub embedded_in_dock_bar: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GlassConstants {
    u_win: [f32; 4],
    u_reg: [f32; 4],
    u_shape: [f32; 4],
    u_a: [f32; 4],
    u_b: [f32; 4],
    u_c: [f32; 4],
    u_d: [f32; 4],
    u_tint: [f32; 4],
    u_pass: [f32; 4],
    u_ext: [f32; 4],
    u_sub: [f32; 4],
    u_opt: [f32; 4],
    u_effect: [f32; 4],
}

struct DesktopMirror {
    #[allow(dead_code)]
    hmon: HMONITOR,
    #[allow(dead_code)]
    adapter_matches: bool,
    dupl: Option<IDXGIOutputDuplication>,
    mirror_tex: ID3D11Texture2D,
    mirror_srv: ID3D11ShaderResourceView,
    mon_rect: RECT,
    src_w: u32,
    src_h: u32,
    rotation: u32,
    is_hdr: bool,
    last_retry: Instant,
    last_gdi_poll: Instant,
    seeded: bool,
}

struct DCompWindowSurface {
    #[allow(dead_code)]
    hwnd: HWND,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain1,
    backbuf_rtv: Option<ID3D11RenderTargetView>,
    ui_tex: Option<ID3D11Texture2D>,
    ui_srv: Option<ID3D11ShaderResourceView>,
    region_tex: Option<ID3D11Texture2D>,
    region_full_srv: Option<ID3D11ShaderResourceView>,
    region_rtvs: Vec<ID3D11RenderTargetView>,
    region_mip_srvs: Vec<ID3D11ShaderResourceView>,
    region_w: u32,
    region_h: u32,
    region_pad: i32,
    w: u32,
    h: u32,
    last_pos: (i32, i32),
    last_glass: Option<(GlassRenderSpec, f32)>,
}

pub struct GlassEngine {
    factory: IDXGIFactory2,
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    dcomp: IDCompositionDevice,
    vs: ID3D11VertexShader,
    ps_crop: ID3D11PixelShader,
    ps_down: ID3D11PixelShader,
    ps_glass: ID3D11PixelShader,
    ps_ui: ID3D11PixelShader,
    cb: ID3D11Buffer,
    s_lin: ID3D11SamplerState,
    s_ani: ID3D11SamplerState,
    rs_state: ID3D11RasterizerState,
    blend_premul: ID3D11BlendState,
    blend_opaque: ID3D11BlendState,
    ds_disabled: ID3D11DepthStencilState,
    mirrors: HashMap<isize, DesktopMirror>,
    surfaces: HashMap<isize, DCompWindowSurface>,
}

thread_local! {
    static ENGINE_STATE: RefCell<Option<Option<GlassEngine>>> = const { RefCell::new(None) };
}

fn compile_shader(entry: &str, target: &str) -> anyhow::Result<Vec<u8>> {
    let mut entry_c = entry.as_bytes().to_vec();
    entry_c.push(0);
    let mut target_c = target.as_bytes().to_vec();
    target_c.push(0);

    let mut code: Option<ID3DBlob> = None;
    let mut err: Option<ID3DBlob> = None;
    let hr = unsafe {
        D3DCompile(
            SHADER_SOURCE.as_ptr() as *const _,
            SHADER_SOURCE.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(entry_c.as_ptr()),
            PCSTR(target_c.as_ptr()),
            1 << 15, // D3DCOMPILE_OPTIMIZATION_LEVEL3
            0,
            &mut code,
            Some(&mut err),
        )
    };

    if hr.is_err() {
        let msg = err
            .as_ref()
            .map(|b| unsafe {
                CStr::from_ptr(b.GetBufferPointer() as *const i8)
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|| format!("{hr:?}"));
        anyhow::bail!("HLSL compile error in {entry}: {msg}");
    }

    let blob = code.ok_or_else(|| anyhow::anyhow!("D3DCompile returned empty blob for {entry}"))?;
    let bytes = unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize())
            .to_vec()
    };
    Ok(bytes)
}

fn find_adapter_for_monitor(
    factory: &IDXGIFactory2,
    hmon: HMONITOR,
) -> Option<(IDXGIAdapter1, IDXGIOutput1, RECT, u32)> {
    let mut ai = 0u32;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(ai) } {
        ai += 1;
        let mut oi = 0u32;
        while let Ok(output) = unsafe { adapter.EnumOutputs(oi) } {
            oi += 1;
            if let Ok(desc) = unsafe { output.GetDesc() } {
                if desc.Monitor == hmon {
                    let rot = if desc.Rotation == DXGI_MODE_ROTATION_ROTATE90 {
                        1
                    } else if desc.Rotation == DXGI_MODE_ROTATION_ROTATE180 {
                        2
                    } else if desc.Rotation == DXGI_MODE_ROTATION_ROTATE270 {
                        3
                    } else {
                        0
                    };
                    if let Ok(output1) = output.cast::<IDXGIOutput1>() {
                        return Some((adapter, output1, desc.DesktopCoordinates, rot));
                    }
                }
            }
        }
    }
    None
}

impl GlassEngine {
    pub fn new() -> anyhow::Result<Self> {
        unsafe {
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let primary = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let adapter_opt = find_adapter_for_monitor(&factory, primary).map(|(a, _, _, _)| a);

            let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut dev_opt: Option<ID3D11Device> = None;
            let mut ctx_opt: Option<ID3D11DeviceContext> = None;
            let mut chosen_level = D3D_FEATURE_LEVEL_11_0;

            let hr = if let Some(ref adapter) = adapter_opt {
                D3D11CreateDevice(
                    adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut dev_opt),
                    Some(&mut chosen_level),
                    Some(&mut ctx_opt),
                )
            } else {
                D3D11CreateDevice(
                    None,
                    windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut dev_opt),
                    Some(&mut chosen_level),
                    Some(&mut ctx_opt),
                )
            };
            hr?;
            let device = dev_opt.ok_or_else(|| anyhow::anyhow!("no D3D11 device"))?;
            let ctx = ctx_opt.ok_or_else(|| anyhow::anyhow!("no D3D11 context"))?;

            let dxgi_dev: IDXGIDevice = device.cast()?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_dev)?;

            let vs_bc = compile_shader("VSMain", "vs_5_0")?;
            let crop_bc = compile_shader("PSCrop", "ps_5_0")?;
            let down_bc = compile_shader("PSDown", "ps_5_0")?;
            let glass_bc = compile_shader("PSGlass", "ps_5_0")?;
            let ui_bc = compile_shader("PSUi", "ps_5_0")?;

            let mut vs: Option<ID3D11VertexShader> = None;
            let mut ps_crop: Option<ID3D11PixelShader> = None;
            let mut ps_down: Option<ID3D11PixelShader> = None;
            let mut ps_glass: Option<ID3D11PixelShader> = None;
            let mut ps_ui: Option<ID3D11PixelShader> = None;
            device.CreateVertexShader(&vs_bc, None, Some(&mut vs))?;
            device.CreatePixelShader(&crop_bc, None, Some(&mut ps_crop))?;
            device.CreatePixelShader(&down_bc, None, Some(&mut ps_down))?;
            device.CreatePixelShader(&glass_bc, None, Some(&mut ps_glass))?;
            device.CreatePixelShader(&ui_bc, None, Some(&mut ps_ui))?;

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<GlassConstants>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let mut cb: Option<ID3D11Buffer> = None;
            device.CreateBuffer(&cb_desc, None, Some(&mut cb))?;

            let lin_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut s_lin: Option<ID3D11SamplerState> = None;
            device.CreateSamplerState(&lin_desc, Some(&mut s_lin))?;

            let ani_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_ANISOTROPIC,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxAnisotropy: 16,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut s_ani: Option<ID3D11SamplerState> = None;
            device.CreateSamplerState(&ani_desc, Some(&mut s_ani))?;

            let rs_desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: true.into(),
                ..Default::default()
            };
            let mut rs_state: Option<ID3D11RasterizerState> = None;
            device.CreateRasterizerState(&rs_desc, Some(&mut rs_state))?;

            let mut blend_premul_desc = D3D11_BLEND_DESC::default();
            blend_premul_desc.RenderTarget[0].BlendEnable = true.into();
            blend_premul_desc.RenderTarget[0].SrcBlend = D3D11_BLEND_ONE;
            blend_premul_desc.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
            blend_premul_desc.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
            blend_premul_desc.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
            blend_premul_desc.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
            blend_premul_desc.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
            blend_premul_desc.RenderTarget[0].RenderTargetWriteMask =
                D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
            let mut blend_premul: Option<ID3D11BlendState> = None;
            device.CreateBlendState(&blend_premul_desc, Some(&mut blend_premul))?;

            let mut blend_opaque_desc = D3D11_BLEND_DESC::default();
            blend_opaque_desc.RenderTarget[0].BlendEnable = false.into();
            blend_opaque_desc.RenderTarget[0].RenderTargetWriteMask =
                D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
            let mut blend_opaque: Option<ID3D11BlendState> = None;
            device.CreateBlendState(&blend_opaque_desc, Some(&mut blend_opaque))?;

            let ds_desc = D3D11_DEPTH_STENCIL_DESC {
                DepthEnable: false.into(),
                StencilEnable: false.into(),
                ..Default::default()
            };
            let mut ds_disabled: Option<ID3D11DepthStencilState> = None;
            device.CreateDepthStencilState(&ds_desc, Some(&mut ds_disabled))?;

            Ok(Self {
                factory,
                device,
                ctx,
                dcomp,
                vs: vs.ok_or_else(|| anyhow::anyhow!("missing vertex shader"))?,
                ps_crop: ps_crop.ok_or_else(|| anyhow::anyhow!("missing PSCrop"))?,
                ps_down: ps_down.ok_or_else(|| anyhow::anyhow!("missing PSDown"))?,
                ps_glass: ps_glass.ok_or_else(|| anyhow::anyhow!("missing PSGlass"))?,
                ps_ui: ps_ui.ok_or_else(|| anyhow::anyhow!("missing PSUi"))?,
                cb: cb.ok_or_else(|| anyhow::anyhow!("missing constant buffer"))?,
                s_lin: s_lin.ok_or_else(|| anyhow::anyhow!("missing linear sampler"))?,
                s_ani: s_ani.ok_or_else(|| anyhow::anyhow!("missing anisotropic sampler"))?,
                rs_state: rs_state.ok_or_else(|| anyhow::anyhow!("missing rasterizer state"))?,
                blend_premul: blend_premul.ok_or_else(|| anyhow::anyhow!("missing premul blend state"))?,
                blend_opaque: blend_opaque.ok_or_else(|| anyhow::anyhow!("missing opaque blend state"))?,
                ds_disabled: ds_disabled.ok_or_else(|| anyhow::anyhow!("missing depth stencil state"))?,
                mirrors: HashMap::new(),
                surfaces: HashMap::new(),
            })
        }
    }

    fn device_adapter_luid(&self) -> Option<(i32, u32)> {
        unsafe {
            let dxgi_dev: IDXGIDevice = self.device.cast().ok()?;
            let adapter = dxgi_dev.GetAdapter().ok()?;
            let desc = adapter.GetDesc().ok()?;
            Some((desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart))
        }
    }

    fn ensure_mirror(&mut self, hmon: HMONITOR) -> Option<&mut DesktopMirror> {
        let key = hmon.0 as isize;
        if let Some(m) = self.mirrors.get(&key) {
            if m.dupl.is_some() || m.last_retry.elapsed() < Duration::from_millis(500) {
                return self.mirrors.get_mut(&key);
            }
        }

        let (adapter, output1, mon_rect, rotation) = find_adapter_for_monitor(&self.factory, hmon)?;
        let our_luid = self.device_adapter_luid();
        let target_luid = unsafe { adapter.GetDesc().ok() }
            .map(|d| (d.AdapterLuid.HighPart, d.AdapterLuid.LowPart));
        let adapter_matches = our_luid.is_some() && our_luid == target_luid;

        let dupl = if adapter_matches {
            unsafe { output1.DuplicateOutput(&self.device).ok() }
        } else {
            None
        };

        let (mut src_w, mut src_h, mut fmt, mut is_hdr) = (
            (mon_rect.right - mon_rect.left).max(1) as u32,
            (mon_rect.bottom - mon_rect.top).max(1) as u32,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            false,
        );
        if let Some(ref d) = dupl {
            let ddesc = unsafe { d.GetDesc() };
            if ddesc.ModeDesc.Width > 0 && ddesc.ModeDesc.Height > 0 {
                src_w = ddesc.ModeDesc.Width;
                src_h = ddesc.ModeDesc.Height;
            }
            fmt = ddesc.ModeDesc.Format;
            is_hdr = fmt == DXGI_FORMAT_R16G16B16A16_FLOAT;
            if fmt != DXGI_FORMAT_B8G8R8A8_UNORM
                && fmt != DXGI_FORMAT_R8G8B8A8_UNORM
                && fmt != DXGI_FORMAT_R16G16B16A16_FLOAT
            {
                fmt = DXGI_FORMAT_B8G8R8A8_UNORM;
            }
        }

        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: src_w,
            Height: src_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: fmt,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let mut mirror_tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.device
                .CreateTexture2D(&tex_desc, None, Some(&mut mirror_tex))
                .ok()?;
        }
        let mirror_tex = mirror_tex?;
        let mut mirror_srv: Option<ID3D11ShaderResourceView> = None;
        unsafe {
            self.device
                .CreateShaderResourceView(&mirror_tex, None, Some(&mut mirror_srv))
                .ok()?;
        }
        let mirror_srv = mirror_srv?;

        let mut m = DesktopMirror {
            hmon,
            adapter_matches,
            dupl,
            mirror_tex,
            mirror_srv,
            mon_rect,
            src_w,
            src_h,
            rotation,
            is_hdr,
            last_retry: Instant::now(),
            last_gdi_poll: Instant::now() - Duration::from_secs(1),
            seeded: false,
        };

        // Seed initial frame ONLY if DXGI reports a real accumulated frame; otherwise use GDI
        // so the very first glass frame is never all-black.
        if let Some(ref d) = m.dupl {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res = None;
            if unsafe { d.AcquireNextFrame(50, &mut info, &mut res) }.is_ok() {
                if info.AccumulatedFrames > 0 || info.LastPresentTime != 0 {
                    if let Some(r) = res {
                        if let Ok(tex) = r.cast::<ID3D11Texture2D>() {
                            unsafe {
                                self.ctx.CopyResource(&m.mirror_tex, &tex);
                            }
                            m.seeded = true;
                        }
                    }
                }
                let _ = unsafe { d.ReleaseFrame() };
            }
        }
        if !m.seeded && !m.is_hdr {
            self.seed_mirror_from_gdi(&mut m);
        }

        self.mirrors.insert(key, m);
        self.mirrors.get_mut(&key)
    }

    fn seed_mirror_from_gdi(&self, m: &mut DesktopMirror) {
        let w = (m.mon_rect.right - m.mon_rect.left).max(1);
        let h = (m.mon_rect.bottom - m.mon_rect.top).max(1);
        if w as u32 != m.src_w || h as u32 != m.src_h {
            return;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let screen_dc = GetDC(None);
            let mem_dc = CreateCompatibleDC(screen_dc);
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            if let Ok(hbm) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                if !bits.is_null() {
                    let old = SelectObject(mem_dc, hbm);
                    if BitBlt(
                        mem_dc,
                        0,
                        0,
                        w,
                        h,
                        screen_dc,
                        m.mon_rect.left,
                        m.mon_rect.top,
                        SRCCOPY,
                    )
                    .is_ok()
                    {
                        self.ctx.UpdateSubresource(
                            &m.mirror_tex,
                            0,
                            None,
                            bits,
                            (w * 4) as u32,
                            0,
                        );
                        m.seeded = true;
                    }
                    SelectObject(mem_dc, old);
                }
                let _ = DeleteObject(hbm);
            }
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
        }
    }

    fn acquire_mirror_frame(&mut self, hmon: HMONITOR) -> bool {
        let key = hmon.0 as isize;
        let needs_create = !self.mirrors.contains_key(&key)
            || self
                .mirrors
                .get(&key)
                .is_some_and(|m| m.dupl.is_none() && m.last_retry.elapsed() >= Duration::from_millis(500));
        if needs_create {
            let _ = self.ensure_mirror(hmon);
        }
        let Some(m) = self.mirrors.get_mut(&key) else {
            return false;
        };

        let Some(ref dupl) = m.dupl else {
            // Duplication unavailable or monitor on another adapter: throttled GDI fallback
            // so HyperGlass always reflects live desktop content and never goes stale/black.
            if !m.is_hdr && m.last_gdi_poll.elapsed() >= Duration::from_millis(80) {
                m.last_gdi_poll = Instant::now();
                let (mon_rect, src_w, src_h, mirror_tex) =
                    (m.mon_rect, m.src_w, m.src_h, m.mirror_tex.clone());
                let w = (mon_rect.right - mon_rect.left).max(1);
                let h = (mon_rect.bottom - mon_rect.top).max(1);
                if w as u32 == src_w && h as u32 == src_h {
                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: w,
                            biHeight: -h,
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    let mut ok = false;
                    unsafe {
                        let screen_dc = GetDC(None);
                        let mem_dc = CreateCompatibleDC(screen_dc);
                        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
                        if let Ok(hbm) =
                            CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                        {
                            if !bits.is_null() {
                                let old = SelectObject(mem_dc, hbm);
                                if BitBlt(
                                    mem_dc,
                                    0,
                                    0,
                                    w,
                                    h,
                                    screen_dc,
                                    mon_rect.left,
                                    mon_rect.top,
                                    SRCCOPY,
                                )
                                .is_ok()
                                {
                                    self.ctx.UpdateSubresource(
                                        &mirror_tex,
                                        0,
                                        None,
                                        bits,
                                        (w * 4) as u32,
                                        0,
                                    );
                                    ok = true;
                                }
                                SelectObject(mem_dc, old);
                            }
                            let _ = DeleteObject(hbm);
                        }
                        let _ = DeleteDC(mem_dc);
                        ReleaseDC(None, screen_dc);
                    }
                    if ok {
                        m.seeded = true;
                        return true;
                    }
                }
            }
            return false;
        };

        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res = None;
        let hr = unsafe { dupl.AcquireNextFrame(0, &mut info, &mut res) };
        match hr {
            Ok(()) => {
                let mut updated = false;
                if info.AccumulatedFrames > 0 || info.LastPresentTime != 0 || !m.seeded {
                    if let Some(r) = res {
                        if let Ok(tex) = r.cast::<ID3D11Texture2D>() {
                            unsafe {
                                self.ctx.CopyResource(&m.mirror_tex, &tex);
                            }
                            m.seeded = true;
                            updated = true;
                        }
                    }
                }
                let _ = unsafe { dupl.ReleaseFrame() };
                updated
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => false,
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                m.dupl = None;
                m.last_retry = Instant::now();
                false
            }
            Err(_) => {
                m.dupl = None;
                m.last_retry = Instant::now();
                false
            }
        }
    }

    fn ensure_surface(&mut self, hwnd: HWND, w: u32, h: u32) -> anyhow::Result<()> {
        let key = hwnd.0 as isize;
        if !self.surfaces.contains_key(&key) {
            unsafe {
                let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: w.max(2),
                    Height: h.max(2),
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
                    ..Default::default()
                };
                let swap_chain = self
                    .factory
                    .CreateSwapChainForComposition(&self.device, &sc_desc, None)?;
                let target = self.dcomp.CreateTargetForHwnd(hwnd, true)?;
                let visual = self.dcomp.CreateVisual()?;
                visual.SetContent(&swap_chain)?;
                target.SetRoot(&visual)?;
                self.dcomp.Commit()?;

                self.surfaces.insert(
                    key,
                    DCompWindowSurface {
                        hwnd,
                        _target: target,
                        _visual: visual,
                        swap_chain,
                        backbuf_rtv: None,
                        ui_tex: None,
                        ui_srv: None,
                        region_tex: None,
                        region_full_srv: None,
                        region_rtvs: Vec::new(),
                        region_mip_srvs: Vec::new(),
                        region_w: 0,
                        region_h: 0,
                        region_pad: 0,
                        w: 0,
                        h: 0,
                        last_pos: (i32::MIN, i32::MIN),
                        last_glass: None,
                    },
                );
            }
        }

        let surf = self
            .surfaces
            .get_mut(&key)
            .ok_or_else(|| anyhow::anyhow!("surface missing after insert"))?;
        if surf.w != w || surf.h != h || surf.backbuf_rtv.is_none() {
            surf.backbuf_rtv = None;
            surf.ui_tex = None;
            surf.ui_srv = None;
            unsafe {
                surf.swap_chain.ResizeBuffers(
                    2,
                    w.max(2),
                    h.max(2),
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG(0),
                )?;
                let backbuf: ID3D11Texture2D = surf.swap_chain.GetBuffer(0)?;
                let mut rtv: Option<ID3D11RenderTargetView> = None;
                self.device
                    .CreateRenderTargetView(&backbuf, None, Some(&mut rtv))?;
                surf.backbuf_rtv = rtv;

                let ui_desc = D3D11_TEXTURE2D_DESC {
                    Width: w.max(2),
                    Height: h.max(2),
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    ..Default::default()
                };
                let mut ui_tex: Option<ID3D11Texture2D> = None;
                self.device
                    .CreateTexture2D(&ui_desc, None, Some(&mut ui_tex))?;
                let ui_tex = ui_tex.ok_or_else(|| anyhow::anyhow!("missing ui texture"))?;
                let mut ui_srv: Option<ID3D11ShaderResourceView> = None;
                self.device
                    .CreateShaderResourceView(&ui_tex, None, Some(&mut ui_srv))?;
                surf.ui_tex = Some(ui_tex);
                surf.ui_srv = ui_srv;
            }
            surf.w = w;
            surf.h = h;
        }
        Ok(())
    }

    fn ensure_region_pyramid(
        device: &ID3D11Device,
        surf: &mut DCompWindowSurface,
        w: u32,
        h: u32,
        pad: i32,
    ) -> anyhow::Result<()> {
        let rw = (w + (pad.max(0) as u32) * 2).max(4);
        let rh = (h + (pad.max(0) as u32) * 2).max(4);
        if surf.region_w == rw && surf.region_h == rh && surf.region_tex.is_some() {
            surf.region_pad = pad;
            return Ok(());
        }

        let max_dim = rw.max(rh) as f32;
        let mips = ((max_dim.log2().floor() as usize) + 1).clamp(1, MAX_MIPS);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: rw,
            Height: rh,
            MipLevels: mips as u32,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };

        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        }
        let tex = tex.ok_or_else(|| anyhow::anyhow!("missing region texture"))?;

        let full_srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: mips as u32,
                },
            },
        };
        let mut full_srv: Option<ID3D11ShaderResourceView> = None;
        unsafe {
            device.CreateShaderResourceView(&tex, Some(&full_srv_desc), Some(&mut full_srv))?;
        }

        let mut rtvs = Vec::with_capacity(mips);
        let mut mip_srvs = Vec::with_capacity(mips);
        for mip in 0..mips {
            let rtv_desc = D3D11_RENDER_TARGET_VIEW_DESC {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_RTV {
                        MipSlice: mip as u32,
                    },
                },
            };
            let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_SRV {
                        MostDetailedMip: mip as u32,
                        MipLevels: 1,
                    },
                },
            };
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            let mut srv: Option<ID3D11ShaderResourceView> = None;
            unsafe {
                device.CreateRenderTargetView(&tex, Some(&rtv_desc), Some(&mut rtv))?;
                device.CreateShaderResourceView(&tex, Some(&srv_desc), Some(&mut srv))?;
            }
            rtvs.push(rtv.ok_or_else(|| anyhow::anyhow!("missing mip RTV"))?);
            mip_srvs.push(srv.ok_or_else(|| anyhow::anyhow!("missing mip SRV"))?);
        }

        surf.region_tex = Some(tex);
        surf.region_full_srv = full_srv;
        surf.region_rtvs = rtvs;
        surf.region_mip_srvs = mip_srvs;
        surf.region_w = rw;
        surf.region_h = rh;
        surf.region_pad = pad;
        Ok(())
    }

    #[allow(dead_code)]
    fn write_cb(&self, constants: &GlassConstants) {
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .ctx
                .Map(&self.cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                .is_ok()
            {
                std::ptr::copy_nonoverlapping(
                    constants as *const GlassConstants as *const u8,
                    mapped.pData as *mut u8,
                    size_of::<GlassConstants>(),
                );
                self.ctx.Unmap(&self.cb, 0);
            }
        }
    }

    fn render_surface_passes(
        ctx: &ID3D11DeviceContext,
        device: &ID3D11Device,
        vs: &ID3D11VertexShader,
        ps_crop: &ID3D11PixelShader,
        ps_down: &ID3D11PixelShader,
        ps_glass: &ID3D11PixelShader,
        ps_ui: &ID3D11PixelShader,
        cb: &ID3D11Buffer,
        s_lin: &ID3D11SamplerState,
        s_ani: &ID3D11SamplerState,
        rs_state: &ID3D11RasterizerState,
        blend_premul: &ID3D11BlendState,
        blend_opaque: &ID3D11BlendState,
        ds_disabled: &ID3D11DepthStencilState,
        dcomp: &IDCompositionDevice,
        surf: &mut DCompWindowSurface,
        mirror: Option<&DesktopMirror>,
        glass: Option<&GlassRenderSpec>,
        global_alpha: f32,
    ) -> anyhow::Result<()> {
        let w = surf.w;
        let h = surf.h;
        let (win_x, win_y) = surf.last_pos;
        let back_rtv = surf
            .backbuf_rtv
            .clone()
            .ok_or_else(|| anyhow::anyhow!("missing backbuf RTV"))?;
        let ui_srv = surf
            .ui_srv
            .clone()
            .ok_or_else(|| anyhow::anyhow!("missing ui SRV"))?;

        unsafe {
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(vs, None);
            ctx.VSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(s_lin.clone()), Some(s_ani.clone())]));
            ctx.RSSetState(rs_state);
            ctx.OMSetDepthStencilState(ds_disabled, 0);

            // Clear swapchain backbuffer to transparent (0,0,0,0)
            ctx.ClearRenderTargetView(&back_rtv, &[0.0, 0.0, 0.0, 0.0]);

            let mut base_cb = GlassConstants {
                u_win: [w as f32, h as f32, w as f32, h as f32],
                u_effect: [global_alpha.clamp(0.0, 1.0), 0.0, 0.0, 0.0],
                ..Default::default()
            };

            if let (Some(spec), Some(m)) = (glass, mirror) {
                let s = spec.dpi_scale.max(0.5);
                let pad = (REGION_PAD_CSS * s).round() as i32;
                Self::ensure_region_pyramid(device, surf, w, h, pad)?;
                let rw = surf.region_w;
                let rh = surf.region_h;
                let (reg_x, reg_y) = (
                    (win_x - m.mon_rect.left - pad) as f32,
                    (win_y - m.mon_rect.top - pad) as f32,
                );

                // Pass 1: PSCrop (desktop mirror -> region mip 0)
                let crop_cb = GlassConstants {
                    u_win: [w as f32, h as f32, rw as f32, rh as f32],
                    u_reg: [reg_x, reg_y, m.src_w as f32, m.src_h as f32],
                    u_pass: [m.rotation as f32, 0.0, rw as f32, rh as f32],
                    u_opt: [0.0, 0.0, if m.is_hdr { 1.0 } else { 0.0 }, 2.5],
                    ..Default::default()
                };
                write_cb_static(ctx, cb, &crop_cb);
                ctx.PSSetShaderResources(0, Some(&[None, None]));
                let vp0 = D3D11_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: rw as f32,
                    Height: rh as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                };
                ctx.RSSetViewports(Some(&[vp0]));
                ctx.OMSetBlendState(blend_opaque, None, 0xFFFF_FFFF);
                ctx.OMSetRenderTargets(Some(&[Some(surf.region_rtvs[0].clone())]), None);
                ctx.PSSetShader(ps_crop, None);
                ctx.PSSetShaderResources(0, Some(&[Some(m.mirror_srv.clone())]));
                ctx.Draw(3, 0);

                // Pass 2: PSDown (13-tap Jimenez mip pyramid)
                ctx.PSSetShader(ps_down, None);
                let mut sw = rw;
                let mut sh = rh;
                for mip in 1..surf.region_rtvs.len() {
                    let dw = (sw / 2).max(1);
                    let dh = (sh / 2).max(1);
                    let down_cb = GlassConstants {
                        u_pass: [
                            1.0 / (sw as f32),
                            1.0 / (sh as f32),
                            dw as f32,
                            dh as f32,
                        ],
                        ..Default::default()
                    };
                    write_cb_static(ctx, cb, &down_cb);
                    // Unbind SRV before changing RTV to avoid D3D11 read/write hazards.
                    ctx.PSSetShaderResources(0, Some(&[None]));
                    ctx.OMSetRenderTargets(Some(&[Some(surf.region_rtvs[mip].clone())]), None);
                    let vp = D3D11_VIEWPORT {
                        TopLeftX: 0.0,
                        TopLeftY: 0.0,
                        Width: dw as f32,
                        Height: dh as f32,
                        MinDepth: 0.0,
                        MaxDepth: 1.0,
                    };
                    ctx.RSSetViewports(Some(&[vp]));
                    ctx.PSSetShaderResources(0, Some(&[Some(surf.region_mip_srvs[mip - 1].clone())]));
                    ctx.Draw(3, 0);
                    sw = dw;
                    sh = dh;
                }

                // Pass 3: PSGlass (optical refraction + frost + tint + rim light + outer shadow)
                let (cx, cy, cw, ch) = spec.card_rect;
                let half_w_css = (cw * 0.5) / s;
                let half_h_css = (ch * 0.5) / s;
                let rad_css = spec.corner_radius_px / s;
                let shift_x = (cx + cw * 0.5) - (w as f32 * 0.5);
                let shift_y = (cy + ch * 0.5) - (h as f32 * 0.5);

                let (max_bezel, bezel_frac, zoom, rim_gain, sh_opacity, sh_off_y, sh_reach) =
                    match spec.kind {
                        GlassSurfaceKind::DockIsland => (
                            16.0,
                            0.38,
                            1.03,
                            0.34,
                            if spec.embedded_in_dock_bar { 0.0 } else { 0.34 },
                            2.0,
                            8.0,
                        ),
                        GlassSurfaceKind::Flyout => (24.0, 0.32, 1.0, 0.38, 0.44, 3.0, 12.0),
                        GlassSurfaceKind::Toast => (18.0, 0.38, 1.03, 0.36, 0.38, 2.5, 10.0),
                    };

                let frost_sigma = (spec.params.frost.clamp(0.0, 1.0) * 10.5).max(0.0);
                let depth = if spec.params.refraction <= 0.001 {
                    0.0
                } else {
                    (0.28 + spec.params.refraction * 1.15).clamp(0.0, 1.65)
                };
                let dispersion = (spec.params.refraction * 0.065).clamp(0.0, 0.09);
                let sat = (0.30_f32 + 1.08_f32 * spec.params.saturation).clamp(0.2, 2.0);
                let tint_a = (spec.params.tint * 0.32_f32).clamp(0.0, 0.58);
                let lum = (1.0_f32 - 0.14_f32 * spec.params.tint.clamp(0.0, 1.5)).clamp(0.72, 1.04);

                let glass_cb = GlassConstants {
                    u_win: [w as f32, h as f32, rw as f32, rh as f32],
                    u_reg: [reg_x, reg_y, m.src_w as f32, m.src_h as f32],
                    u_shape: [half_w_css, half_h_css, rad_css, s],
                    u_a: [depth, bezel_frac, max_bezel, zoom],
                    u_b: [dispersion, frost_sigma, sat, lum],
                    u_c: [0.94, rim_gain, 1.0, 0.20],
                    u_d: [-135.0, sh_opacity, sh_off_y, sh_reach],
                    u_tint: [spec.tint_rgb[0], spec.tint_rgb[1], spec.tint_rgb[2], tint_a],
                    u_ext: [0.0, 0.0, pad as f32, 0.0],
                    u_sub: [shift_x, shift_y, 0.0, 0.0],
                    u_opt: [0.0, 0.16, 0.0, 1.0],
                    u_effect: [global_alpha.clamp(0.0, 1.0), 0.0, 0.0, 0.0],
                    ..Default::default()
                };
                write_cb_static(ctx, cb, &glass_cb);
                base_cb.u_win = [w as f32, h as f32, rw as f32, rh as f32];

                ctx.PSSetShaderResources(0, Some(&[None]));
                ctx.OMSetRenderTargets(Some(&[Some(back_rtv.clone())]), None);
                let vp_win = D3D11_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: w as f32,
                    Height: h as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                };
                ctx.RSSetViewports(Some(&[vp_win]));
                ctx.OMSetBlendState(blend_premul, None, 0xFFFF_FFFF);
                ctx.PSSetShader(ps_glass, None);
                ctx.PSSetShaderResources(0, Some(&[surf.region_full_srv.clone()]));
                ctx.Draw(3, 0);
            } else {
                ctx.OMSetRenderTargets(Some(&[Some(back_rtv.clone())]), None);
                let vp_win = D3D11_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: w as f32,
                    Height: h as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                };
                ctx.RSSetViewports(Some(&[vp_win]));
                ctx.OMSetBlendState(blend_premul, None, 0xFFFF_FFFF);
            }

            // Pass 4: PSUi (premultiplied tiny-skia UI texture blended cleanly on top)
            write_cb_static(ctx, cb, &base_cb);
            ctx.PSSetShader(ps_ui, None);
            ctx.PSSetShaderResources(1, Some(&[Some(ui_srv)]));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None, None]));

            let _ = surf.swap_chain.Present(0, DXGI_PRESENT(0));
            let _ = dcomp.Commit();
        }
        Ok(())
    }

    pub fn present(
        &mut self,
        hwnd: HWND,
        x: i32,
        y: i32,
        canvas: &Canvas,
        global_alpha: f32,
        glass: Option<&GlassRenderSpec>,
    ) -> anyhow::Result<()> {
        let w = canvas.width().max(2);
        let h = canvas.height().max(2);
        self.ensure_surface(hwnd, w, h)?;

        let key = hwnd.0 as isize;
        let hmon = unsafe {
            MonitorFromPoint(
                POINT {
                    x: x + (w as i32) / 2,
                    y: y + (h as i32) / 2,
                },
                MONITOR_DEFAULTTOPRIMARY,
            )
        };
        if glass.is_some() {
            let _ = self.ensure_mirror(hmon);
            let _ = self.acquire_mirror_frame(hmon);
        }

        let surf = self
            .surfaces
            .get_mut(&key)
            .ok_or_else(|| anyhow::anyhow!("surface missing after insert"))?;
        let size_changed = surf.last_pos.0 != x || surf.last_pos.1 != y || surf.w != w || surf.h != h;
        surf.last_pos = (x, y);
        surf.last_glass = glass.copied().map(|g| (g, global_alpha));

        // Update HWND screen position/size (DirectComposition visual matches swapchain size)
        unsafe {
            let flags = if size_changed {
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER
            } else {
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOSIZE
            };
            let _ = SetWindowPos(hwnd, None, x, y, w as i32, h as i32, flags);
        }

        // Upload premultiplied RGBA pixels row-by-row respecting RowPitch
        let ui_tex = surf
            .ui_tex
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("missing ui texture on surface"))?;
        let src = canvas.pixmap.data();
        let row_bytes = (canvas.width() as usize) * 4;
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx
                .Map(ui_tex, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            let pitch = mapped.RowPitch as usize;
            let dst_base = mapped.pData as *mut u8;
            for row in 0..(canvas.height() as usize) {
                std::ptr::copy_nonoverlapping(
                    src.as_ptr().add(row * row_bytes),
                    dst_base.add(row * pitch),
                    row_bytes,
                );
            }
            self.ctx.Unmap(ui_tex, 0);
        }

        let mirror = if glass.is_some() {
            self.mirrors.get(&(hmon.0 as isize))
        } else {
            None
        };
        let surf = self
            .surfaces
            .get_mut(&key)
            .ok_or_else(|| anyhow::anyhow!("surface missing after insert"))?;
        Self::render_surface_passes(
            &self.ctx,
            &self.device,
            &self.vs,
            &self.ps_crop,
            &self.ps_down,
            &self.ps_glass,
            &self.ps_ui,
            &self.cb,
            &self.s_lin,
            &self.s_ani,
            &self.rs_state,
            &self.blend_premul,
            &self.blend_opaque,
            &self.ds_disabled,
            &self.dcomp,
            surf,
            mirror,
            glass,
            global_alpha,
        )
    }

    pub fn recomposite_glass_windows(&mut self, hwnds: &[HWND]) -> bool {
        if hwnds.is_empty() {
            return false;
        }
        // Collect unique monitors for visible glass windows
        let mut mons: Vec<HMONITOR> = Vec::new();
        for &hwnd in hwnds {
            if let Some(surf) = self.surfaces.get(&(hwnd.0 as isize)) {
                if surf.last_glass.is_none() {
                    continue;
                }
                let hmon = unsafe {
                    MonitorFromPoint(
                        POINT {
                            x: surf.last_pos.0 + (surf.w as i32) / 2,
                            y: surf.last_pos.1 + (surf.h as i32) / 2,
                        },
                        MONITOR_DEFAULTTOPRIMARY,
                    )
                };
                if !mons.contains(&hmon) {
                    mons.push(hmon);
                }
            }
        }

        let mut any_updated = false;
        for hmon in mons {
            if self.acquire_mirror_frame(hmon) {
                any_updated = true;
            }
        }
        if !any_updated {
            return false;
        }

        for &hwnd in hwnds {
            let key = hwnd.0 as isize;
            let Some((spec, alpha, hmon)) = self.surfaces.get(&key).and_then(|s| {
                s.last_glass.map(|(sp, a)| {
                    let hm = unsafe {
                        MonitorFromPoint(
                            POINT {
                                x: s.last_pos.0 + (s.w as i32) / 2,
                                y: s.last_pos.1 + (s.h as i32) / 2,
                            },
                            MONITOR_DEFAULTTOPRIMARY,
                        )
                    };
                    (sp, a, hm)
                })
            }) else {
                continue;
            };
            let mirror = self.mirrors.get(&(hmon.0 as isize));
            let Some(surf) = self.surfaces.get_mut(&key) else {
                continue;
            };
            let _ = Self::render_surface_passes(
                &self.ctx,
                &self.device,
                &self.vs,
                &self.ps_crop,
                &self.ps_down,
                &self.ps_glass,
                &self.ps_ui,
                &self.cb,
                &self.s_lin,
                &self.s_ani,
                &self.rs_state,
                &self.blend_premul,
                &self.blend_opaque,
                &self.ds_disabled,
                &self.dcomp,
                surf,
                mirror,
                Some(&spec),
                alpha,
            );
        }
        true
    }
}

fn write_cb_static(ctx: &ID3D11DeviceContext, cb: &ID3D11Buffer, constants: &GlassConstants) {
    unsafe {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        if ctx
            .Map(cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
            .is_ok()
        {
            std::ptr::copy_nonoverlapping(
                constants as *const GlassConstants as *const u8,
                mapped.pData as *mut u8,
                size_of::<GlassConstants>(),
            );
            ctx.Unmap(cb, 0);
        }
    }
}

fn with_engine<R>(f: impl FnOnce(Option<&mut GlassEngine>) -> R) -> R {
    ENGINE_STATE.with(|cell| {
        let mut opt = cell.borrow_mut();
        if opt.is_none() {
            *opt = Some(GlassEngine::new().ok());
        }
        match opt.as_mut() {
            Some(Some(eng)) => f(Some(eng)),
            _ => f(None),
        }
    })
}

pub fn is_gpu_compositor_available() -> bool {
    with_engine(|e| e.is_some())
}

pub fn window_ex_style_for_compositor() -> WINDOW_EX_STYLE {
    if is_gpu_compositor_available() {
        WS_EX_NOREDIRECTIONBITMAP
    } else {
        WS_EX_LAYERED
    }
}

pub fn present_window(
    hwnd: HWND,
    x: i32,
    y: i32,
    canvas: &Canvas,
    global_alpha: f32,
    glass: Option<&GlassRenderSpec>,
) {
    let ok = with_engine(|eng| {
        if let Some(e) = eng {
            e.present(hwnd, x, y, canvas, global_alpha, glass).is_ok()
        } else {
            false
        }
    });
    if !ok {
        present_layered_window(hwnd, x, y, canvas, global_alpha);
    }
}

pub fn acquire_live_glass_frame(hwnds: &[HWND]) -> bool {
    with_engine(|eng| {
        if let Some(e) = eng {
            let mut updated = false;
            let mut seen = Vec::new();
            for &hwnd in hwnds {
                if let Some(surf) = e.surfaces.get(&(hwnd.0 as isize)) {
                    let hmon = unsafe {
                        MonitorFromPoint(
                            POINT {
                                x: surf.last_pos.0 + (surf.w as i32) / 2,
                                y: surf.last_pos.1 + (surf.h as i32) / 2,
                            },
                            MONITOR_DEFAULTTOPRIMARY,
                        )
                    };
                    if !seen.contains(&hmon) {
                        seen.push(hmon);
                        if e.acquire_mirror_frame(hmon) {
                            updated = true;
                        }
                    }
                }
            }
            updated
        } else {
            false
        }
    })
}

pub fn refresh_live_glass_windows(hwnds: &[HWND]) -> bool {
    with_engine(|eng| {
        if let Some(e) = eng {
            e.recomposite_glass_windows(hwnds)
        } else {
            false
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_USAGE_STAGING,
    };

    #[test]
    fn compiles_all_hyperglass_shaders_and_inits_engine() {
        for (entry, profile) in [
            ("VSMain", "vs_5_0"),
            ("PSCrop", "ps_5_0"),
            ("PSDown", "ps_5_0"),
            ("PSGlass", "ps_5_0"),
            ("PSUi", "ps_5_0"),
        ] {
            let bc = compile_shader(entry, profile).expect(entry);
            assert!(!bc.is_empty(), "shader {entry} returned empty bytecode");
        }
        let Ok(eng) = GlassEngine::new() else {
            eprintln!("Skipping DComp init check (no D3D11/DComp adapter)");
            return;
        };
        let _ = eng;
    }

    #[test]
    fn renders_offscreen_hyperglass_preview_png() {
        let eng = match GlassEngine::new() {
            Ok(e) => e,
            Err(e) => {
                // Headless CI runners may lack a D3D11/DirectComposition adapter
                eprintln!("Skipping GPU preview test (no D3D11/DComp adapter): {e}");
                return;
            }
        };
        let w = 416u32;
        let h = 250u32;
        let bg_w = 512u32;
        let bg_h = 340u32;
        let mut bg = vec![0u8; (bg_w * bg_h * 4) as usize];
        for y in 0..bg_h {
            for x in 0..bg_w {
                let i = ((y * bg_w + x) * 4) as usize;
                let fx = x as f32 / bg_w as f32;
                let fy = y as f32 / bg_h as f32;
                let mut r = (24.0 + fx * 60.0 + ((fx * 9.0).sin() * 22.0).max(0.0)).clamp(0.0, 255.0);
                let mut g = (38.0 + fy * 70.0 + ((fy * 7.0 + fx * 4.0).cos() * 48.0).max(0.0)).clamp(0.0, 255.0);
                let mut b = (32.0 + (1.0 - fx) * 85.0).clamp(0.0, 255.0);
                // Bright diagonal accent ribbon + subtle vertical bars to prove real Snell bending
                if (fx - 0.12 - fy * 0.45).abs() < 0.045 {
                    r = 111.0; g = 207.0; b = 151.0;
                } else if (fx - 0.80).abs() < 0.035 {
                    r = 240.0; g = 185.0; b = 85.0;
                } else if y % 36 < 4 {
                    r = (r + 58.0).min(255.0);
                    g = (g + 64.0).min(255.0);
                    b = (b + 60.0).min(255.0);
                }
                bg[i] = b as u8;
                bg[i + 1] = g as u8;
                bg[i + 2] = r as u8;
                bg[i + 3] = 255;
            }
        }

        let mut ui = Canvas::new(w, h);
        let theme = rb_core::ThemePalette::hyper_glass();
        let pad = 16.0;
        let card = rb_icons::RectF::new(pad + 12.0, pad + 62.0, w as f32 - (pad + 12.0) * 2.0, 62.0);
        ui.fill_round_rect(card, 12.0, theme.card);
        ui.stroke_round_rect(card, 12.0, 1.0, theme.border);
        let ib = rb_icons::RectF::new(card.x + 12.0, card.y + 13.0, 36.0, 36.0);
        ui.fill_round_rect(ib, 10.0, rb_core::ColorRgba::rgba(255, 255, 255, 18));
        rb_icons::draw_device_icon(&mut ui.pixmap, rb_core::DeviceKind::Mouse, ib.x + 9.0, ib.y + 9.0, 18.0, theme.accent);
        ui.draw_text_vcenter("VXE NordicMouse 1K", ib.x + 47.0, card.y + 12.0, 20.0, 13.5, theme.text, &ui.fonts.semibold, None);
        ui.draw_text_vcenter("Ratón · 2.4 GHz", ib.x + 47.0, card.y + 32.0, 18.0, 11.5, theme.text_tertiary, &ui.fonts.regular, None);
        ui.draw_text_vcenter("90%", card.x + card.w - 44.0, card.y + 12.0, 20.0, 14.0, theme.accent, &ui.fonts.bold, None);
        ui.draw_text_vcenter("En reposo", card.x + card.w - 69.0, card.y + 32.0, 18.0, 11.2, theme.text_secondary, &ui.fonts.regular, None);

        let card2 = rb_icons::RectF::new(pad + 12.0, card.y + 68.0, card.w, 62.0);
        ui.fill_round_rect(card2, 12.0, theme.card);
        ui.stroke_round_rect(card2, 12.0, 1.0, theme.border);
        let ib2 = rb_icons::RectF::new(card2.x + 12.0, card2.y + 13.0, 36.0, 36.0);
        ui.fill_round_rect(ib2, 10.0, rb_core::ColorRgba::rgba(255, 255, 255, 18));
        rb_icons::draw_device_icon(&mut ui.pixmap, rb_core::DeviceKind::Keyboard, ib2.x + 9.0, ib2.y + 9.0, 18.0, theme.text);
        ui.draw_text_vcenter("Microdia Teclado", ib2.x + 47.0, card2.y + 12.0, 20.0, 13.5, theme.text, &ui.fonts.semibold, None);
        ui.draw_text_vcenter("Teclado · 2.4 GHz", ib2.x + 47.0, card2.y + 32.0, 18.0, 11.5, theme.text_tertiary, &ui.fonts.regular, None);
        ui.draw_text_vcenter("Sin reporte", card2.x + card2.w - 72.0, card2.y + 32.0, 18.0, 11.2, theme.text_secondary, &ui.fonts.regular, None);

        // Header
        ui.draw_text_vcenter("RustyBatt", pad + 42.0, pad, 52.0, 15.0, theme.text, &ui.fonts.bold, None);
        ui.fill_round_rect(rb_icons::RectF::new(pad + 1.0, pad + 51.0, w as f32 - pad * 2.0 - 2.0, 1.0), 0.0, theme.divider);

        let bg_desc = D3D11_TEXTURE2D_DESC {
            Width: bg_w, Height: bg_h, MipLevels: 1, ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let mut bg_tex = None;
        let mut bg_srv = None;
        unsafe {
            eng.device.CreateTexture2D(&bg_desc, None, Some(&mut bg_tex)).unwrap();
            let bg_tex = bg_tex.unwrap();
            eng.ctx.UpdateSubresource(&bg_tex, 0, None, bg.as_ptr() as *const _, bg_w * 4, 0);
            eng.device.CreateShaderResourceView(&bg_tex, None, Some(&mut bg_srv)).unwrap();
        }
        let bg_srv = bg_srv.unwrap();

        let out_desc = D3D11_TEXTURE2D_DESC {
            Width: w, Height: h, MipLevels: 1, ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let stg_desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..out_desc
        };
        let mut out_tex = None;
        let mut out_rtv = None;
        let mut stg_tex = None;
        let mut ui_tex = None;
        let mut ui_srv = None;
        unsafe {
            eng.device.CreateTexture2D(&out_desc, None, Some(&mut out_tex)).unwrap();
            let out_tex = out_tex.unwrap();
            eng.device.CreateRenderTargetView(&out_tex, None, Some(&mut out_rtv)).unwrap();
            eng.device.CreateTexture2D(&stg_desc, None, Some(&mut stg_tex)).unwrap();
            let ui_desc = D3D11_TEXTURE2D_DESC {
                Width: w, Height: h, MipLevels: 1, ArraySize: 1,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            eng.device.CreateTexture2D(&ui_desc, None, Some(&mut ui_tex)).unwrap();
            let ui_tex = ui_tex.unwrap();
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            eng.ctx.Map(&ui_tex, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped)).unwrap();
            for row in 0..(h as usize) {
                std::ptr::copy_nonoverlapping(
                    ui.pixmap.data().as_ptr().add(row * w as usize * 4),
                    (mapped.pData as *mut u8).add(row * mapped.RowPitch as usize),
                    w as usize * 4,
                );
            }
            eng.ctx.Unmap(&ui_tex, 0);
            eng.device.CreateShaderResourceView(&ui_tex, None, Some(&mut ui_srv)).unwrap();

            let mut rw = w + 56;
            let mut rh = h + 56;
            let mips = ((rw.max(rh) as f32).log2().floor() as usize + 1).clamp(1, MAX_MIPS);
            let rdesc = D3D11_TEXTURE2D_DESC {
                Width: rw, Height: rh, MipLevels: mips as u32, ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                ..Default::default()
            };
            let mut rtex = None;
            eng.device.CreateTexture2D(&rdesc, None, Some(&mut rtex)).unwrap();
            let rtex = rtex.unwrap();
            let mut full_srv = None;
            eng.device.CreateShaderResourceView(&rtex, Some(&D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: mips as u32 },
                },
            }), Some(&mut full_srv)).unwrap();
            let mut rtvs = Vec::new();
            let mut srvs = Vec::new();
            for m in 0..mips {
                let mut rtv = None;
                let mut srv = None;
                eng.device.CreateRenderTargetView(&rtex, Some(&D3D11_RENDER_TARGET_VIEW_DESC {
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_RTV { MipSlice: m as u32 } },
                }), Some(&mut rtv)).unwrap();
                eng.device.CreateShaderResourceView(&rtex, Some(&D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: m as u32, MipLevels: 1 } },
                }), Some(&mut srv)).unwrap();
                rtvs.push(rtv.unwrap());
                srvs.push(srv.unwrap());
            }

            let out_rtv = out_rtv.unwrap();
            let stg_tex = stg_tex.unwrap();
            let ui_srv = ui_srv.unwrap();
            let full_srv = full_srv.unwrap();

            eng.ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            eng.ctx.IASetInputLayout(None);
            eng.ctx.VSSetShader(&eng.vs, None);
            eng.ctx.VSSetConstantBuffers(0, Some(&[Some(eng.cb.clone())]));
            eng.ctx.PSSetConstantBuffers(0, Some(&[Some(eng.cb.clone())]));
            eng.ctx.PSSetSamplers(0, Some(&[Some(eng.s_lin.clone()), Some(eng.s_ani.clone())]));
            eng.ctx.RSSetState(&eng.rs_state);
            eng.ctx.OMSetDepthStencilState(&eng.ds_disabled, 0);
            eng.ctx.ClearRenderTargetView(&out_rtv, &[0.0, 0.0, 0.0, 0.0]);

            // Crop
            let reg_x = ((bg_w - w) / 2) as f32 - 28.0;
            let reg_y = ((bg_h - h) / 2) as f32 - 28.0;
            write_cb_static(&eng.ctx, &eng.cb, &GlassConstants {
                u_win: [w as f32, h as f32, rw as f32, rh as f32],
                u_reg: [reg_x, reg_y, bg_w as f32, bg_h as f32],
                ..Default::default()
            });
            eng.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: rw as f32, Height: rh as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
            eng.ctx.OMSetBlendState(&eng.blend_opaque, None, 0xFFFF_FFFF);
            eng.ctx.OMSetRenderTargets(Some(&[Some(rtvs[0].clone())]), None);
            eng.ctx.PSSetShader(&eng.ps_crop, None);
            eng.ctx.PSSetShaderResources(0, Some(&[Some(bg_srv)]));
            eng.ctx.Draw(3, 0);

            // Downsample
            eng.ctx.PSSetShader(&eng.ps_down, None);
            let mut sw = rw;
            let mut sh = rh;
            for m in 1..mips {
                let dw = (sw / 2).max(1);
                let dh = (sh / 2).max(1);
                write_cb_static(&eng.ctx, &eng.cb, &GlassConstants {
                    u_pass: [1.0 / sw as f32, 1.0 / sh as f32, dw as f32, dh as f32],
                    ..Default::default()
                });
                eng.ctx.PSSetShaderResources(0, Some(&[None]));
                eng.ctx.OMSetRenderTargets(Some(&[Some(rtvs[m].clone())]), None);
                eng.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: dw as f32, Height: dh as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
                eng.ctx.PSSetShaderResources(0, Some(&[Some(srvs[m - 1].clone())]));
                eng.ctx.Draw(3, 0);
                sw = dw;
                sh = dh;
            }

            // Glass
            let p = theme.glass;
            write_cb_static(&eng.ctx, &eng.cb, &GlassConstants {
                u_win: [w as f32, h as f32, rw as f32, rh as f32],
                u_reg: [reg_x, reg_y, bg_w as f32, bg_h as f32],
                u_shape: [(w as f32 - 32.0) * 0.5, (h as f32 - 32.0) * 0.5, 14.0, 1.0],
                u_a: [(0.28 + p.refraction * 1.15).clamp(0.0, 1.65), 0.32, 24.0, 1.0],
                u_b: [(p.refraction * 0.065).clamp(0.0, 0.09), p.frost * 10.5, 0.30 + 1.08 * p.saturation, 1.0 - 0.14 * p.tint],
                u_c: [0.94, 0.38, 1.0, 0.20],
                u_d: [-135.0, 0.44, 3.0, 12.0],
                u_tint: [theme.window.r as f32 / 255.0, theme.window.g as f32 / 255.0, theme.window.b as f32 / 255.0, (p.tint * 0.32).clamp(0.0, 0.58)],
                u_ext: [0.0, 0.0, 28.0, 0.0],
                u_sub: [0.0, 0.0, 0.0, 0.0],
                u_opt: [0.0, 0.16, 0.0, 1.0],
                u_effect: [1.0, 0.0, 0.0, 0.0],
                ..Default::default()
            });
            eng.ctx.PSSetShaderResources(0, Some(&[None]));
            eng.ctx.OMSetRenderTargets(Some(&[Some(out_rtv.clone())]), None);
            eng.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w as f32, Height: h as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
            eng.ctx.OMSetBlendState(&eng.blend_premul, None, 0xFFFF_FFFF);
            eng.ctx.PSSetShader(&eng.ps_glass, None);
            eng.ctx.PSSetShaderResources(0, Some(&[Some(full_srv)]));
            eng.ctx.Draw(3, 0);

            // UI overlay
            write_cb_static(&eng.ctx, &eng.cb, &GlassConstants {
                u_win: [w as f32, h as f32, rw as f32, rh as f32],
                u_effect: [1.0, 0.0, 0.0, 0.0],
                ..Default::default()
            });
            eng.ctx.PSSetShader(&eng.ps_ui, None);
            eng.ctx.PSSetShaderResources(1, Some(&[Some(ui_srv)]));
            eng.ctx.Draw(3, 0);

            // Readback & composite over background for visual inspection PNG
            eng.ctx.CopyResource(&stg_tex, &out_tex);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            eng.ctx.Map(&stg_tex, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            let ox = ((bg_w - w) / 2) as usize;
            let oy = ((bg_h - h) / 2) as usize;
            for y in 0..(h as usize) {
                let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w as usize * 4);
                for x in 0..(w as usize) {
                    let si = x * 4;
                    let bi = ((oy + y) * bg_w as usize + (ox + x)) * 4;
                    let sa = row[si + 3] as f32 / 255.0;
                    let inv = 1.0 - sa;
                    let di = (y * w as usize + x) * 4;
                    rgba[di] = (row[si + 2] as f32 + bg[bi + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                    rgba[di + 1] = (row[si + 1] as f32 + bg[bi + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                    rgba[di + 2] = (row[si] as f32 + bg[bi] as f32 * inv).clamp(0.0, 255.0) as u8;
                    rgba[di + 3] = 255;
                }
            }
            eng.ctx.Unmap(&stg_tex, 0);

            // Suppress unused warning on rw/rh mut
            let _ = (&mut rw, &mut rh);

            let out_path = std::env::temp_dir().join("rustybatt_preview_hyperglass_gpu.png");
            let file = std::fs::File::create(&out_path).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        }
    }
}
