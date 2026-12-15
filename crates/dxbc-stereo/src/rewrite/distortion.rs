//! Address the scene-colour copy the distortion particles refract from by the pixel position.
//!
//! The `distortionparticle` and `distortionparticleadditive` pixel shaders, and the
//! `particleeffectrefraction` one, bend the scene behind a sprite by sampling a copy of the scene
//! colour at a displaced screen UV. The vertex shader hands them the sprite's clip position mapped
//! to `[0, 1]`, and the pixel shader divides by `w`:
//!
//! ```text
//! div r1.z, v1.z, v2.w                // the displacement's magnitude, in UV units
//! min r1.z, r1.z, l(0.02)
//! div r2.xy, v2.xyxx, v2.wwww         // the UV: the pixel's place in the view it was projected for
//! mad r1.xy, r1.xyxx, r1.zzzz, r2.xyxx
//! sample r1.xyz, r1.xyxx, t2.xyzw, s2    // the scene copy
//! ```
//!
//! The refraction shader forms the same UV into the `.yz` of a temporary and multiplies the displaced
//! coordinate by a scale from its own constant buffer before the sample.
//!
//! That UV is `[0, 1]` over one view, which addresses the whole of the copy only when one view
//! fills the target. A double-wide target holds both eyes side by side, so the same UV reaches
//! across both: a sprite in one eye shows a half-width copy of scenery from elsewhere in the frame,
//! with a seam at its eye's centre column, and the displacement is twice as wide in pixels as an
//! eye-sized target's.
//!
//! [`localize_distortion`] takes the UV from the pixel instead. The base UV is `SV_Position.xy`
//! over the size of the scene copy (measured with `resinfo`), which is the projective UV wherever
//! one view fills the copy, and the right UV under the collapse wherever the sprite is drawn. The
//! horizontal displacement is scaled by the eye's share of the copy's width, the displaced
//! coordinate is clamped to the texel centres of the eye's half so a sprite at the middle of the
//! frame does not read the other eye, and the eye is the half the pixel lies in, found from the
//! boundary the eye-camera rewrite reads ([`EYE_CAMERA_BOUNDARY_ROW`] in [`EYE_CAMERA_CB_REGISTER`]).
//! Where the boundary lies past every pixel, the eye is the whole copy, the scale is one, and the
//! shader samples what the original does.
//!
//! The original's divide becomes a zero, so the arithmetic after it leaves exactly the displacement
//! (through the refraction shader's own scale, where it has one), and the sample's address is
//! rebuilt from that displacement and the base. Where the refraction shader multiplies the whole
//! scene address by a scale, the reconstructed base takes the same scale too, so a scale other than
//! one does not leave the base unscaled:
//!
//! ```text
//! resinfo r5.xy, l(0), t2.xyzw            // the copy's size
//! div r6.xy, v0.xyxx, r5.xyxx             // the base UV
//! ...                                     // the eye's span, scale, and clamp bounds
//! mul r6.xy, r6.xyxx, cb1[0].xyxx         // the shader's own address scale, where it has one
//! mov r2.xy, l(0)                         // was: div r2.xy, v2.xyxx, v2.wwww
//! ...
//! mad r5.x, r1.x, r6.w, r6.x              // the displacement, scaled to the eye, from the base
//! max r5.x, r5.x, r5.z                    // and clamped to the eye's half
//! min r5.x, r5.x, r5.w
//! add r5.y, r1.y, r6.y
//! sample r1.xyz, r5.xyxx, t2.xyzw, s2
//! ```
//!
//! The shader is found by its shape: a pixel shader binding the `SceneMap` and `DistortionMap`
//! textures, with one divide of the second interpolated texture coordinate's `xy` by its `w` and one
//! sample of the scene copy after it.

