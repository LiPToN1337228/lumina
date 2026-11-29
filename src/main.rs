mod render;
mod settings;
mod state;
mod yuv_convert;

use anyhow::{Context, Result};
use render::LuminaRenderer;
use rust_airplay::server::{Display, DEFAULT_FEATURES};
use rust_airplay::Config;
use settings::{ScaleModeSetting, Settings};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use state::{Phase, SharedState};
use std::sync::Arc;
use std::time::{Duration, Instant};

slint::include_modules!();

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let (settings, settings_path) = Settings::load().context("load settings")?;
    let state = SharedState::new();
    state.set_volume(settings.volume);

    let ui = AppWindow::new().context("create window")?;
    apply_settings_to_ui(&ui, &settings);

    let renderer = Arc::new(LuminaRenderer::new(state.clone()));
    let device_name = settings.device_name.clone();
    let seed = settings.seed;
    let state_for_receiver = state.clone();
    let ui_weak_pin = ui.as_weak();

    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();

    std::thread::Builder::new()
        .name("lumina-airplay".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                let mut config = Config::new(device_name, seed, renderer);
                config.display = Display {
                    width: 1920,
                    height: 1080,
                    refresh_rate: 60.0,
                    max_fps: 60,
                    overscanned: false,
                };
                config.pace_video = false;
                config.features = Some(DEFAULT_FEATURES | (1u64 << 42)); // HEVC
                config.on_pin = Some(Arc::new(move |pin: &str| {
                    state_for_receiver.set_pin(pin.to_string());
                    let pin = pin.to_string();
                    let _ = ui_weak_pin.upgrade_in_event_loop(move |ui| {
                        ui.set_pin_code(pin.into());
                        ui.set_phase(AppPhase::Pairing);
                        ui.set_status_line("Enter this PIN on your iPhone".into());
                        ui.set_detail_line("A one-time code is required to pair".into());
                    });
                }));

                log::info!(
                    "Lumina AirPlay receiver starting as {:?} on port {}",
                    config.name,
                    config.port
                );

                let serve = rust_airplay::serve(config, async move {
                    let _ = shutdown_rx.await;
                });

                if let Err(err) = serve.await {
                    log::error!("receiver stopped with error: {err}");
                }
            });
        })
        .context("spawn airplay thread")?;

    {
        let ui_handle = ui.as_weak();
        ui.on_cycle_scale(move || {
            if let Some(ui) = ui_handle.upgrade() {
                let next = match ui.get_scale_mode() {
                    ScaleMode::Fit => ScaleMode::Fill,
                    ScaleMode::Fill => ScaleMode::Stretch,
                    ScaleMode::Stretch => ScaleMode::Fit,
                };
                ui.set_scale_mode(next);
            }
        });
    }

    {
        let state = state.clone();
        ui.on_volume_changed(move |v| {
            state.set_volume(v);
        });
    }

    {
        let ui_handle = ui.as_weak();
        let state = state.clone();
        let settings_path = settings_path.clone();
        let mut last_frame_seen = 0u64;
        let mut fps_anchor = Instant::now();
        let mut frames_at_anchor = 0u64;

        ui.window().set_rendering_notifier(move |state_n, _| {
            if !matches!(state_n, slint::RenderingState::BeforeRendering) {
                return;
            }
            let Some(ui) = ui_handle.upgrade() else {
                return;
            };

            let phase = state.phase();
            ui.set_phase(match phase {
                Phase::Idle => AppPhase::Idle,
                Phase::Pairing => AppPhase::Pairing,
                Phase::Mirroring => AppPhase::Mirroring,
            });

            let (status, detail) = state.status();
            ui.set_status_line(status.into());
            ui.set_detail_line(detail.into());
            ui.set_pin_code(state.pin().into());
            ui.set_volume(state.volume());

            if let Some(frame) = state.take_frame() {
                let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                    &frame.rgba,
                    frame.width,
                    frame.height,
                );
                ui.set_mirror_frame(Image::from_rgba8(buf));
                ui.set_has_frame(true);
                last_frame_seen = state.frame_count();
            }

            let (w, h) = state.resolution();
            if w > 0 && h > 0 {
                ui.set_resolution_line(format!("{w}×{h}").into());
            } else {
                ui.set_resolution_line("".into());
            }

            if fps_anchor.elapsed() >= Duration::from_millis(500) {
                let count = state.frame_count();
                let delta = count.saturating_sub(frames_at_anchor);
                let secs = fps_anchor.elapsed().as_secs_f32().max(0.001);
                let fps = (delta as f32 / secs).round() as u32;
                state.set_fps(fps);
                frames_at_anchor = count;
                fps_anchor = Instant::now();
            }

            let fps = state.fps();
            if phase == Phase::Mirroring {
                ui.set_fps_line(format!("{fps} fps").into());
            } else {
                ui.set_fps_line("".into());
            }

            let _ = (&settings_path, last_frame_seen);
        })?;
    }

    ui.run().context("run ui")?;
    let _ = shutdown_tx.send(());
    Ok(())
}

fn apply_settings_to_ui(ui: &AppWindow, settings: &Settings) {
    ui.set_scale_mode(match settings.scale_mode {
        ScaleModeSetting::Fit => ScaleMode::Fit,
        ScaleModeSetting::Fill => ScaleMode::Fill,
        ScaleModeSetting::Stretch => ScaleMode::Stretch,
    });
    ui.set_volume(settings.volume);
    ui.set_keep_on_top(settings.always_on_top);
    ui.set_status_line("Waiting for iPhone".into());
    ui.set_detail_line("Control Center → Screen Mirroring → Lumina".into());
}
