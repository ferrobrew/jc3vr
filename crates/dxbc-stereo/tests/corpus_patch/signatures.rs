//! The interface elements the rewrite appends: no register collision within a signature, and the
//! body's declarations agreeing with the signatures.

use std::collections::BTreeMap;

use dxbc_stereo::{Dxbc, patch_vertex_shader};

use crate::{common::shader_dir, is_vertex_shader};

/// The fixed size of an `ISGN`/`OSGN` element record.
const SIGNATURE_ELEMENT_LEN: usize = 24;

/// One signature element: its semantic name and index, its register, and its component mask.
fn signature_elements(body: &[u8]) -> Vec<(String, u32, u32, u8)> {
    let Some(header) = body.get(..8) else {
        return Vec::new();
    };
    let count = u32::from_le_bytes(header[0..4].try_into().expect("4 bytes")) as usize;
    let table = u32::from_le_bytes(header[4..8].try_into().expect("4 bytes")) as usize;
    (0..count)
        .filter_map(|i| {
            let record = body.get(table + i * SIGNATURE_ELEMENT_LEN..)?;
            let record = record.get(..SIGNATURE_ELEMENT_LEN)?;
            let name_offset =
                u32::from_le_bytes(record[0..4].try_into().expect("4 bytes")) as usize;
            let name = body.get(name_offset..)?.split(|&b| b == 0).next()?;
            Some((
                String::from_utf8_lossy(name).into_owned(),
                u32::from_le_bytes(record[4..8].try_into().expect("4 bytes")),
                u32::from_le_bytes(record[16..20].try_into().expect("4 bytes")),
                record[20],
            ))
        })
        .collect()
}

/// Two elements of one signature that claim the same register with overlapping components, reported
/// as `"<new element> at v<reg> overlaps <existing element>"`.
fn register_collisions(body: &[u8]) -> Vec<String> {
    let mut occupied: BTreeMap<u32, Vec<(String, u8)>> = BTreeMap::new();
    let mut collisions = Vec::new();
    for (name, semantic_index, register, mask) in signature_elements(body) {
        let slot = occupied.entry(register).or_default();
        for (other, other_mask) in slot.iter() {
            if other_mask & mask != 0 {
                collisions.push(format!(
                    "{name}{semantic_index} (mask {mask:#04x}) at v{register} overlaps {other}"
                ));
            }
        }
        slot.push((format!("{name}{semantic_index} (mask {mask:#04x})"), mask));
    }
    collisions
}

/// The rewrite appends `SV_InstanceID` to `ISGN` and `SV_ViewportArrayIndex` to `OSGN` at the next
/// free register, so no two elements of either signature may end up claiming the same register with
/// overlapping components -- a duplicated input register makes the shader's signature contradict
/// itself, and `SV_InstanceID` sharing a register with a vertex attribute is a per-vertex eye index
/// rather than a per-instance one.
///
/// This is the invariant [`crate::corpus_patch_is_sound`] does not cover: it validates the token stream and
/// the `cb0` remap, but never re-reads the signatures it rewrote.
#[test]
fn corpus_patch_signatures_have_no_register_collision() {
    let Some(dir) = shader_dir() else {
        eprintln!("skipping: extracted shaders not present");
        return;
    };

    let mut colliding: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("read shader dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_none_or(|e| e != "dxbc") {
            continue;
        }
        let blob = std::fs::read(&path).expect("read blob");
        if !is_vertex_shader(&blob) {
            continue;
        }
        let Ok(patched) = patch_vertex_shader(&blob) else {
            continue;
        };
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("?")
            .to_string();
        let dxbc = Dxbc::parse(&patched).expect("patched container re-parses");
        for tag in [b"ISGN", b"OSGN"] {
            let Some(chunk) = dxbc.chunk(tag) else {
                continue;
            };
            let signature = String::from_utf8_lossy(tag).into_owned();
            for collision in register_collisions(chunk.body(&patched)) {
                colliding.push(format!("{name}: {signature}: {collision}"));
            }
        }
    }

    for line in &colliding {
        eprintln!("  {line}");
    }
    assert!(
        colliding.is_empty(),
        "{} patched shaders have a signature register collision",
        colliding.len()
    );
}

