//! Keep what the WaveWorks water looks up behind its surface inside the eye's half of a double-wide target.
//!
//! The `nvwater*` pixel shaders bend the scene behind the surface, and the screen-space reflections, by adding
//! an offset the waves drive to the screen UV, `SV_Position × cb0[8].zw`:
//!
//! ```text
//! mad r2.xy, v0.xyxx, cb0[8].zwzz, r2.xyxx          // the screen UV, bent
//! sample r2.xyz, r2.xyxx, t3.xyzw, s2               // g_RefractionTexture, through a mirroring sampler
//! ```
//!
//! The offset is a share of the picture. On a target that holds both eyes side by side, the same share is twice
//! as far across an eye, so the water bends twice as much sideways as it should. It also reaches past the middle
//! of the target, where an eye-sized picture would end and the sampler would mirror it, and shows the other
//! eye's scene there, behind a straight upright edge.
//!
//! [`localize_water_lookups`] rebuilds the horizontal coordinate of every such lookup for one eye. The plain
//! screen UV is known from the pixel, so the point halfway to it has half the offset, whatever arithmetic made
//! it. That point is then mirrored at the middle of the target, as the sampler does at the other edge, and kept
//! half a texel clear of it so that the filter does not blend the eyes:
//!
//! ```text
//! mul rT.z, v0.x, cb0[8].z             // the plain screen UV
//! add rT.x, rT.z, <u>                  // and the bent one: twice the point halfway between them
//! mul rT.x, rT.x, l(0.5)
//! add rT.z, -rT.x, l(1.0)
//! min rT.x, rT.x, rT.z                 // mirrored at the middle; max for the right eye
//! mad rT.z, cb0[8].z, l(-0.5), l(0.5)  // half a texel short of it; past it for the right eye
//! min rT.x, rT.x, rT.z
//! mov rT.y, <v>
//! sample <dst>, rT.xyxx, ...
//! ```
//!
//! A lookup whose coordinate is not bent comes out as it was. The screen-space reflections are looked up at the
//! screen UV times the G-buffer's UV scale (`g_UVScale`), so theirs is taken through the same steps in units of
//! that scale, but for the half texel, since their target's texels are not the scene's.
//!
//! The planar reflection has a texture of one eye's size and is left to
//! [`localize_planar_reflection`](crate::localize_planar_reflection).

use crate::{
    container::{Dxbc, DxbcError},
    isa::{
        LENGTH_MASK, MODIFIER_NEG, OPCODE_ADD, OPCODE_DCL_INPUT_PS_SIV, OPCODE_DCL_TEMPS,
        OPCODE_MAD, OPCODE_MAX, OPCODE_MIN, OPCODE_MOV, OPCODE_MUL, OPCODE_SAMPLE,
        OPERAND_CB_2D_SELECT_X, OPERAND_CB_2D_SELECT_Z, OPERAND_TEMP_SWIZZLE_XYXX,
        OPERAND_TYPE_TEMP, SB_NAME_POSITION, X, Y, Z, dst, imm, input, instruction, src, src_mod,
    },
    rewrite::{
        common::{reassemble, signature_register},
        planar::constant_location,
        seam::{plain_source, resource_register, texture_bindings},
    },
    tokens::{Instruction, ShaderStage, TokenStream},
};