use crate::{
    container::{Dxbc, DxbcError},
    isa::{
        INTERPOLATION_LINEAR_NOPERSPECTIVE, LENGTH_MASK, MODIFIER_NEG, OPCODE_ADD,
        OPCODE_DCL_CONSTANT_BUFFER, OPCODE_DCL_INPUT_PS_SIV, OPCODE_DCL_TEMPS, OPCODE_DIV,
        OPCODE_GE, OPCODE_MAD, OPCODE_MAX, OPCODE_MIN, OPCODE_MOV, OPCODE_MOVC, OPCODE_MUL,
        OPCODE_RESINFO, OPCODE_SAMPLE, OPERAND_CB_2D_SELECT_X, OPERAND_INPUT_MASK_XY,
        OPERAND_INPUT_SWIZZLE_XYXX, OPERAND_TEMP_MASK_XY, OPERAND_TEMP_SWIZZLE_XYXX,
        OPERAND_TYPE_CONSTANT_BUFFER, OPERAND_TYPE_IMMEDIATE32, OPERAND_TYPE_INPUT,
        OPERAND_TYPE_TEMP, RESOURCE_XXXX, SB_NAME_POSITION, SELECTION_MASK, SELECTION_SWIZZLE, W,
        X, Y, Z, dst, dst_mask, imm, input, instruction, src, src_mod,
    },
    rewrite::{
        camera::{EYE_CAMERA_BOUNDARY_ROW, EYE_CAMERA_CB_REGISTER, EYE_CAMERA_CB_ROWS},
        common::{OPERAND_CB_2D_IMM, declared_register, reassemble, signature_register},
        seam::{plain_source, resource_register, texture_bindings},
        volume::mark_position_read,
    },
    tokens::{ShaderStage, TokenStream},
};

/// Rewrite a distortion particle pixel shader so its scene lookup is addressed by the pixel position
/// and kept to the eye's half of a double-wide target (see the module docs). Returns
/// [`DxbcError::NoDistortion`] for a shader that is not one, or whose shape this rewrite does not
/// recognise, and [`DxbcError::EyeCameraSlotTaken`] for one that already declares the buffer the eye
/// boundary is read from.
pub fn localize_distortion(blob: &[u8]) -> Result<Vec<u8>, DxbcError> {
    let dxbc = Dxbc::parse(blob)?;
    let chunk = |tag: &[u8; 4]| dxbc.chunk(tag).map(|chunk| chunk.body(blob));
    let bindings = texture_bindings(chunk(b"RDEF").ok_or(DxbcError::NoDistortion)?)
        .ok_or(DxbcError::NoDistortion)?;
    let register = |name: &[u8]| {
        bindings
            .iter()
            .find_map(|(bound, register)| (*bound == name).then_some(*register))
    };
    let (Some(scene), Some(_)) = (register(SCENE_TEXTURE), register(DISTORTION_TEXTURE)) else {
        return Err(DxbcError::NoDistortion);
    };
    let stream = TokenStream::new(chunk(b"SHEX").ok_or(DxbcError::UnsupportedShaderModel)?)?;
    if stream.stage() != ShaderStage::Pixel {
        return Err(DxbcError::NoDistortion);
    }
    let isgn = chunk(b"ISGN").ok_or(DxbcError::MissingInputSignature)?;
    let (position, _) =
        signature_register(isgn, "SV_Position", 0).ok_or(DxbcError::NoPixelPosition)?;
    let (projective, _) = signature_register(isgn, "TEXCOORD", 1).ok_or(DxbcError::NoDistortion)?;

    let tokens = stream.tokens();
    let mut temps = None;
    let mut position_declared = false;
    for insn in stream.instructions() {
        let insn = insn?;
        match insn.opcode {
            OPCODE_DCL_TEMPS => temps = tokens.get(insn.start + 1).copied(),
            OPCODE_DCL_INPUT_PS_SIV if tokens.get(insn.end - 1) == Some(&SB_NAME_POSITION) => {
                let operand = *tokens
                    .get(insn.start + 1)
                    .ok_or(DxbcError::UnexpectedEndOfTokens)?;
                if (operand >> 4) & 0b0011 != 0b0011 {
                    return Err(DxbcError::NoDistortion);
                }
                position_declared = true;
            }
            OPCODE_DCL_CONSTANT_BUFFER
                if declared_register(tokens, &insn)? == EYE_CAMERA_CB_REGISTER =>
            {
                return Err(DxbcError::EyeCameraSlotTaken);
            }
            _ => {}
        }
    }
    let first = temps.ok_or(DxbcError::NoDistortion)?;

    let mut rewriter = Rewriter {
        tokens,
        registers: Registers {
            a: first,
            b: first + 1,
            position,
            projective,
            scene,
        },
        out: tokens[..2].to_vec(),
        bases: 0,
        samples: 0,
        scaled: false,
    };
    let mut prologue_emitted = false;
    for insn in stream.instructions() {
        let insn = insn?;
        if insn.is_declaration() {
            if insn.opcode == OPCODE_DCL_TEMPS {
                rewriter
                    .out
                    .extend([tokens[insn.start], first + ADDED_TEMPS]);
            } else {
                rewriter
                    .out
                    .extend_from_slice(&tokens[insn.start..insn.end]);
            }
            continue;
        }
        if !prologue_emitted {
            rewriter.emit_declarations(position_declared);
            prologue_emitted = true;
        }
        rewriter.rewrite(&insn)?;
    }
    if rewriter.bases != 1 || rewriter.samples != 1 {
        return Err(DxbcError::NoDistortion);
    }
    let mut out = rewriter.out;
    out[1] = u32::try_from(out.len()).map_err(|_| DxbcError::InstructionTooLong)?;
    reassemble(
        &dxbc,
        blob,
        mark_position_read(isgn).map_err(|_| DxbcError::NoDistortion)?,
        chunk(b"OSGN")
            .ok_or(DxbcError::MissingOutputSignature)?
            .to_vec(),
        out.iter().flat_map(|token| token.to_le_bytes()).collect(),
        false,
    )
}

