use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Pairing,
    Mirroring,
}

#[derive(Clone)]
pub struct SharedState {
    inner: Arc<Inner>,
}

struct Inner {
    phase: Mutex<Phase>,
    status: Mutex<String>,
    detail: Mutex<String>,
    pin: Mutex<String>,
    frame: Mutex<Option<FrameBuffer>>,
    width: AtomicU32,
    height: AtomicU32,
    frames: AtomicU64,
    fps: AtomicU32,
    volume: Mutex<f32>,
    mirroring: AtomicBool,
}

#[derive(Clone)]
pub struct FrameBuffer {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

impl SharedState {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                phase: Mutex::new(Phase::Idle),
                status: Mutex::new("Waiting for iPhone".into()),
                detail: Mutex::new("Control Center → Screen Mirroring → Lumina".into()),
                pin: Mutex::new(String::new()),
                frame: Mutex::new(None),
                width: AtomicU32::new(0),
                height: AtomicU32::new(0),
                frames: AtomicU64::new(0),
                fps: AtomicU32::new(0),
                volume: Mutex::new(1.0),
                mirroring: AtomicBool::new(false),
            }),
        }
    }

    pub fn set_phase(&self, phase: Phase) {
        *self.inner.phase.lock() = phase;
        self.inner
            .mirroring
            .store(phase == Phase::Mirroring, Ordering::Relaxed);
    }

    pub fn phase(&self) -> Phase {
        *self.inner.phase.lock()
    }

    pub fn set_status(&self, status: impl Into<String>, detail: impl Into<String>) {
        *self.inner.status.lock() = status.into();
        *self.inner.detail.lock() = detail.into();
    }

    pub fn status(&self) -> (String, String) {
        (self.inner.status.lock().clone(), self.inner.detail.lock().clone())
    }

    pub fn set_pin(&self, pin: impl Into<String>) {
        *self.inner.pin.lock() = pin.into();
        self.set_phase(Phase::Pairing);
        self.set_status(
            "Enter this PIN on your iPhone",
            "A one-time code is required to pair",
        );
    }

    pub fn clear_pin(&self) {
        self.inner.pin.lock().clear();
    }

    pub fn pin(&self) -> String {
        self.inner.pin.lock().clone()
    }

    pub fn push_frame(&self, width: u32, height: u32, rgba: Vec<u8>) {
        self.inner.width.store(width, Ordering::Relaxed);
        self.inner.height.store(height, Ordering::Relaxed);
        self.inner.frames.fetch_add(1, Ordering::Relaxed);
        *self.inner.frame.lock() = Some(FrameBuffer {
            width,
            height,
            rgba: rgba.into(),
        });
        if self.inner.phase.lock().clone() != Phase::Mirroring {
            self.set_phase(Phase::Mirroring);
            self.clear_pin();
            self.set_status("Mirroring", "iPhone connected");
        }
    }

    pub fn take_frame(&self) -> Option<FrameBuffer> {
        self.inner.frame.lock().clone()
    }

    pub fn resolution(&self) -> (u32, u32) {
        (
            self.inner.width.load(Ordering::Relaxed),
            self.inner.height.load(Ordering::Relaxed),
        )
    }

    pub fn set_fps(&self, fps: u32) {
        self.inner.fps.store(fps, Ordering::Relaxed);
    }

    pub fn fps(&self) -> u32 {
        self.inner.fps.load(Ordering::Relaxed)
    }

    pub fn frame_count(&self) -> u64 {
        self.inner.frames.load(Ordering::Relaxed)
    }

    pub fn set_volume(&self, volume: f32) {
        *self.inner.volume.lock() = volume.clamp(0.0, 1.0);
    }

    pub fn volume(&self) -> f32 {
        *self.inner.volume.lock()
    }

    pub fn end_session(&self) {
        *self.inner.frame.lock() = None;
        self.inner.width.store(0, Ordering::Relaxed);
        self.inner.height.store(0, Ordering::Relaxed);
        self.set_phase(Phase::Idle);
        self.clear_pin();
        self.set_status(
            "Waiting for iPhone",
            "Control Center → Screen Mirroring → Lumina",
        );
    }
}