/// Rewrite a water pixel shader so that the scene and the screen-space reflections it looks up bent stay in the
/// left (`right == false`) or right eye's half of a double-wide target, bent as far as on an eye-sized one (see
/// the module docs). Returns [`DxbcError::NoWaterLookups`] for a shader that binds no refracted scene, or looks
/// it up in a shape this rewrite does not recognise.
pub fn localize_water_lookups(blob: &[u8], right: bool) -> Result<Vec<u8>, DxbcError> {
    let dxbc = Dxbc::parse(blob)?;
    let chunk = |tag: &[u8; 4]| dxbc.chunk(tag).map(|chunk| chunk.body(blob));
    let rdef = chunk(b"RDEF").ok_or(DxbcError::NoWaterLookups)?;
    let bindings = texture_bindings(rdef).ok_or(DxbcError::NoWaterLookups)?;
    let bound = |names: &[&[u8]]| -> Vec<u32> {
        bindings
            .iter()
            .filter(|(name, _)| names.contains(name))
            .map(|(_, register)| *register)
            .collect()
    };
    let scene = bound(&SCENE_TEXTURES);
    if !bindings.iter().any(|(name, _)| *name == REFRACTION) {
        return Err(DxbcError::NoWaterLookups);
    }
    let reflections = bound(&REFLECTION_TEXTURES);
    let scale = constant_location(rdef, UV_SCALE)
        .filter(|location| location.component == X)
        .map(|location| [OPERAND_CB_2D_SELECT_X, location.slot, location.register]);
    if !reflections.is_empty() && scale.is_none() {
        return Err(DxbcError::NoWaterLookups);
    }

    let stream = TokenStream::new(chunk(b"SHEX").ok_or(DxbcError::UnsupportedShaderModel)?)?;
    if stream.stage() != ShaderStage::Pixel {
        return Err(DxbcError::NoWaterLookups);
    }
    let isgn = chunk(b"ISGN").ok_or(DxbcError::MissingInputSignature)?;
    let (position, _) =
        signature_register(isgn, "SV_Position", 0).ok_or(DxbcError::NoPixelPosition)?;
    let tokens = stream.tokens();
    let mut temps = None;
    let mut position_declared = false;
    for insn in stream.instructions() {
        let insn = insn?;
        match insn.opcode {
            OPCODE_DCL_TEMPS => temps = tokens.get(insn.start + 1).copied(),
            OPCODE_DCL_INPUT_PS_SIV => {
                position_declared |= tokens.get(insn.end - 1) == Some(&SB_NAME_POSITION)
                    && (tokens[insn.start + 1] >> 4) & 1 == 1;
            }
            _ => {}
        }
    }
    let (Some(temp), true) = (temps, position_declared) else {
        return Err(DxbcError::NoWaterLookups);
    };

    let mut rewriter = Rewriter {
        tokens,
        temp,
        position,
        right,
        out: tokens[..2].to_vec(),
    };
    let mut lookups = 0;
    for insn in stream.instructions() {
        let insn = insn?;
        if insn.opcode == OPCODE_DCL_TEMPS {
            rewriter.out.extend([tokens[insn.start], temp + 1]);
            continue;
        }
        let operands = insn
            .operands()
            .map(|operand| operand.map(|operand| operand.token_offset))
            .collect::<Result<Vec<_>, _>>()?;
        let read = (!insn.is_declaration())
            .then(|| {
                (0..operands.len()).find_map(|index| {
                    let end = operands.get(index + 1).copied().unwrap_or(insn.end);
                    resource_register(&tokens[operands[index]..end])
                })
            })
            .flatten();
        let scale = match read {
            Some(register) if scene.contains(&register) => None,
            Some(register) if reflections.contains(&register) => scale,
            _ => {
                rewriter
                    .out
                    .extend_from_slice(&tokens[insn.start..insn.end]);
                continue;
            }
        };
        rewriter.rewrite(&insn, &operands, scale)?;
        lookups += 1;
    }
    if lookups == 0 {
        return Err(DxbcError::NoWaterLookups);
    }
    let mut out = rewriter.out;
    out[1] = u32::try_from(out.len()).map_err(|_| DxbcError::InstructionTooLong)?;
    reassemble(
        &dxbc,
        blob,
        isgn.to_vec(),
        chunk(b"OSGN")
            .ok_or(DxbcError::MissingOutputSignature)?
            .to_vec(),
        out.iter().flat_map(|token| token.to_le_bytes()).collect(),
        false,
    )
}