/// The names the distortion pixel shaders bind the scene-colour copy and the sprite's distortion
/// texture under.
const SCENE_TEXTURE: &[u8] = b"SceneMap";
const DISTORTION_TEXTURE: &[u8] = b"DistortionMap";

/// The temporaries the rewrite adds after the shader's own.
const ADDED_TEMPS: u32 = 2;

/// `vN.wwww` as a source, followed by the register index.
const OPERAND_INPUT_SWIZZLE_WWWW: u32 = 2
    | SELECTION_SWIZZLE << 2
    | (W | W << 2 | W << 4 | W << 6) << 4
    | OPERAND_TYPE_INPUT << 12
    | 1 << 20;

/// `tN.xyzw` as a resource operand, followed by the register index: a `resinfo` through it writes the
/// texture's width and height to the first two components of its destination.
const RESOURCE_XYZW: u32 = RESOURCE_XXXX | (X | Y << 2 | Z << 4 | W << 6) << 4;

/// The register numbers the rewrite reads and writes.
#[derive(Clone, Copy)]
struct Registers {
    /// The first added temporary: the copy's width in `.x` and its height in `.y` until the sample,
    /// whose address then takes both, scratch in `.z` and `.w` while the eye's half is measured, and
    /// the lower and upper clamp bounds in `.z` and `.w`, in UV units, from then on.
    a: u32,
    /// The second added temporary: the base UV in `.xy`, scratch in `.z`, and the displacement's
    /// horizontal scale in `.w`.
    b: u32,
    /// The `SV_Position` input register.
    position: u32,
    /// The input register of the interpolated projective screen coordinate.
    projective: u32,
    /// The texture register of the scene-colour copy.
    scene: u32,
}

struct Rewriter<'a> {
    tokens: &'a [u32],
    registers: Registers,
    out: Vec<u32>,
    /// How many projective divides became the pixel position.
    bases: usize,
    /// How many scene-copy samples were rebuilt.
    samples: usize,
    /// Whether the shader's own scale of the whole scene address was found and applied to the base.
    scaled: bool,
}

