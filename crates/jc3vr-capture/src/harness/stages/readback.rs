use anyhow::{Context as _, bail};
use jc3gi::graphics_engine::{graphics_engine::GraphicsEngine, texture::Texture};
use jc3vr_render::{
    image_writer::{ChannelOrder, Image},
    readback::{read_mapped, staging_texture},
};
use windows::{
    Win32::Graphics::{
        Direct3D11::{D3D11_TEXTURE2D_DESC, ID3D11DeviceContext, ID3D11Texture2D},
        Dxgi::Common::{
            DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_TYPELESS, DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_FORMAT_D16_UNORM, DXGI_FORMAT_D24_UNORM_S8_UINT,
            DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, DXGI_FORMAT_R8G8B8A8_SINT,
            DXGI_FORMAT_R8G8B8A8_SNORM, DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_R8G8B8A8_UINT,
            DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
            DXGI_FORMAT_R10G10B10A2_TYPELESS, DXGI_FORMAT_R10G10B10A2_UINT,
            DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R11G11B10_FLOAT, DXGI_FORMAT_R16_TYPELESS,
            DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16G16B16A16_SINT,
            DXGI_FORMAT_R16G16B16A16_SNORM, DXGI_FORMAT_R16G16B16A16_TYPELESS,
            DXGI_FORMAT_R16G16B16A16_UINT, DXGI_FORMAT_R16G16B16A16_UNORM,
            DXGI_FORMAT_R24G8_TYPELESS, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32_TYPELESS,
            DXGI_FORMAT_R32G8X24_TYPELESS,
        },
    },
    core::Interface as _,
};

use crate::harness::stages::{Source, SplitMean, Stage, StageArtifact, StageRecord};

pub(super) fn read_stage(
    ctx: &ID3D11DeviceContext,
    texture: &Texture,
    record: &mut StageRecord,
) -> anyhow::Result<StageArtifact> {
    let texture: ID3D11Texture2D = texture
        .m_Texture
        .cast()
        .context("stage texture is not 2D")?;
    read_texture(ctx, &texture, record)
}

pub(super) fn read_texture(
    ctx: &ID3D11DeviceContext,
    texture: &ID3D11Texture2D,
    record: &mut StageRecord,
) -> anyhow::Result<StageArtifact> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: the texture and context are live under the engine context lock.
    unsafe { texture.GetDesc(&mut desc) };
    record.source = Some(Source {
        width: desc.Width,
        height: desc.Height,
        format: format!("{:?}", desc.Format),
        format_id: desc.Format.0,
        bytes_per_pixel: format_byte_width(desc.Format),
    });
    validate_desc(&desc)?;
    // SAFETY: the engine device is live on the render thread.
    let ge = unsafe { GraphicsEngine::get() }.context("graphics engine unavailable")?;
    let device = unsafe { ge.m_Device.as_ref() }.context("graphics device unavailable")?;
    let staging_desc = D3D11_TEXTURE2D_DESC {
        // Depth staging uses a copy-compatible typeless family, never a depth view format.
        Format: staging_format(desc.Format),
        ..desc
    };
    // SAFETY: the context is locked, and the copy and mapping use its live device.
    unsafe {
        let staging = staging_texture(&device.m_Device, &staging_desc)?;
        ctx.CopyResource(&staging, texture);
        read_mapped(ctx, &staging, |mapped| {
            let bytes = mapped.rows(desc.Height)?;
            match stage_means(bytes, mapped.row_pitch(), &desc) {
                Ok(means) => record.means = means,
                Err(error) => record.error = Some(format!("screenshot stages: {error:#}")),
            }
            stage_image(record.stage, bytes, mapped.row_pitch(), &desc)
        })
        .context("mapping stage texture")?
    }
}