/// The name the water binds the copy of the scene it bends under.
const REFRACTION: &[u8] = b"g_RefractionTexture";
/// The textures the water looks up at the screen UV: that copy, and its depth.
const SCENE_TEXTURES: [&[u8]; 2] = [REFRACTION, b"g_RefractionDepthTextureResolved"];
/// The textures it looks up at the screen UV times [`UV_SCALE`]: the screen-space reflections.
const REFLECTION_TEXTURES: [&[u8]; 2] = [
    b"g_DynamicLocalReflectionTexture",
    b"g_DynamicLocalReflectionAlphaTexture",
];
const UV_SCALE: &[u8] = b"g_UVScale";

/// `cb0[8].z`, the inverse of the target's width.
const INVERSE_WIDTH: [u32; 3] = [OPERAND_CB_2D_SELECT_Z, 0, 8];

struct Rewriter<'a> {
    tokens: &'a [u32],
    /// The added temporary: the lookup's coordinate in `.x` and `.y`, and scratch in `.z`.
    temp: u32,
    /// The `SV_Position` input register.
    position: u32,
    right: bool,
    out: Vec<u32>,
}

impl Rewriter<'_> {
    /// Emit the sample `insn` at its rebuilt coordinate, which is in units of `scale` when it has one.
    fn rewrite(
        &mut self,
        insn: &Instruction<'_>,
        operands: &[usize],
        scale: Option<[u32; 3]>,
    ) -> Result<(), DxbcError> {
        let tokens = self.tokens;
        let &[_, address, resource, _] = operands else {
            return Err(DxbcError::NoWaterLookups);
        };
        if insn.opcode != OPCODE_SAMPLE {
            return Err(DxbcError::NoWaterLookups);
        }
        let bent = plain_source(&tokens[address..resource])
            .filter(|source| source.operand_type == OPERAND_TYPE_TEMP)
            .ok_or(DxbcError::NoWaterLookups)?;
        let [u, v] = [0, 1].map(|index| bent.operand(bent.components[index]));

        let t = self.temp;
        let half = imm(0.5f32.to_bits());
        let toward_the_eye = if self.right { OPCODE_MAX } else { OPCODE_MIN };
        let position = input(self.position, X);
        self.emit(OPCODE_MUL, &[&dst(t, Z), &position, &INVERSE_WIDTH]);
        if let Some(scale) = &scale {
            self.emit(OPCODE_MUL, &[&dst(t, Z), &src(t, Z), scale]);
        }
        self.emit(OPCODE_ADD, &[&dst(t, X), &src(t, Z), &u]);
        self.emit(OPCODE_MUL, &[&dst(t, X), &src(t, X), &half]);
        let mirrored = src_mod(t, X, MODIFIER_NEG);
        match &scale {
            Some(scale) => self.emit(OPCODE_ADD, &[&dst(t, Z), &mirrored, scale]),
            None => self.emit(OPCODE_ADD, &[&dst(t, Z), &mirrored, &imm(1f32.to_bits())]),
        }
        self.emit(toward_the_eye, &[&dst(t, X), &src(t, X), &src(t, Z)]);
        if scale.is_none() {
            let clear: f32 = if self.right { 0.5 } else { -0.5 };
            self.emit(
                OPCODE_MAD,
                &[&dst(t, Z), &INVERSE_WIDTH, &imm(clear.to_bits()), &half],
            );
            self.emit(toward_the_eye, &[&dst(t, X), &src(t, X), &src(t, Z)]);
        }
        self.emit(OPCODE_MOV, &[&dst(t, Y), &v]);

        let start = self.out.len();
        self.out.extend_from_slice(&tokens[insn.start..address]);
        self.out.extend([OPERAND_TEMP_SWIZZLE_XYXX, t]);
        self.out.extend_from_slice(&tokens[resource..insn.end]);
        let length = self.out.len() - start;
        self.out[start] = (self.out[start] & !LENGTH_MASK) | instruction(0, length)?;
        Ok(())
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