impl Rewriter<'_> {
    fn emit_declarations(&mut self, position_declared: bool) {
        self.out.extend([
            (4 << 24) | OPCODE_DCL_CONSTANT_BUFFER,
            OPERAND_CB_2D_IMM,
            EYE_CAMERA_CB_REGISTER,
            EYE_CAMERA_CB_ROWS,
        ]);
        if !position_declared {
            self.out.extend([
                (4 << 24) | (INTERPOLATION_LINEAR_NOPERSPECTIVE << 11) | OPCODE_DCL_INPUT_PS_SIV,
                OPERAND_INPUT_MASK_XY,
                self.registers.position,
                SB_NAME_POSITION,
            ]);
        }
    }

    fn rewrite(&mut self, insn: &crate::tokens::Instruction<'_>) -> Result<(), DxbcError> {
        let tokens = self.tokens;
        let offsets: Vec<usize> = insn
            .operands()
            .map(|operand| operand.map(|operand| operand.token_offset))
            .collect::<Result<_, _>>()?;
        let span = |index: usize| {
            let end = offsets.get(index + 1).copied().unwrap_or(insn.end);
            offsets[index]..end
        };
        let projective = self.registers.projective;

        // `div rN.xy, vP.xyxx, vP.wwww`: the projective UV, formed in two components of a temporary.
        if insn.opcode == OPCODE_DIV
            && offsets.len() == 3
            && is_projective_pair(
                &tokens[span(0)],
                &tokens[span(1)],
                &tokens[span(2)],
                projective,
            )
        {
            if self.bases != 0 || self.samples != 0 {
                return Err(DxbcError::NoDistortion);
            }
            self.emit_base();
            self.emit(OPCODE_MOV, &[&tokens[span(0)], &imm(0)]);
            self.bases += 1;
            return Ok(());
        }

        // `mul rN.xy, rN.xyxx, scale`: the refraction shader's scale on the whole scene address.
        // The multiply already scales the displacement, which is all the zeroed base leaves in
        // the address; scale the reconstructed base by the same operand.
        if insn.opcode == OPCODE_MUL
            && self.bases == 1
            && self.samples == 0
            && !self.scaled
            && offsets.len() == 3
            && is_address_scale(&tokens[span(0)], &tokens[span(1)], &tokens[span(2)])
        {
            self.out.extend_from_slice(&tokens[insn.start..insn.end]);
            self.emit(
                OPCODE_MUL,
                &[
                    &dst_mask(self.registers.b, 0b0011),
                    &[OPERAND_TEMP_SWIZZLE_XYXX, self.registers.b],
                    &tokens[span(2)],
                ],
            );
            self.scaled = true;
            return Ok(());
        }

        // `sample rN.xyz, rM.xyxx, tScene, sS`: the scene lookup.
        if insn.opcode == OPCODE_SAMPLE
            && offsets.len() == 4
            && resource_register(&tokens[span(2)]) == Some(self.registers.scene)
        {
            let address = plain_source(&tokens[span(1)])
                .filter(|address| address.operand_type == OPERAND_TYPE_TEMP)
                .ok_or(DxbcError::NoDistortion)?;
            if self.bases != 1 || self.samples != 0 {
                return Err(DxbcError::NoDistortion);
            }
            self.emit_address(
                &address.operand(address.components[0]),
                &address.operand(address.components[1]),
            );
            let start = self.out.len();
            self.out.extend_from_slice(&tokens[insn.start..offsets[1]]);
            self.out
                .extend([OPERAND_TEMP_SWIZZLE_XYXX, self.registers.a]);
            self.out.extend_from_slice(&tokens[offsets[2]..insn.end]);
            let length = self.out.len() - start;
            self.out[start] = (self.out[start] & !LENGTH_MASK) | instruction(0, length)?;
            self.samples += 1;
            return Ok(());
        }

        self.out.extend_from_slice(&tokens[insn.start..insn.end]);
        Ok(())
    }

    /// Emit the base UV in `b.xy`, the horizontal scale in `b.w`, and the clamp bounds in `a.z` and
    /// `a.w`, from the pixel position, the scene copy's size, and the eye boundary.
    fn emit_base(&mut self) {
        let Registers {
            a,
            b,
            position,
            scene,
            ..
        } = self.registers;
        let boundary = [
            OPERAND_CB_2D_SELECT_X,
            EYE_CAMERA_CB_REGISTER,
            EYE_CAMERA_BOUNDARY_ROW,
        ];
        let half = 0.5f32.to_bits();
        let pixel_x = input(position, X);
        self.emit(
            OPCODE_RESINFO,
            &[&dst_mask(a, 0b0011), &imm(0), &[RESOURCE_XYZW, scene]],
        );
        self.emit(
            OPCODE_DIV,
            &[
                &dst_mask(b, 0b0011),
                &[OPERAND_INPUT_SWIZZLE_XYXX, position],
                &[OPERAND_TEMP_SWIZZLE_XYXX, a],
            ],
        );
        // The pixel's half: all ones in the right eye's, and the half's first and last pixels.
        self.emit(OPCODE_GE, &[&dst(a, Z), &pixel_x, &boundary]);
        self.emit(OPCODE_MOVC, &[&dst(a, W), &src(a, Z), &boundary, &imm(0)]);
        self.emit(OPCODE_MIN, &[&dst(b, Z), &boundary, &src(a, X)]);
        self.emit(
            OPCODE_MOVC,
            &[&dst(b, Z), &src(a, Z), &src(a, X), &src(b, Z)],
        );
        // The half's share of the copy's width scales the horizontal displacement.
        self.emit(
            OPCODE_ADD,
            &[&dst(b, W), &src(b, Z), &src_mod(a, W, MODIFIER_NEG)],
        );
        self.emit(OPCODE_DIV, &[&dst(b, W), &src(b, W), &src(a, X)]);
        // The clamp bounds: the centres of the half's first and last texels, as UVs.
        self.emit(OPCODE_ADD, &[&dst(a, Z), &src(a, W), &imm(half)]);
        self.emit(OPCODE_DIV, &[&dst(a, Z), &src(a, Z), &src(a, X)]);
        self.emit(
            OPCODE_ADD,
            &[&dst(a, W), &src(b, Z), &imm((-0.5f32).to_bits())],
        );
        self.emit(OPCODE_DIV, &[&dst(a, W), &src(a, W), &src(a, X)]);
    }

    /// Emit the sample's address in `a.xy`: the base UV, plus the displacement in `u` and `v` scaled
    /// to the eye and clamped to the eye's half horizontally.
    fn emit_address(&mut self, u: &[u32; 2], v: &[u32; 2]) {
        let Registers { a, b, .. } = self.registers;
        self.emit(OPCODE_MAD, &[&dst(a, X), u, &src(b, W), &src(b, X)]);
        self.emit(OPCODE_MAX, &[&dst(a, X), &src(a, X), &src(a, Z)]);
        self.emit(OPCODE_MIN, &[&dst(a, X), &src(a, X), &src(a, W)]);
        self.emit(OPCODE_ADD, &[&dst(a, Y), v, &src(b, Y)]);
    }

    fn emit(&mut self, opcode: u32, operands: &[&[u32]]) {
        let length = 1 + operands.iter().map(|operand| operand.len()).sum::<usize>();
        self.out
            .push(instruction(opcode, length).expect("added instructions are short"));
        for operand in operands {
            self.out.extend_from_slice(operand);
        }
    }
}

