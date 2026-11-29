use crate::state::SharedState;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use fdk_aac_rs::decoder::{DecodeFlags, Decoder as AacDecoder, DecoderError};
use parking_lot::Mutex;
use rust_airplay::{AudioCodec, AudioConfig, AudioFrame, AudioStream, RenderError};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

/// AirPlay AAC-ELD AudioSpecificConfig used by UxPlay / rust-airplay-gstream (44.1 kHz stereo).
const AAC_ELD_ASC: &[u8] = &[0xf8, 0xe8, 0x50, 0x00];

pub struct LuminaAudioStream {
    tx: crossbeam_channel::Sender<AudioCmd>,
    closed: AtomicBool,
    _worker: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for LuminaAudioStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LuminaAudioStream")
            .field("closed", &self.closed.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

enum AudioCmd {
    Frame(AudioFrame),
    Flush,
    Close,
}

impl LuminaAudioStream {
    pub fn open(
        config: AudioConfig,
        volume: f32,
        state: SharedState,
    ) -> Result<Self, RenderError> {
        let (tx, rx) = crossbeam_channel::bounded::<AudioCmd>(64);
        let worker = thread::Builder::new()
            .name("lumina-audio".into())
            .spawn(move || audio_worker(rx, config, volume, state))
            .map_err(|e| RenderError::Unavailable(e.to_string()))?;

        Ok(Self {
            tx,
            closed: AtomicBool::new(false),
            _worker: Mutex::new(Some(worker)),
        })
    }
}

impl AudioStream for LuminaAudioStream {
    fn push(&self, frame: AudioFrame) -> Result<(), RenderError> {
        if self.closed.load(Ordering::Relaxed) {
            return Ok(());
        }
        match self.tx.try_send(AudioCmd::Frame(frame)) {
            Ok(()) | Err(crossbeam_channel::TrySendError::Full(_)) => Ok(()),
            Err(crossbeam_channel::TrySendError::Disconnected(_)) => Ok(()),
        }
    }

    fn flush(&self) -> Result<(), RenderError> {
        let _ = self.tx.send(AudioCmd::Flush);
        Ok(())
    }

    fn close(&self) -> Result<(), RenderError> {
        self.closed.store(true, Ordering::Relaxed);
        let _ = self.tx.send(AudioCmd::Close);
        Ok(())
    }
}

impl Drop for LuminaAudioStream {
    fn drop(&mut self) {
        let _ = self.close();
        if let Some(handle) = self._worker.lock().take() {
            let _ = handle.join();
        }
    }
}

fn audio_worker(
    rx: crossbeam_channel::Receiver<AudioCmd>,
    config: AudioConfig,
    initial_volume: f32,
    state: SharedState,
) {
    let pcm_buf: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::with_capacity(44_100)));
    let gain = Arc::new(Mutex::new(initial_volume));

    let host = cpal::default_host();
    let device = match host.default_output_device() {
        Some(d) => d,
        None => {
            log::error!("no audio output device");
            drain_until_close(&rx);
            return;
        }
    };

    let sample_rate = config.sample_rate;
    let channels = config.channels.max(1) as usize;

    let stream_config = cpal::StreamConfig {
        channels: channels as u16,
        sample_rate: cpal::SampleRate(sample_rate),
        buffer_size: cpal::BufferSize::Default,
    };

    let pcm_cb = Arc::clone(&pcm_buf);
    let gain_cb = Arc::clone(&gain);
    let state_cb = state.clone();
    let stream = match device.build_output_stream(
        &stream_config,
        move |out: &mut [f32], _| {
            let ui_vol = state_cb.volume();
            let g = *gain_cb.lock() * ui_vol;
            let mut q = pcm_cb.lock();
            for sample in out.iter_mut() {
                *sample = q.pop_front().unwrap_or(0.0) * g;
            }
        },
        |err| log::warn!("audio stream error: {err}"),
        None,
    ) {
        Ok(s) => s,
        Err(err) => {
            log::error!("failed to open audio output: {err}");
            drain_until_close(&rx);
            return;
        }
    };

    if let Err(err) = stream.play() {
        log::error!("audio play failed: {err}");
        drain_until_close(&rx);
        return;
    }

    let mut aac = match config.codec {
        AudioCodec::AacEld => match AacDecoder::with_config(AAC_ELD_ASC) {
            Ok(d) => Some(d),
            Err(err) => {
                log::error!("AAC-ELD decoder init failed: {err}");
                None
            }
        },
        AudioCodec::Alac => {
            log::warn!("ALAC playback is not wired in this build yet; mirroring audio uses AAC-ELD");
            None
        }
        other => {
            log::warn!("unsupported audio codec {other:?}");
            None
        }
    };

    let mut pcm_i16 = vec![0i16; channels * 2048];

    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioCmd::Close => break,
            AudioCmd::Flush => {
                pcm_buf.lock().clear();
            }
            AudioCmd::Frame(frame) => {
                let Some(dec) = aac.as_mut() else {
                    continue;
                };
                let mut input = frame.data.as_slice();
                while !input.is_empty() {
                    match dec.fill(input) {
                        Ok(consumed) if consumed > 0 => input = &input[consumed..],
                        Ok(_) => break,
                        Err(err) => {
                            log::debug!("aac fill: {err}");
                            break;
                        }
                    }
                    loop {
                        match dec.decode_frame(&mut pcm_i16, DecodeFlags::empty()) {
                            Ok(decoded) => {
                                let samples = decoded.samples();
                                let mut q = pcm_buf.lock();
                                // Cap buffer ~0.5s to bound latency.
                                let cap = sample_rate as usize * channels / 2;
                                while q.len() + samples.len() > cap {
                                    q.pop_front();
                                }
                                for &s in samples {
                                    q.push_back(s as f32 / 32768.0);
                                }
                            }
                            Err(DecoderError::NotEnoughBits) => break,
                            Err(err) => {
                                log::debug!("aac decode: {err}");
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
}

fn drain_until_close(rx: &crossbeam_channel::Receiver<AudioCmd>) {
    while let Ok(cmd) = rx.recv() {
        if matches!(cmd, AudioCmd::Close) {
            break;
        }
    }
}
