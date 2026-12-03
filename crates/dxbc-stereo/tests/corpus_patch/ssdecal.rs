//! The decal depth-UV bias and localisation, whose matchers must take exactly the `ssdecal*`
//! permutations of the pixel shaders.

use std::collections::BTreeMap;

use dxbc_stereo::{
    Dxbc, DxbcError, OperandKind, SSDECAL_EYE_BIAS_REGISTER, SSDECAL_EYES_CB_REGISTER,
    SSDECAL_EYES_CB_ROWS, ShaderStage, TokenStream, bias_ssdecal_depth_uv, localize_ssdecal,
};

use crate::common::shader_dir;

/// The decal depth-UV bias is offered every fragment shader the engine creates, so its structural
/// matcher has to be exact: it must transform the twelve `ssdecal*` permutations and decline all 949
/// other pixel shaders. Each transform must also re-parse, keep a walkable token stream, and widen the
/// `cb1` declaration far enough to cover the register the injected `mad` reads.
///
/// The count is the whole point. A matcher that over-captures corrupts unrelated shaders in flight,
/// and one that under-captures leaves the decals reading the wrong half of the depth buffer while
/// reporting success.
#[test]
fn corpus_ssdecal_bias_matches_only_the_decal_permutations() {
    let Some(dir) = shader_dir() else {
        return;
    };

    let mut pixel_shaders = 0usize;
    let mut biased: Vec<String> = Vec::new();
    let mut invalid: Vec<String> = Vec::new();
    let mut other_errors: BTreeMap<String, usize> = BTreeMap::new();

    for entry in std::fs::read_dir(&dir).expect("read shader dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_none_or(|e| e != "dxbc") {
            continue;
        }
        let blob = std::fs::read(&path).expect("read blob");
        if stage(&blob) != Some(ShaderStage::Pixel) {
            continue;
        }
        pixel_shaders += 1;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("?")
            .to_string();
        match bias_ssdecal_depth_uv(&blob) {
            Ok(out) => {
                biased.push(name.clone());
                if let Err(reason) = validate_bias(&out) {
                    invalid.push(format!("{name}: {reason}"));
                }
            }
            Err(DxbcError::NoDepthUvFetch) => {}
            Err(e) => *other_errors.entry(e.to_string()).or_default() += 1,
        }
    }

    biased.sort();
    eprintln!(
        "ssdecal bias: {pixel_shaders} PS -> {} biased, {} structurally invalid",
        biased.len(),
        invalid.len(),
    );
    for line in &invalid {
        eprintln!("  invalid {line}");
    }
    assert!(
        invalid.is_empty(),
        "{} biased shaders are invalid",
        invalid.len()
    );
    assert!(
        other_errors.is_empty(),
        "the bias errored outside the documented decline: {other_errors:?}",
    );
    assert_eq!(pixel_shaders, 961, "total pixel shaders in the bundle");
    assert_eq!(
        biased.len(),
        12,
        "the twelve ssdecal* permutations, and nothing else: {biased:?}",
    );
}

/// Structurally validate one biased blob: it re-parses, its token stream walks end to end, and its
/// `cb1` declaration covers the register the injected instruction reads.
fn validate_bias(blob: &[u8]) -> Result<(), String> {
    let dxbc = Dxbc::parse(blob).map_err(|e| format!("output does not re-parse: {e}"))?;
    let shex = dxbc
        .shader_chunk()
        .ok_or_else(|| "output has no shader chunk".to_string())?;
    let stream = TokenStream::new(shex.body(blob))
        .map_err(|e| format!("output SHEX does not parse: {e}"))?;

    let mut declared = None;
    let mut reads_bias = false;
    for insn in stream.instructions() {
        let insn = insn.map_err(|e| format!("output instruction walk failed: {e}"))?;
        for operand in insn.operands() {
            let operand = operand.map_err(|e| format!("output operand walk failed: {e}"))?;
            if let OperandKind::ConstantBuffer {
                register: 1,
                element,
            } = operand.kind
            {
                if insn.is_declaration() {
                    declared = Some(element);
                } else if element == SSDECAL_EYE_BIAS_REGISTER {
                    reads_bias = true;
                }
            }
        }
    }
    if !reads_bias {
        return Err(format!(
            "no instruction reads cb1[{SSDECAL_EYE_BIAS_REGISTER}]"
        ));
    }
    match declared {
        Some(size) if size > SSDECAL_EYE_BIAS_REGISTER => Ok(()),
        other => Err(format!(
            "cb1 is declared as {other:?} rows, which does not cover register \
             {SSDECAL_EYE_BIAS_REGISTER}",
        )),
    }
}

