//! Corpus tests for the distortion particles' scene lookup, run against the game's extracted shader
//! bundle.

use dxbc_stereo::{
    Dxbc, DxbcError, EYE_CAMERA_BOUNDARY_ROW, EYE_CAMERA_CB_REGISTER, ShaderStage, TokenStream,
    localize_distortion,
};

mod common;
use common::shader_dir;

/// The two distortion pixel shaders are the only ones rewritten, and each one's scene lookup is
/// addressed by the pixel position: the divide by the projective `w` is gone, and the sample reads an
/// address built after the base UV, with the eye's clamp between them.
#[test]
fn corpus_rewrites_exactly_the_distortion_pixel_shaders() {
    let Some(dir) = shader_dir() else {
        return;
    };
    let mut rewritten = Vec::new();
    for path in sorted_paths(&dir) {
        let blob = std::fs::read(&path).expect("read a shader");
        match localize_distortion(&blob) {
            Ok(out) => {
                check_rewrite(&blob, &out);
                rewritten.push(file_name(&path));
            }
            Err(DxbcError::NoDistortion) => {}
            Err(error) => panic!("{}: {error}", path.display()),
        }
    }
    assert_eq!(
        rewritten,
        [
            "sh_0524_001c5b30.dxbc", // distortionparticle
            "sh_0525_001c6050.dxbc", // distortionparticleadditive
        ]
    );
}

/// The refraction particle takes the same scene lookup through a scale of its own, in a shape this
/// rewrite does not recognise, so it is declined and drawn as the engine built it.
#[test]
fn the_refraction_particle_is_declined() {
    let Some(dir) = shader_dir() else {
        return;
    };
    let blob = std::fs::read(dir.join("sh_1320_009a5e90.dxbc")).expect("read the shader");
    assert_eq!(
        localize_distortion(&blob).unwrap_err(),
        DxbcError::NoDistortion
    );
}

/// A rewritten shader reads the eye boundary and the pixel position, which a shader that declared
/// either already would not need declared again; the distortion shaders declare neither, and the
/// rewrite declares both.
fn check_rewrite(original: &[u8], rewritten: &[u8]) {
    let before = instructions(original);
    let after = instructions(rewritten);
    assert!(
        !before.iter().any(|i| opcode(i) == DCL_CONSTANT_BUFFER),
        "the original declares no constant buffer"
    );
    let buffer = after
        .iter()
        .find(|i| opcode(i) == DCL_CONSTANT_BUFFER)
        .expect("the eye-camera buffer is declared");
    assert_eq!(buffer[2], EYE_CAMERA_CB_REGISTER);
    assert!(
        after.iter().any(|i| opcode(i) == DCL_INPUT_PS_SIV),
        "the pixel position is declared"
    );
    let temps = |insns: &[Vec<u32>]| {
        insns
            .iter()
            .find(|i| opcode(i) == DCL_TEMPS)
            .expect("temporaries declared")[1]
    };
    assert_eq!(temps(&after), temps(&before) + 2);

    let count = |insns: &[Vec<u32>], op: u32| insns.iter().filter(|i| opcode(i) == op).count();
    // The projective divide became a move of the base UV, so the only divide of the original left
    // computes the displacement's magnitude; the rewrite adds four of its own.
    assert_eq!(count(&before, DIV), 2);
    assert_eq!(count(&after, DIV), 1 + 4);
    assert_eq!(count(&after, RESINFO), 1);
    assert_eq!(count(&after, SAMPLE), count(&before, SAMPLE));

    // Every read of the eye boundary names its row.
    let boundary_reads: Vec<&[u32]> = after
        .iter()
        .flat_map(|insn| insn.windows(3))
        .filter(|window| window[0] == CB_SELECT_X && window[1] == EYE_CAMERA_CB_REGISTER)
        .collect();
    assert!(!boundary_reads.is_empty());
    assert!(
        boundary_reads
            .iter()
            .all(|window| window[2] == EYE_CAMERA_BOUNDARY_ROW)
    );

    // The scene sample's address is the first added temporary, written by the clamp before it.
    let first_added = temps(&before);
    let (index, sample) = after
        .iter()
        .enumerate()
        .rev()
        .find(|(_, insn)| opcode(insn) == SAMPLE)
        .expect("the scene sample");
    let address = 1 + extended_tokens(sample) + 2;
    assert_eq!(
        sample[address..address + 2],
        [TEMP_SWIZZLE_XYXX, first_added]
    );
    let lead: Vec<u32> = after[index - 5..index].iter().map(|i| opcode(i)).collect();
    assert_eq!(lead, [ADD, MAD, MAX, MIN, MOV]);
}

const DCL_CONSTANT_BUFFER: u32 = 0x59;
const DCL_INPUT_PS_SIV: u32 = 0x64;
const DCL_TEMPS: u32 = 0x68;
const ADD: u32 = 0x00;
const DIV: u32 = 0x0e;
const MAD: u32 = 0x32;
const MIN: u32 = 0x33;
const MAX: u32 = 0x34;
const MOV: u32 = 0x36;
const RESINFO: u32 = 0x3d;
const SAMPLE: u32 = 0x45;

/// `cbN[a][b].x` as a source, and `rN.xyxx` as a source.
const CB_SELECT_X: u32 = 0x0020_800a;
const TEMP_SWIZZLE_XYXX: u32 = 0x0010_0046;

fn opcode(insn: &[u32]) -> u32 {
    insn[0] & 0x7ff
}

/// The number of extended opcode tokens after the opcode token.
fn extended_tokens(insn: &[u32]) -> usize {
    let mut count = 0;
    let mut token = insn[0];
    while token & 1 << 31 != 0 {
        count += 1;
        token = insn[count];
    }
    count
}

fn sorted_paths(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .expect("read the shader directory")
        .map(|entry| entry.expect("read a directory entry").path())
        .collect();
    paths.sort();
    paths
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .expect("a file name")
        .to_string_lossy()
        .into_owned()
}

/// The shader's instructions, each as its tokens.
fn instructions(blob: &[u8]) -> Vec<Vec<u32>> {
    let dxbc = Dxbc::parse(blob).expect("the shader parses");
    let shex = dxbc.shader_chunk().expect("a shader chunk");
    let body = shex.body(blob);
    let stream = TokenStream::new(body).expect("the shader tokenizes");
    assert_eq!(stream.stage(), ShaderStage::Pixel);
    let tokens: Vec<u32> = body
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
        .collect();
    stream
        .instructions()
        .map(|insn| {
            let insn = insn.expect("every instruction decodes");
            tokens[insn.start..insn.end].to_vec()
        })
        .collect()
}
