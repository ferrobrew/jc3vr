//! Corpus tests for the particle vertex shaders' per-eye transforms, run against the game's extracted
//! shader bundle.
//!
//! The particle families write clip as a view-projection times a world position, so each takes the
//! eye's own full view-projection when it reads the one in `cb0` and the `M_eye` reprojection when
//! its matrix is baked into a constant buffer of its own. None reads `SV_InstanceID` or returns
//! early, which the reprojection would refuse.

use dxbc_stereo::{
    Dxbc, DxbcError, STEREO_FULL_CB_ROWS, ShaderStage, TokenStream, patch_vertex_shader,
    reads_full_view_projection, remap_full_view_projection, reproject_vertex_shader,
};

mod common;
use common::shader_dir;

/// The particle vertex shaders the payload puts on a per-eye transform, as the bundle names them.
const PARTICLE_VS: &[(&str, &str)] = &[
    ("sh_0012_00008fc0.dxbc", "bulletsmoke"),
    ("sh_0054_00027e20.dxbc", "distortionparticle"),
    ("sh_0057_000292b0.dxbc", "fxmeshfire"),
    ("sh_0098_00040b80.dxbc", "meshparticle"),
    ("sh_0297_000c81b0.dxbc", "particleeffect"),
    ("sh_0298_000ca190.dxbc", "particleeffectblend"),
    ("sh_0299_000cc1d0.dxbc", "particleeffectblendnormal"),
    ("sh_0300_000ccb90.dxbc", "particleeffectdepthonly"),
    ("sh_0301_000cd620.dxbc", "particleeffectdistancelight"),
    ("sh_0302_000ce090.dxbc", "particleeffectdistancelightblend"),
    ("sh_0303_000ceb50.dxbc", "particleeffecterosion"),
    ("sh_0306_000d14e0.dxbc", "particleeffectnormal"),
    ("sh_0307_000d1e50.dxbc", "particleeffectrefraction"),
];

/// Every one of them is a no-`cb0` shader the remap leaves alone, and the transform the payload gives
/// it applies: the eye's own full view-projection for the ones that read it, `M_eye` for the rest.
/// The result re-parses, routes by viewport, and declares `cb13` at the size the transform reads.
#[test]
fn particle_vertex_shaders_take_a_per_eye_transform() {
    let Some(dir) = shader_dir() else {
        return;
    };
    for &(file, name) in PARTICLE_VS {
        let blob = std::fs::read(dir.join(file)).expect("read a particle shader");
        assert!(
            matches!(
                patch_vertex_shader(&blob),
                Err(DxbcError::NoPerEyeReferences)
            ),
            "{name} reads a per-eye cb0 row, so the remap would claim it"
        );
        let full = reads_full_view_projection(&blob).expect("scan the shader");
        let out = if full {
            remap_full_view_projection(&blob)
        } else {
            reproject_vertex_shader(&blob)
        }
        .unwrap_or_else(|error| panic!("{name}: {error}"));
        check_per_eye(&out, name, full);
    }
}

/// The tessellated permutations write no `SV_Position` for a reprojection to move, so the remap
/// claims them instead and the reprojection declines.
#[test]
fn the_tessellated_particles_are_left_to_the_remap() {
    let Some(dir) = shader_dir() else {
        return;
    };
    for file in [
        "sh_0308_000d23c0.dxbc",
        "sh_0309_000d2b90.dxbc",
        "sh_0310_000d3360.dxbc",
        "sh_0311_000d3c20.dxbc",
        "sh_0312_000d43f0.dxbc",
    ] {
        let blob = std::fs::read(dir.join(file)).expect("read a tessellated particle shader");
        assert!(patch_vertex_shader(&blob).is_ok(), "{file}");
        assert_eq!(
            reproject_vertex_shader(&blob).unwrap_err(),
            DxbcError::NoPositionOutput,
            "{file}"
        );
    }
}

fn check_per_eye(blob: &[u8], name: &str, full_view_projection: bool) {
    let dxbc = Dxbc::parse(blob).unwrap_or_else(|error| panic!("{name}: {error}"));
    let shex = dxbc.shader_chunk().expect("a shader chunk");
    let stream = TokenStream::new(shex.body(blob)).expect("the shader tokenizes");
    assert_eq!(stream.stage(), ShaderStage::Vertex, "{name}");
    for insn in stream.instructions() {
        let insn = insn.unwrap_or_else(|error| panic!("{name}: {error}"));
        for operand in insn.operands() {
            operand.unwrap_or_else(|error| panic!("{name}: {error}"));
        }
    }
    let sfi0 = dxbc.chunk(b"SFI0").expect("the viewport feature flag");
    let flags = u64::from_le_bytes(sfi0.body(blob)[..8].try_into().expect("eight bytes"));
    assert_ne!(flags & (1 << 13), 0, "{name}: viewport routing is declared");
    if !full_view_projection {
        // The `M_eye` block is the reprojection's own; the full-view-projection remap reads the
        // eye's copy of `cb0[0..3]` from rows past it.
        let rows = cb13_rows(blob).unwrap_or_else(|| panic!("{name}: no cb13 declaration"));
        assert!(rows < STEREO_FULL_CB_ROWS, "{name}: {rows} rows");
    }
}

/// The rows the shader declares `cb13` with.
fn cb13_rows(blob: &[u8]) -> Option<u32> {
    let dxbc = Dxbc::parse(blob).ok()?;
    let body = dxbc.shader_chunk()?.body(blob);
    let stream = TokenStream::new(body).ok()?;
    let tokens: Vec<u32> = body
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
        .collect();
    stream.instructions().find_map(|insn| {
        let insn = insn.ok()?;
        let at = insn.start;
        // `dcl_constantbuffer cb13[N]`: opcode 0x59, the operand token, the register, the size.
        (tokens[at] & 0x7ff == 0x59 && tokens.get(at + 2) == Some(&13)).then(|| tokens[at + 3])
    })
}
