//! NV12 (video range) → RGBA8 for Slint.

use yuv::{yuv_nv12_to_rgba, YuvBiPlanarImage, YuvConversionMode, YuvRange, YuvStandardMatrix};

pub fn nv12_to_rgba8(width: u32, height: u32, y: &[u8], uv: &[u8], stride: usize) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 {
        return Vec::new();
    }

    let y_stride = stride.max(w) as u32;
    let uv_stride = stride.max(w) as u32;
    let y_needed = y_stride as usize * h;
    let uv_needed = uv_stride as usize * ((h + 1) / 2);
    if y.len() < y_needed || uv.len() < uv_needed {
        return vec![0; w * h * 4];
    }

    let mut rgba = vec![0u8; w * h * 4];
    let source = YuvBiPlanarImage {
        y_plane: &y[..y_needed],
        y_stride,
        uv_plane: &uv[..uv_needed],
        uv_stride,
        width,
        height,
    };

    if yuv_nv12_to_rgba(
        &source,
        &mut rgba,
        (w * 4) as u32,
        YuvRange::Limited,
        YuvStandardMatrix::Bt709,
        YuvConversionMode::Balanced,
    )
    .is_err()
    {
        return vec![0; w * h * 4];
    }

    rgba
}