pub(super) fn validate_desc(desc: &D3D11_TEXTURE2D_DESC) -> anyhow::Result<()> {
    if desc.Width == 0 || desc.Height == 0 {
        bail!("invalid stage texture dimensions");
    }
    if desc.SampleDesc.Count != 1 {
        bail!(
            "unsupported stage sample count {} (only single-sampled textures are supported)",
            desc.SampleDesc.Count
        );
    }
    if desc.ArraySize != 1 {
        bail!("unsupported stage array size {}", desc.ArraySize);
    }
    if format_byte_width(desc.Format).is_none() {
        bail!("unsupported stage format {:?}", desc.Format);
    }
    Ok(())
}

pub(super) fn staging_format(format: DXGI_FORMAT) -> DXGI_FORMAT {
    match format {
        DXGI_FORMAT_D32_FLOAT_S8X24_UINT => DXGI_FORMAT_R32G8X24_TYPELESS,
        DXGI_FORMAT_D24_UNORM_S8_UINT => DXGI_FORMAT_R24G8_TYPELESS,
        DXGI_FORMAT_D32_FLOAT => DXGI_FORMAT_R32_TYPELESS,
        DXGI_FORMAT_D16_UNORM => DXGI_FORMAT_R16_TYPELESS,
        _ => format,
    }
}

pub(super) fn format_byte_width(format: DXGI_FORMAT) -> Option<usize> {
    match format {
        windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32G32B32A32_FLOAT => Some(16),
        DXGI_FORMAT_D16_UNORM | DXGI_FORMAT_R16_TYPELESS => Some(2),
        DXGI_FORMAT_R8G8B8A8_TYPELESS
        | DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
        | DXGI_FORMAT_R8G8B8A8_UINT
        | DXGI_FORMAT_R8G8B8A8_SNORM
        | DXGI_FORMAT_R8G8B8A8_SINT
        | DXGI_FORMAT_B8G8R8A8_TYPELESS
        | DXGI_FORMAT_B8G8R8A8_UNORM
        | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        | DXGI_FORMAT_R10G10B10A2_TYPELESS
        | DXGI_FORMAT_R10G10B10A2_UNORM
        | DXGI_FORMAT_R10G10B10A2_UINT
        | DXGI_FORMAT_R11G11B10_FLOAT
        | DXGI_FORMAT_D24_UNORM_S8_UINT
        | DXGI_FORMAT_R24G8_TYPELESS
        | DXGI_FORMAT_D32_FLOAT
        | DXGI_FORMAT_R32_FLOAT
        | DXGI_FORMAT_R32_TYPELESS => Some(4),
        DXGI_FORMAT_D32_FLOAT_S8X24_UINT
        | DXGI_FORMAT_R32G8X24_TYPELESS
        | DXGI_FORMAT_R16G16B16A16_TYPELESS
        | DXGI_FORMAT_R16G16B16A16_FLOAT
        | DXGI_FORMAT_R16G16B16A16_UNORM
        | DXGI_FORMAT_R16G16B16A16_UINT
        | DXGI_FORMAT_R16G16B16A16_SNORM
        | DXGI_FORMAT_R16G16B16A16_SINT => Some(8),
        _ => None,
    }
}

pub(super) fn stage_image(
    stage: Stage,
    bytes: &[u8],
    pitch: usize,
    desc: &D3D11_TEXTURE2D_DESC,
) -> anyhow::Result<StageArtifact> {
    if !matches!(
        stage,
        Stage::DofComposite | Stage::DofReturned | Stage::PreAa | Stage::PostAa
    ) {
        if stage.is_hdr() && desc.Format != DXGI_FORMAT_R11G11B10_FLOAT {
            bail!("unsupported {stage:?} raw format {:?}", desc.Format);
        }
        let pixel_bytes = format_byte_width(desc.Format)
            .with_context(|| format!("unsupported stage raw format {:?}", desc.Format))?;
        let row_bytes = (desc.Width as usize)
            .checked_mul(pixel_bytes)
            .context("stage raw row size overflow")?;
        if desc.Width == 0 || desc.Height == 0 || pitch < row_bytes {
            bail!("invalid stage raw dimensions");
        }
        let required = (desc.Height as usize - 1)
            .checked_mul(pitch)
            .and_then(|offset| offset.checked_add(row_bytes))
            .context("stage raw mapping size overflow")?;
        if bytes.len() < required {
            bail!("short stage raw row");
        }
        let mut packed = Vec::with_capacity(row_bytes * desc.Height as usize);
        for y in 0..desc.Height as usize {
            packed.extend_from_slice(&bytes[y * pitch..y * pitch + row_bytes]);
        }
        return Ok(StageArtifact::Raw(packed));
    }
    let order = stage_channel_order(desc.Format)
        .with_context(|| format!("unsupported stage PNG format {:?}", desc.Format))?;
    Image::from_rows(bytes, pitch, desc.Width, desc.Height, order)
        .context("invalid stage PNG rows")
        .map(StageArtifact::Png)
}