/// SM5 `dcl_input_sgv` / `dcl_output_siv` opcodes, and the system-value names for `SV_InstanceID`
/// and `SV_ViewportArrayIndex`.
const OPCODE_CUSTOMDATA: u32 = 0x35;
const OPCODE_DCL_INPUT_SGV: u32 = 0x60;
const OPCODE_DCL_OUTPUT_SIV: u32 = 0x67;
const SB_NAME_VIEWPORT_ARRAY_INDEX: u32 = 5;
const SB_NAME_INSTANCE_ID: u32 = 8;

/// The registers of the appended `SV_InstanceID` input and `SV_ViewportArrayIndex` output, as
/// *declared in the shader body*. The body is walked as a raw dword array here rather than through
/// the crate's token stream, so the two sides of the comparison share no code.
fn declared_stereo_registers(blob: &[u8]) -> (Option<u32>, Option<u32>) {
    let Some(shex) = Dxbc::parse(blob).ok().and_then(|d| d.shader_chunk()) else {
        return (None, None);
    };
    let tokens: Vec<u32> = shex
        .body(blob)
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect();

    let (mut input, mut output) = (None, None);
    // Skip the version and length dwords, then walk instruction by instruction: the opcode token's
    // bits 24..31 hold the instruction's length in dwords.
    let mut i = 2;
    while i + 1 < tokens.len() {
        let opcode = tokens[i] & 0x7FF;
        // A custom-data block (an immediate constant buffer) carries no length in its opcode token;
        // its total dword count is the following token. Everything else has it in bits 24..30.
        let length = if opcode == OPCODE_CUSTOMDATA {
            tokens[i + 1] as usize
        } else {
            (tokens[i] >> 24) as usize & 0x7F
        };
        if length == 0 {
            break;
        }
        let end = i + length;
        // `dcl_input_sgv v<reg>.<mask>, <name>` is [opcode, operand, register, name]; the
        // `dcl_output_siv` form is identical.
        if end <= tokens.len() && length == 4 {
            match (opcode, tokens[end - 1]) {
                (OPCODE_DCL_INPUT_SGV, SB_NAME_INSTANCE_ID) => input = Some(tokens[i + 2]),
                (OPCODE_DCL_OUTPUT_SIV, SB_NAME_VIEWPORT_ARRAY_INDEX) => {
                    output = Some(tokens[i + 2])
                }
                _ => {}
            }
        }
        i = end;
    }
    (input, output)
}

/// The register a signature element with the given semantic name occupies, read with this test's own
/// signature reader rather than the rewriter's.
fn signature_element_register(body: &[u8], name: &str) -> Option<u32> {
    signature_elements(body)
        .into_iter()
        .find(|(n, _, _, _)| n == name)
        .map(|(_, _, register, _)| register)
}

/// The rewrite writes each new interface element in two places -- a `dcl_*` in the body and an entry
/// in the signature -- computed from different scans. They must agree: a body that declares
/// `SV_InstanceID` at `v9` while the signature places it at `v8` is a shader whose eye index comes
/// from whatever vertex attribute occupies the register the driver actually binds.
///
/// This is the check that pairs with [`corpus_patch_signatures_have_no_register_collision`]: that one
/// proves the signature is internally consistent, this one proves it describes the body.
#[test]
fn corpus_patch_body_and_signature_agree() {
    let Some(dir) = shader_dir() else {
        return;
    };

    let mut mismatched: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("read shader dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_none_or(|e| e != "dxbc") {
            continue;
        }
        let blob = std::fs::read(&path).expect("read blob");
        if !is_vertex_shader(&blob) {
            continue;
        }
        let Ok(patched) = patch_vertex_shader(&blob) else {
            continue;
        };
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("?")
            .to_string();
        let dxbc = Dxbc::parse(&patched).expect("patched container re-parses");
        let (declared_input, declared_output) = declared_stereo_registers(&patched);
        for (tag, semantic, declared) in [
            (&b"ISGN"[..], "SV_InstanceID", declared_input),
            (&b"OSGN"[..], "SV_ViewportArrayIndex", declared_output),
        ] {
            let signature = dxbc
                .chunk(tag.try_into().expect("4-byte tag"))
                .map(|chunk| signature_element_register(chunk.body(&patched), semantic));
            if signature != Some(declared) {
                mismatched.push(format!(
                    "{name}: {semantic} declared at {declared:?} but the signature says                      {signature:?}"
                ));
            }
        }
    }

    for line in &mismatched {
        eprintln!("  {line}");
    }
    assert!(
        mismatched.is_empty(),
        "{} patched shaders declare a stereo interface element at a register their signature          disagrees with",
        mismatched.len()
    );
}
