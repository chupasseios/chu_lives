//! Shared Direct3D 11 device & WinRT `IDirect3DDevice` interop.
//! Enables zero-copy texture passing from Windows Graphics Capture -> D3D11 Video Processor -> Media Foundation Hardware Encoder.

use crate::CaptureError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Nvidia,
    Intel,
    Amd,
    Other(u32),
}

impl GpuVendor {
    pub fn from_pci_id(id: u32) -> Self {
        match id {
            0x10DE => Self::Nvidia,
            0x8086 => Self::Intel,
            0x1002 | 0x1022 => Self::Amd,
            other => Self::Other(other),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Intel => "Intel",
            Self::Amd => "AMD",
            Self::Other(_) => "GPU",
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Win32::Graphics::Direct3D::{
        D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
    };
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    };
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
    use windows_core::Interface;

    pub struct D3D11Context {
        pub device: ID3D11Device,
        pub context: ID3D11DeviceContext,
        pub dxgi_device: IDXGIDevice,
        pub winrt_device: IDirect3DDevice,
        pub adapter_name: String,
        pub vendor: GpuVendor,
    }

    // SAFETY: We enable `ID3D10Multithread::SetMultithreadProtected(true)` immediately upon creation,
    // which makes the D3D11 device & immediate context thread-safe across capture and encode threads.
    unsafe impl Send for D3D11Context {}
    unsafe impl Sync for D3D11Context {}

    impl D3D11Context {
        pub fn new() -> Result<Self, CaptureError> {
            let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            let mut actual_level = D3D_FEATURE_LEVEL::default();

            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;

            // Try hardware with video support first; fall back to BGRA-only if driver omits VIDEO_SUPPORT.
            let hr = unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    None,
                    flags,
                    Some(&feature_levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    Some(&mut actual_level),
                    Some(&mut context),
                )
            };

            if hr.is_err() {
                unsafe {
                    D3D11CreateDevice(
                        None,
                        D3D_DRIVER_TYPE_HARDWARE,
                        None,
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        Some(&feature_levels),
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        Some(&mut actual_level),
                        Some(&mut context),
                    )
                }
                .map_err(|e| CaptureError::D3D11(format!("D3D11CreateDevice failed: {e}")))?;
            }

            let device = device.ok_or_else(|| CaptureError::D3D11("null ID3D11Device".into()))?;
            let context =
                context.ok_or_else(|| CaptureError::D3D11("null ID3D11DeviceContext".into()))?;

            // Enable multithread protection for shared WGC + VideoProcessor + MediaFoundation usage.
            if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                unsafe {
                    let _ = mt.SetMultithreadProtected(true);
                }
            }

            let dxgi_device: IDXGIDevice = device
                .cast()
                .map_err(|e| CaptureError::D3D11(format!("cast IDXGIDevice: {e}")))?;

            let (adapter_name, vendor) = unsafe {
                if let Ok(adapter) = dxgi_device.GetAdapter() {
                    if let Ok(desc) = adapter.GetDesc() {
                        let end = desc
                            .Description
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(desc.Description.len());
                        let name = String::from_utf16_lossy(&desc.Description[..end]);
                        (name, GpuVendor::from_pci_id(desc.VendorId))
                    } else {
                        ("Unknown GPU".into(), GpuVendor::Other(0))
                    }
                } else {
                    ("Unknown GPU".into(), GpuVendor::Other(0))
                }
            };

            let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device) }
                .map_err(|e| {
                    CaptureError::D3D11(format!("CreateDirect3D11DeviceFromDXGIDevice: {e}"))
                })?;
            let winrt_device: IDirect3DDevice = inspectable
                .cast()
                .map_err(|e| CaptureError::D3D11(format!("cast IDirect3DDevice: {e}")))?;

            tracing::info!(
                adapter = %adapter_name,
                vendor = vendor.label(),
                "initialized shared D3D11 device for WGC and hardware encode"
            );

            Ok(Self {
                device,
                context,
                dxgi_device,
                winrt_device,
                adapter_name,
                vendor,
            })
        }
    }
}

#[cfg(windows)]
pub use imp::D3D11Context;

#[cfg(not(windows))]
pub struct D3D11Context {
    pub adapter_name: String,
    pub vendor: GpuVendor,
}

#[cfg(not(windows))]
impl D3D11Context {
    pub fn new() -> Result<Self, CaptureError> {
        Err(CaptureError::UnsupportedPlatform)
    }
}
