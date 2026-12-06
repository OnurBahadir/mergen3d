//! GPU device creation shared by the app and headless tools/tests.

#[derive(Debug, thiserror::Error)]
pub enum GpuInitError {
    #[error("no suitable GPU adapter: {0}")]
    Adapter(#[from] wgpu::RequestAdapterError),
    #[error("could not create the GPU device: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
}

/// Picks the GPU. `WGPU_ADAPTER_NAME` (substring of the adapter name) and
/// `WGPU_POWER_PREF` override the default, which is the high-performance GPU;
/// CI uses them to select a software adapter (WARP or lavapipe).
pub async fn pick_adapter(
    instance: &wgpu::Instance,
    compatible_surface: Option<&wgpu::Surface<'_>>,
) -> Result<wgpu::Adapter, GpuInitError> {
    if std::env::var_os("WGPU_ADAPTER_NAME").is_some() {
        return Ok(wgpu::util::initialize_adapter_from_env(instance, compatible_surface).await?);
    }
    let options = wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::from_env()
            .unwrap_or(wgpu::PowerPreference::HighPerformance),
        compatible_surface,
        ..Default::default()
    };
    Ok(instance.request_adapter(&options).await?)
}

/// Optional features the renderer uses when the adapter has them:
/// conservative depth for impostors (Vulkan, GLES).
pub const OPTIONAL_FEATURES: wgpu::Features = wgpu::Features::SHADER_EARLY_DEPTH_TEST;

/// Requests a device with the adapter's full limits, so large instance
/// buffers (millions of atoms) are not capped by the WebGPU defaults, and
/// with the [`OPTIONAL_FEATURES`] the adapter supports.
pub async fn request_device(
    adapter: &wgpu::Adapter,
) -> Result<(wgpu::Device, wgpu::Queue), GpuInitError> {
    let desc = wgpu::DeviceDescriptor {
        label: Some("mergen3d"),
        required_features: adapter.features() & OPTIONAL_FEATURES,
        required_limits: adapter.limits(),
        experimental_features: wgpu::ExperimentalFeatures::default(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
    };
    Ok(adapter.request_device(&desc).await?)
}

/// A device without a window, for offscreen rendering and tests.
#[derive(Debug)]
pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl GpuContext {
    /// Honors `WGPU_BACKEND` and the adapter variables of [`pick_adapter`].
    pub async fn headless() -> Result<Self, GpuInitError> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pick_adapter(&instance, None).await?;
        let (device, queue) = request_device(&adapter).await?;
        Ok(Self { instance, adapter, device, queue })
    }
}