/// The localisation for a decal drawn once is offered the same shaders as the bias, and must take
/// the same twelve `ssdecal*` permutations and decline every other pixel shader. Each result must
/// re-parse, keep a walkable token stream, declare the eyes' buffer at its full size, read every
/// basis row from it and none from `cb1`, and compose with nothing else: the bias must find no site
/// left in it, since the two rewrites answer the same question two ways.
#[test]
fn corpus_ssdecal_localisation_matches_only_the_decal_permutations() {
    let Some(dir) = shader_dir() else {
        return;
    };

    let mut localized: Vec<String> = Vec::new();
    let mut invalid: Vec<String> = Vec::new();
    let mut other_errors: BTreeMap<String, usize> = BTreeMap::new();

    for entry in std::fs::read_dir(&dir).expect("read shader dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_none_or(|e| e != "dxbc") {
            continue;
        }
        let blob = std::fs::read(&path).expect("read blob");
        if stage(&blob) != Some(ShaderStage::Pixel) {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("?")
            .to_string();
        match localize_ssdecal(&blob) {
            Ok(out) => {
                localized.push(name.clone());
                if let Err(reason) = validate_localisation(&out) {
                    invalid.push(format!("{name}: {reason}"));
                }
            }
            Err(DxbcError::NoDepthUvFetch) => {}
            Err(e) => *other_errors.entry(e.to_string()).or_default() += 1,
        }
    }

    localized.sort();
    for line in &invalid {
        eprintln!("  invalid {line}");
    }
    assert!(
        invalid.is_empty(),
        "{} localized shaders are invalid",
        invalid.len()
    );
    assert!(
        other_errors.is_empty(),
        "the localisation errored outside the documented decline: {other_errors:?}",
    );
    assert_eq!(
        localized.len(),
        12,
        "the twelve ssdecal* permutations, and nothing else: {localized:?}",
    );
}

/// Structurally validate one localized blob: it re-parses, its token stream walks end to end, it
/// declares the eyes' buffer at its full size and reads the four basis rows through it, and it reads
/// no basis row from `cb1`.
fn validate_localisation(blob: &[u8]) -> Result<(), String> {
    let dxbc = Dxbc::parse(blob).map_err(|e| format!("output does not re-parse: {e}"))?;
    let shex = dxbc
        .shader_chunk()
        .ok_or_else(|| "output has no shader chunk".to_string())?;
    let stream = TokenStream::new(shex.body(blob))
        .map_err(|e| format!("output SHEX does not parse: {e}"))?;

    let mut declared = None;
    let mut eye_reads = 0usize;
    for insn in stream.instructions() {
        let insn = insn.map_err(|e| format!("output instruction walk failed: {e}"))?;
        for operand in insn.operands() {
            let operand = operand.map_err(|e| format!("output operand walk failed: {e}"))?;
            match operand.kind {
                OperandKind::ConstantBuffer { register, element }
                    if register == SSDECAL_EYES_CB_REGISTER && insn.is_declaration() =>
                {
                    declared = Some(element);
                }
                OperandKind::ConstantBuffer {
                    register: 1,
                    element,
                } if !insn.is_declaration() && element < 4 => {
                    return Err(format!("an instruction still reads cb1[{element}]"));
                }
                OperandKind::ConstantBufferDynamic { register }
                    if register == SSDECAL_EYES_CB_REGISTER =>
                {
                    eye_reads += 1;
                }
                _ => {}
            }
        }
    }
    if declared != Some(SSDECAL_EYES_CB_ROWS) {
        return Err(format!("the eyes' buffer is declared as {declared:?} rows"));
    }
    if eye_reads != 4 {
        return Err(format!("{eye_reads} reads of the eyes' blocks, not four"));
    }
    if !matches!(bias_ssdecal_depth_uv(blob), Err(DxbcError::NoDepthUvFetch)) {
        return Err("the depth-UV bias still finds its site".to_string());
    }
    Ok(())
}

/// A blob's shader stage, or `None` if it is not a parseable container.
fn stage(blob: &[u8]) -> Option<ShaderStage> {
    Dxbc::parse(blob)
        .ok()
        .and_then(|dxbc| dxbc.shader_chunk())
        .and_then(|shex| TokenStream::new(shex.body(blob)).ok())
        .map(|stream| stream.stage())
}
