//! Corpus tests for the distortion and refraction particles' scene lookup, run against the game's
//! extracted shader bundle.

use dxbc_stereo::{
    Dxbc, DxbcError, EYE_CAMERA_BOUNDARY_ROW, EYE_CAMERA_CB_REGISTER, ShaderStage, TokenStream,
    localize_distortion,
};

mod common;
use common::shader_dir;

/// The two distortion pixel shaders and the refraction one are the only ones rewritten, and each one's
/// scene lookup is addressed by the pixel position: the divide by the projective `w` is gone, and the
/// sample reads an address built from the base UV and the displacement, with the eye's clamp between
/// them.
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
            "sh_1320_009a5e90.dxbc", // particleeffectrefraction
        ]
    );
}

/// The refraction shader multiplies the whole scene address by its own scale. With the projective
/// base zeroed, that multiply still scales the displacement; a non-unit scale must also multiply
/// the reconstructed pixel base by the same operand.
#[test]
fn a_non_unit_address_scale_multiplies_the_pixel_base_too() {
    let Some(dir) = shader_dir() else {
        return;
    };
    let blob =
        std::fs::read(dir.join("sh_1320_009a5e90.dxbc")).expect("read the refraction shader");
    let scale = [IMM32_VECTOR, f32::to_bits(0.5), f32::to_bits(0.25), 0, 0];
    let patched = patch_address_scale(&blob, &scale);
    let rewritten = localize_distortion(&patched).expect("rewritten refraction shader");
    let before = instructions(&patched);
    let after = instructions(&rewritten);
    let first = before
        .iter()
        .find(|i| opcode(i) == DCL_TEMPS)
        .expect("temporaries declared")[1];
    let base = first + 1;
    let scaled = after.iter().any(|insn| {
        opcode(insn) == MUL
            && insn.get(1..3) == Some(&[TEMP_MASK_XY, base])
            && insn.get(3..5) == Some(&[TEMP_SWIZZLE_XYXX, base])
            && insn.get(5..5 + scale.len()) == Some(&scale[..])
    });
    assert!(
        scaled,
        "the base UV is multiplied by the shader's non-unit address scale"
    );
}

/// A rewritten shader reads the eye boundary and the pixel position, which the rewrite declares: the
/// originals declare neither.
fn check_rewrite(original: &[u8], rewritten: &[u8]) {
    let before = instructions(original);
    let after = instructions(rewritten);
    let declares_eye_camera = |insns: &[Vec<u32>]| {
        insns
            .iter()
            .any(|i| opcode(i) == DCL_CONSTANT_BUFFER && i[2] == EYE_CAMERA_CB_REGISTER)
    };
    assert!(!declares_eye_camera(&before));
    assert!(declares_eye_camera(&after));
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
    // The projective divide became a zero, so the only divide of the original left computes the
    // displacement's magnitude; the rewrite adds four of its own.
    assert_eq!(count(&before, DIV), 2);
    assert_eq!(count(&after, DIV), 1 + 4);
    assert_eq!(count(&after, MOV), count(&before, MOV) + 1);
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
    let lead: Vec<u32> = after[index - 4..index].iter().map(|i| opcode(i)).collect();
    assert_eq!(lead, [MAD, MAX, MIN, ADD]);
}

const DCL_CONSTANT_BUFFER: u32 = 0x59;
const LENGTH_MASK: u32 = 0x7f00_0000;
const DCL_INPUT_PS_SIV: u32 = 0x64;
const DCL_TEMPS: u32 = 0x68;
const ADD: u32 = 0x00;
const DIV: u32 = 0x0e;
const MAD: u32 = 0x32;
const MIN: u32 = 0x33;
const MAX: u32 = 0x34;
const MOV: u32 = 0x36;
const MUL: u32 = 0x38;
const RESINFO: u32 = 0x3d;
const SAMPLE: u32 = 0x45;

/// `cbN[a][b].x` as a source, `rN.xy` as a destination, `rN.xyxx` as a source, and `l(a, b, c, d)`.
const CB_SELECT_X: u32 = 0x0020_800a;
const TEMP_MASK_XY: u32 = 0x0010_0032;
const TEMP_SWIZZLE_XYXX: u32 = 0x0010_0046;
const IMM32_VECTOR: u32 = 0x0000_4002;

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

/// Replace the refraction shader's `mul r0.xy, r0.xyxx, cb1[0].xyxx` scale operand with `scale`,
/// a different-length immediate vector, and reassemble the container around the new token stream.
fn patch_address_scale(blob: &[u8], scale: &[u32]) -> Vec<u8> {
    let dxbc = Dxbc::parse(blob).expect("the shader parses");
    let body = dxbc.shader_chunk().expect("a shader chunk").body(blob);
    let version = u32::from_le_bytes(body[0..4].try_into().expect("version token"));
    let mut patched = Vec::new();
    let mut found = false;
    for insn in instructions(blob) {
        if opcode(&insn) == MUL && insn.len() == 8 && insn[5..8] == [0x0020_8046, 1, 0] {
            assert!(!found, "one address scale");
            let length = 5 + scale.len();
            patched.push((insn[0] & !LENGTH_MASK) | ((length as u32) << 24));
            patched.extend_from_slice(&insn[1..5]);
            patched.extend_from_slice(scale);
            found = true;
        } else {
            patched.extend_from_slice(&insn);
        }
    }
    assert!(found, "the refraction shader's address scale");
    let mut tokens = vec![version, 0];
    tokens.extend(patched);
    tokens[1] = u32::try_from(tokens.len()).expect("token count");
    let shex: Vec<u8> = tokens
        .iter()
        .flat_map(|token| token.to_le_bytes())
        .collect();
    let chunks: Vec<([u8; 4], Vec<u8>)> = dxbc
        .chunks()
        .iter()
        .map(|chunk| {
            let body = if &chunk.tag == b"SHEX" {
                shex.clone()
            } else {
                chunk.body(blob).to_vec()
            };
            (chunk.tag, body)
        })
        .collect();
    container(&chunks)
}

/// A DXBC container with `chunks` in order; the parser does not validate the checksum.
fn container(chunks: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let table_len = 0x20 + chunks.len() * 4;
    let total = table_len + chunks.iter().map(|(_, body)| 8 + body.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"DXBC");
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&u32::try_from(total).expect("container size").to_le_bytes());
    out.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    let mut offset = table_len;
    for (_, body) in chunks {
        out.extend_from_slice(&u32::try_from(offset).expect("chunk offset").to_le_bytes());
        offset += 8 + body.len();
    }
    for (tag, body) in chunks {
        out.extend_from_slice(tag);
        out.extend_from_slice(&u32::try_from(body.len()).expect("chunk size").to_le_bytes());
        out.extend_from_slice(body);
    }
    out
}
