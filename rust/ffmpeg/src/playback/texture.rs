//! 设备帧保留 FFmpeg 引用。只有软件画布、截图或图形互操作失败时才生成主存副本。
use super::video::{Plane, download, planes};
use ffmpeg_next::frame;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};

pub struct YuvData(Storage);

enum Storage {
    Host(Vec<Plane>),
    Device {
        frame: frame::Video,
        enabled: Arc<AtomicBool>,
        host: OnceLock<Result<Vec<Plane>, ffmpeg_next::Error>>,
    },
}

impl YuvData {
    pub(super) fn host(planes: Vec<Plane>) -> Self {
        Self(Storage::Host(planes))
    }

    pub(super) fn device(frame: frame::Video, enabled: &Arc<AtomicBool>) -> Self {
        Self(Storage::Device {
            frame,
            enabled: enabled.clone(),
            host: OnceLock::new(),
        })
    }

    pub fn native(&self) -> bool {
        matches!(&self.0, Storage::Device{ enabled, .. } if enabled.load(Ordering::Relaxed))
    }

    pub fn download_error(&self) -> Option<ffmpeg_next::Error> {
        match &self.0 {
            Storage::Device { host, .. } => host.get()?.as_ref().err().copied(),
            Storage::Host(_) => None,
        }
    }

    pub fn planes(&self) -> &[Plane] {
        match &self.0 {
            Storage::Host(data) => data,
            Storage::Device {
                frame,
                enabled,
                host,
            } => host
                .get_or_init(|| {
                    download(frame)
                        .and_then(planes)
                        .inspect_err(|_| enabled.store(false, Ordering::Relaxed))
                })
                .as_deref()
                .unwrap_or_default(),
        }
    }
}

#[derive(Default)]
pub struct TextureUpload {
    #[cfg(cuda_gl)]
    handle: *mut std::ffi::c_void,
}

#[cfg(cuda_gl)]
unsafe extern "C" {
    fn vp_cuda_nv12(frame: *const ffmpeg_next::ffi::AVFrame) -> i32;
    fn vp_cuda_upload(
        state: *mut *mut std::ffi::c_void,
        frame: *const ffmpeg_next::ffi::AVFrame,
        textures: *const u32,
    ) -> i32;
    fn vp_cuda_close(state: *mut std::ffi::c_void);
}

pub(super) fn supported(frame: &frame::Video) -> bool {
    #[cfg(cuda_gl)]
    // SAFETY: 只检查由 FFmpeg 持有的帧和设备上下文。
    unsafe {
        vp_cuda_nv12(frame.as_ptr()) != 0
    }
    #[cfg(not(cuda_gl))]
    {
        let _ = frame;
        false
    }
}

impl TextureUpload {
    /// # Safety
    /// 当前 GL 上下文必须拥有两张尺寸匹配的 R8、RG8 纹理，重分配或销毁前必须先清除注册。
    pub unsafe fn upload(&mut self, data: &YuvData, textures: [u32; 2]) -> bool {
        #[cfg(cuda_gl)]
        if let Storage::Device { frame, enabled, .. } = &data.0 {
            let first = self.handle.is_null();
            // SAFETY: 当前线程独占注册句柄，帧引用一直保持到两张纹理解除映射。
            if unsafe { vp_cuda_upload(&mut self.handle, frame.as_ptr(), textures.as_ptr()) } != 0 {
                if first && std::env::var_os("VP_VIDEO_TRACE").is_some() {
                    eprintln!("CUDA OpenGL texture upload enabled");
                }
                return true;
            }
            enabled.store(false, Ordering::Relaxed);
            self.clear();
            eprintln!("CUDA 纹理注册或拷贝失败，改用主存上传");
        }
        #[cfg(not(cuda_gl))]
        let _ = (data, textures);
        false
    }

    pub fn clear(&mut self) {
        #[cfg(cuda_gl)]
        if !self.handle.is_null() {
            // SAFETY: 取走唯一的句柄，注销纹理并释放保留的设备引用。
            unsafe {
                vp_cuda_close(std::mem::take(&mut self.handle));
            }
        }
    }
}

impl Drop for TextureUpload {
    fn drop(&mut self) {
        self.clear();
    }
}