pub(super) fn stage_means(
    bytes: &[u8],
    pitch: usize,
    desc: &D3D11_TEXTURE2D_DESC,
) -> anyhow::Result<Option<SplitMean>> {
    // Depth and packed material data have no RGB interpretation; a single column has no split.
    if desc.Width < 2
        || (stage_channel_order(desc.Format).is_none()
            && desc.Format != DXGI_FORMAT_R11G11B10_FLOAT)
    {
        return Ok(None);
    }
    split_mean(bytes, pitch, desc.Width, desc.Height, desc.Format).map(Some)
}

pub(super) fn split_mean(
    bytes: &[u8],
    pitch: usize,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
) -> anyhow::Result<SplitMean> {
    if width < 2 || height == 0 || pitch < width as usize * 4 {
        bail!("invalid split-mean texture dimensions");
    }
    let order = stage_channel_order(format);
    if order.is_none() && format != DXGI_FORMAT_R11G11B10_FLOAT {
        bail!("unsupported split-mean format {format:?}");
    }
    let mut sums = [[0.0; 3]; 2];
    let mut counts = [0u64; 2];
    for y in 0..height as usize {
        let row = bytes
            .get(y * pitch..y * pitch + width as usize * 4)
            .context("short stage row")?;
        for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
            let rgb = match order {
                Some(ChannelOrder::Rgba) => [
                    pixel[0] as f64 / 255.0,
                    pixel[1] as f64 / 255.0,
                    pixel[2] as f64 / 255.0,
                ],
                Some(ChannelOrder::Bgra) => [
                    pixel[2] as f64 / 255.0,
                    pixel[1] as f64 / 255.0,
                    pixel[0] as f64 / 255.0,
                ],
                None => decode_r11g11b10(u32::from_le_bytes(*pixel)),
            };
            let half = usize::from(x >= width as usize / 2);
            for (sum, value) in sums[half].iter_mut().zip(rgb) {
                if !value.is_finite() {
                    bail!("non-finite stage channel");
                }
                *sum += value;
            }
            counts[half] += 1;
        }
    }
    for (sum, count) in sums.iter_mut().zip(counts) {
        for channel in sum {
            *channel /= count as f64;
        }
    }
    Ok(SplitMean {
        left: sums[0],
        right: sums[1],
    })
}

fn stage_channel_order(format: DXGI_FORMAT) -> Option<ChannelOrder> {
    match format {
        DXGI_FORMAT_R8G8B8A8_TYPELESS => Some(ChannelOrder::Rgba),
        DXGI_FORMAT_B8G8R8A8_TYPELESS => Some(ChannelOrder::Bgra),
        _ => ChannelOrder::of(format),
    }
}

pub(super) fn decode_r11g11b10(pixel: u32) -> [f64; 3] {
    fn channel(bits: u32, mantissa: u32) -> f64 {
        let exponent = bits >> mantissa;
        let fraction = (bits & ((1 << mantissa) - 1)) as f64 / (1u32 << mantissa) as f64;
        match exponent {
            0 => fraction * 2f64.powi(-14),
            31 => f64::NAN,
            _ => (1.0 + fraction) * 2f64.powi(exponent as i32 - 15),
        }
    }
    [
        channel(pixel & 0x7ff, 6),
        channel((pixel >> 11) & 0x7ff, 6),
        channel(pixel >> 22, 5),
    ]
}
