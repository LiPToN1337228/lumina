use crate::state::SharedState;
use crate::yuv_convert::nv12_to_rgba8;
use bytes::Bytes;
use openipc_video::{
    EncodedAccessUnit, PlatformDecoder, SubmitOutcome, VideoDecoder, VideoTimestamp,
};
use parking_lot::Mutex;
use rust_airplay::{RenderError, VideoConfig, VideoFrame, VideoStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub struct LuminaVideoStream {
    tx: crossbeam_channel::Sender<VideoCmd>,
    closed: AtomicBool,
    _worker: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for LuminaVideoStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LuminaVideoStream")
            .field("closed", &self.closed.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

enum VideoCmd {
    Frame(VideoFrame),
    Flush,
    Close,
}

impl LuminaVideoStream {
    pub fn open(config: VideoConfig, state: SharedState) -> Result<Self, RenderError> {
        let codec = match config.codec {
            rust_airplay::VideoCodec::H264 => openipc_video::VideoCodec::H264,
            rust_airplay::VideoCodec::H265 => openipc_video::VideoCodec::H265,
            other => {
                return Err(RenderError::Unavailable(format!(
                    "unsupported video codec {other:?}"
                )));
            }
        };

        let (tx, rx) = crossbeam_channel::bounded::<VideoCmd>(8);
        let worker = thread::Builder::new()
            .name("lumina-video".into())
            .spawn(move || video_worker(rx, codec, state))
            .map_err(|e| RenderError::Unavailable(e.to_string()))?;

        Ok(Self {
            tx,
            closed: AtomicBool::new(false),
            _worker: Mutex::new(Some(worker)),
        })
    }
}

impl VideoStream for LuminaVideoStream {
    fn push(&self, frame: VideoFrame) -> Result<(), RenderError> {
        if self.closed.load(Ordering::Relaxed) {
            return Ok(());
        }
        match self.tx.try_send(VideoCmd::Frame(frame)) {
            Ok(()) => Ok(()),
            Err(crossbeam_channel::TrySendError::Full(_)) => {
                // Drop late frames rather than blocking the AirPlay reader.
                Ok(())
            }
            Err(crossbeam_channel::TrySendError::Disconnected(_)) => Ok(()),
        }
    }

    fn flush(&self) -> Result<(), RenderError> {
        let _ = self.tx.send(VideoCmd::Flush);
        Ok(())
    }

    fn close(&self) -> Result<(), RenderError> {
        self.closed.store(true, Ordering::Relaxed);
        let _ = self.tx.send(VideoCmd::Close);
        Ok(())
    }
}

impl Drop for LuminaVideoStream {
    fn drop(&mut self) {
        let _ = self.close();
        if let Some(handle) = self._worker.lock().take() {
            let _ = handle.join();
        }
    }
}

fn video_worker(
    rx: crossbeam_channel::Receiver<VideoCmd>,
    codec: openipc_video::VideoCodec,
    state: SharedState,
) {
    let mut decoder = match PlatformDecoder::new(Default::default()) {
        Ok(d) => d,
        Err(err) => {
            log::error!("Media Foundation decoder unavailable: {err}");
            state.set_status(
                "Decoder unavailable",
                "Windows Media Foundation H.264/HEVC decode failed to start",
            );
            return;
        }
    };

    let mut last_fps_tick = Instant::now();
    let mut frames_in_window = 0u32;
    let presented = AtomicU64::new(0);

    while let Ok(cmd) = rx.recv() {
        match cmd {
            VideoCmd::Close => break,
            VideoCmd::Flush => {
                let _ = decoder.flush();
            }
            VideoCmd::Frame(frame) => {
                let ts = VideoTimestamp::new(frame.timestamp as i64, 1 << 16)
                    .unwrap_or_else(|| VideoTimestamp::from_rtp((frame.timestamp >> 32) as u32));
                let unit = EncodedAccessUnit::new(
                    codec,
                    Bytes::from(frame.data),
                    ts,
                    frame.keyframe,
                );

                match decoder.submit(unit) {
                    Ok(
                        SubmitOutcome::Submitted
                        | SubmitOutcome::Reconfigured
                        | SubmitOutcome::WaitingForConfiguration
                        | SubmitOutcome::WaitingForKeyframe
                        | SubmitOutcome::DroppedForBackpressure,
                    ) => {}
                    Err(err) => {
                        log::warn!("decode submit failed: {err}");
                        continue;
                    }
                }

                while let Some(decoded) = decoder.latest_frame() {
                    let dims = decoded.dimensions();
                    match decoded.surface.copy_nv12() {
                        Ok(nv12) => {
                            let rgba = nv12_to_rgba8(
                                dims.width,
                                dims.height,
                                nv12.y_plane(),
                                nv12.uv_plane(),
                                nv12.stride(),
                            );
                            state.push_frame(dims.width, dims.height, rgba);
                            frames_in_window += 1;
                            presented.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(err) => log::warn!("NV12 readback failed: {err}"),
                    }
                }

                if last_fps_tick.elapsed() >= Duration::from_secs(1) {
                    state.set_fps(frames_in_window);
                    frames_in_window = 0;
                    last_fps_tick = Instant::now();
                }
            }
        }
    }

    state.end_session();
}
