//! Corpus tests for the near-eye stipple, run against the game's extracted shader bundle.

use dxbc_stereo::{
    Dxbc, DxbcError, LocalLights, STIPPLE_CB_REGISTER, STIPPLE_CB_ROWS, ShaderStage, TokenStream,
    localize_eye_camera, localize_screen_door, localize_velocity, refresh_checksum,
    stipple_near_eye,
};

mod common;
use common::shader_dir;

/// The opcodes the prologue ends in and the declaration it widens or adds.
const OPCODE_DISCARD: u32 = 0x0d;
const OPCODE_DCL_INPUT_PS_SIV: u32 = 0x64;
const OPCODE_DCL_CONSTANT_BUFFER: u32 = 0x59;
const OPCODE_DCL_TEMPS: u32 = 0x68;
const SB_NAME_POSITION: u32 = 1;
/// The prologue's instruction count.
const PROLOGUE: usize = 37;

/// Every pixel shader whose input signature carries `SV_Position` takes the stipple and every other
/// shader is declined; each result re-parses, gains the prologue's temps and its constant buffer, reads
/// `SV_Position.xyw` through one declaration, starts with the prologue, and carries a self-consistent
/// checksum.
#[test]
fn corpus_stipple_covers_every_pixel_shader_with_a_position() {
    let Some(dir) = shader_dir() else {
        return;
    };
    let mut stippled = 0;
    let mut pixel_shaders = 0;
    for path in shader_paths(&dir) {
        let blob = std::fs::read(&path).expect("read a shader");
        let before = Shader::parse(&blob);
        pixel_shaders += usize::from(before.pixel);
        match stipple_near_eye(&blob) {
            Ok(out) => {
                stippled += 1;
                let after = Shader::parse(&out);
                assert!(before.pixel, "{}", path.display());
                assert_eq!(after.temps, before.temps + 4, "{}", path.display());
                assert_eq!(before.stipple_rows, None, "{}", path.display());
                assert_eq!(
                    after.stipple_rows,
                    Some(STIPPLE_CB_ROWS as u32),
                    "{}",
                    path.display()
                );
                assert_eq!(after.position_declarations, 1, "{}", path.display());
                assert_eq!(after.position_mask & 0b1011, 0b1011, "{}", path.display());
                assert_eq!(
                    after.instructions,
                    before.instructions + PROLOGUE,
                    "{}",
                    path.display()
                );
                assert_eq!(
                    after.first_discard,
                    Some(PROLOGUE - 1),
                    "{}",
                    path.display()
                );
                let mut refreshed = out.clone();
                refresh_checksum(&mut refreshed);
                assert_eq!(refreshed, out, "{}: stale checksum", path.display());
            }
            Err(DxbcError::NotPixelShader | DxbcError::UnsupportedShaderModel) => {
                assert!(!before.pixel, "{}", path.display());
            }
            Err(DxbcError::NoPixelPosition) => {
                assert!(before.pixel, "{}", path.display());
            }
            Err(error) => panic!("{}: {error}", path.display()),
        }
    }
    assert!(pixel_shaders > 0);
    assert!(
        stippled * 10 >= pixel_shaders * 9,
        "{stippled} of {pixel_shaders} pixel shaders stippled"
    );
}

/// The stipple goes over what the earlier fragment rewrites produce, as the payload applies it to the
/// shader it created.
#[test]
fn composes_after_the_single_pass_rewrites() {
    let Some(dir) = shader_dir() else {
        return;
    };
    for path in shader_paths(&dir) {
        let mut code = std::fs::read(&path).expect("read a shader");
        if let Ok(out) = localize_eye_camera(&code, LocalLights::PerEye) {
            code = out;
        }
        if let Ok(out) = localize_screen_door(&code) {
            code = out;
        }
        if let Ok(out) = localize_velocity(&code) {
            code = out;
        }
        let alone = stipple_near_eye(&std::fs::read(&path).expect("read a shader"));
        match stipple_near_eye(&code) {
            Ok(out) => {
                assert!(alone.is_ok(), "{}", path.display());
                Shader::parse(&out);
            }
            Err(error) => assert_eq!(alone.err(), Some(error), "{}", path.display()),
        }
    }
}

/// What a shader's token stream says about the stipple.
struct Shader {
    pixel: bool,
    temps: u32,
    /// The rows of the stipple's constant buffer, when declared.
    stipple_rows: Option<u32>,
    position_declarations: usize,
    position_mask: u32,
    instructions: usize,
    first_discard: Option<usize>,
}

impl Shader {
    fn parse(blob: &[u8]) -> Self {
        let dxbc = Dxbc::parse(blob).expect("the shader parses");
        let body = dxbc.shader_chunk().expect("a shader chunk").body(blob);
        let stream = TokenStream::new(body).expect("the shader tokenizes");
        let tokens: Vec<u32> = body
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect();
        let mut shader = Shader {
            pixel: stream.stage() == ShaderStage::Pixel && dxbc.chunk(b"SHEX").is_some(),
            temps: 0,
            stipple_rows: None,
            position_declarations: 0,
            position_mask: 0,
            instructions: 0,
            first_discard: None,
        };
        for insn in stream.instructions() {
            let insn = insn.expect("an instruction");
            match insn.opcode {
                OPCODE_DCL_TEMPS => shader.temps = tokens[insn.start + 1],
                OPCODE_DCL_CONSTANT_BUFFER if tokens[insn.start + 2] == STIPPLE_CB_REGISTER => {
                    shader.stipple_rows = Some(tokens[insn.start + 3]);
                }
                OPCODE_DCL_INPUT_PS_SIV if tokens[insn.end - 1] == SB_NAME_POSITION => {
                    shader.position_declarations += 1;
                    shader.position_mask = tokens[insn.start + 1] >> 4 & 0xf;
                }
                _ if insn.is_declaration() => {}
                OPCODE_DISCARD => {
                    shader.first_discard.get_or_insert(shader.instructions);
                    shader.instructions += 1;
                }
                _ => shader.instructions += 1,
            }
        }
        shader
    }
}

fn shader_paths(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .expect("read the shader directory")
        .map(|entry| entry.expect("read a directory entry").path())
        .collect();
    paths.sort();
    paths
}