/// Whether `destination = source / divisor` forms the projective UV of the interpolated coordinate in
/// register `projective`: a temporary's two selected components written from that register's `x` and
/// `y` over its `w`.
fn is_projective_pair(
    destination: &[u32],
    source: &[u32],
    divisor: &[u32],
    projective: u32,
) -> bool {
    let (&[destination_token, _], &[source_token, source_register]) = (destination, source) else {
        return false;
    };
    let mask = (destination_token >> 4) & 0xf;
    let lanes: Vec<u32> = (0..4)
        .filter(|component| mask & (1 << component) != 0)
        .map(|component| (source_token >> (4 + 2 * component)) & 0x3)
        .collect();
    (destination_token >> 12) & 0xff == OPERAND_TYPE_TEMP
        && (destination_token >> 2) & 0x3 == SELECTION_MASK
        && (source_token >> 12) & 0xff == OPERAND_TYPE_INPUT
        && (source_token >> 2) & 0x3 == SELECTION_SWIZZLE
        && source_register == projective
        && divisor == [OPERAND_INPUT_SWIZZLE_WWWW, projective]
        && lanes == [X, Y]
}

/// Whether `destination = source * scale` is the refraction shader's scale on the whole scene
/// address: both components of a temporary's `.xy`, by the temporary itself under `.xyxx`,
/// multiplied by a constant buffer or an immediate scale.
fn is_address_scale(destination: &[u32], source: &[u32], scale: &[u32]) -> bool {
    let ([OPERAND_TEMP_MASK_XY, register], [OPERAND_TEMP_SWIZZLE_XYXX, source_register]) =
        (destination, source)
    else {
        return false;
    };
    if register != source_register {
        return false;
    }
    scale.first().is_some_and(|&token| {
        token & (1 << 31) == 0
            && matches!(
                (token >> 12) & 0xff,
                OPERAND_TYPE_CONSTANT_BUFFER | OPERAND_TYPE_IMMEDIATE32
            )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The constants the matcher compares against are the tokens fxc emits for the same operands.
    #[test]
    fn the_operand_tokens_match_the_compilers() {
        assert_eq!(OPERAND_INPUT_SWIZZLE_WWWW, 0x0010_1ff6);
        assert_eq!(RESOURCE_XYZW, 0x0010_7e46);
    }
}
