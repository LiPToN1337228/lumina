mod audio;
mod video;

use crate::state::SharedState;
use audio::LuminaAudioStream;
use parking_lot::Mutex;
use rust_airplay::{
    AudioConfig, AudioStream, RenderError, Renderer, VideoConfig, VideoStream, Volume,
};
use video::LuminaVideoStream;

pub struct LuminaRenderer {
    state: SharedState,
    volume: Mutex<f32>,
}

impl LuminaRenderer {
    pub fn new(state: SharedState) -> Self {
        Self {
            state,
            volume: Mutex::new(1.0),
        }
    }
}

impl std::fmt::Debug for LuminaRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LuminaRenderer").finish_non_exhaustive()
    }
}

impl Renderer for LuminaRenderer {
    fn open_audio(&self, config: AudioConfig) -> Result<Box<dyn AudioStream>, RenderError> {
        let volume = *self.volume.lock();
        log::info!(
            "audio open: codec={:?} rate={} ch={} spf={}",
            config.codec,
            config.sample_rate,
            config.channels,
            config.samples_per_frame
        );
        Ok(Box::new(LuminaAudioStream::open(
            config,
            volume,
            self.state.clone(),
        )?))
    }

    fn open_video(&self, config: VideoConfig) -> Result<Box<dyn VideoStream>, RenderError> {
        log::info!(
            "video open: codec={:?} size={}x{}",
            config.codec,
            config.width.unwrap_or(0),
            config.height.unwrap_or(0)
        );
        self.state.set_phase(crate::state::Phase::Mirroring);
        self.state
            .set_status("Mirroring", "Decoding AirPlay stream…");
        Ok(Box::new(LuminaVideoStream::open(
            config,
            self.state.clone(),
        )?))
    }

    fn set_volume(&self, volume: Volume) -> Result<(), RenderError> {
        let level = volume.level() as f32;
        *self.volume.lock() = level;
        self.state.set_volume(level);
        Ok(())
    }
}
