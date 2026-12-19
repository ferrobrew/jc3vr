//! The encoding of the body's kinds: the version 8 pose samples and grounded rig, the version 9 IK
//! body sample and the pose's solve step, and the version 10 drawn arms.
//!
//! A pose sample's bones are a `u32` mask of the bones present, then each present bone's
//! model-space position as three `i16`s of a tenth of a millimetre and its rotation as its smallest
//! three components ([`crate::quant`]).

use glam::{Vec2, Vec3};

use crate::{
    event::{
        BoneSet, DrawnArms, EstimateSample, IkBodySample, IkFootSample, IkGoal, IkTarget,
        IkWeightsSample, PoseSample, PoseStage, RigConfig, RigInput, RigResult, RigSample,
    },
    event_codec::{
        TELEMETRY_VERSION, invalid, label, list, opt, opt_f32, opt_label, opt_vec3, read_label,
        read_list, read_opt, read_opt_f32, read_opt_label, read_opt_vec3,
    },
    model::Pose,
    quant::{self, BONE_POSITION_STEP},
    wire::{DecodeError, Decoder, Encoder},
};

pub(super) fn pose(out: &mut Encoder, pose: &PoseSample) {
    out.u64(pose.pass);
    out.u8(match pose.stage {
        PoseStage::PreIk => 0,
        PoseStage::Final => 1,
    });
    out.pose(&pose.character);
    out.u8(match pose.set {
        BoneSet::Body => 1,
    });
    let present =
        |bone: &Option<Pose>| bone.filter(|b| quant::fits(b.position, BONE_POSITION_STEP));
    let mut mask = 0u32;
    for (index, bone) in pose.bones.iter().enumerate().take(32) {
        if present(bone).is_some() {
            mask |= 1 << index;
        }
    }
    out.u32(mask);
    for bone in pose.bones.iter().take(32).filter_map(present) {
        quant::fixed3(out, bone.position, BONE_POSITION_STEP);
        quant::rotation(out, bone.orientation);
    }
    list(out, &pose.targets, ik_target);
    opt_label(out, &pose.solve_step);
}

pub(super) fn read_pose(input: &mut Decoder, version: u16) -> Result<PoseSample, DecodeError> {
    let pass = input.u64()?;
    let offset = input.offset();
    let stage = match input.u8()? {
        0 => PoseStage::PreIk,
        1 => PoseStage::Final,
        value => return Err(invalid(offset, "the pose stage", value.into())),
    };
    let character = input.pose()?;
    let offset = input.offset();
    let set = match input.u8()? {
        1 => BoneSet::Body,
        value => return Err(invalid(offset, "the bone set", value.into())),
    };
    let count = set.names().len();
    let offset = input.offset();
    let mask = input.u32()?;
    if count < 32 && mask >> count != 0 {
        return Err(invalid(offset, "the bone mask", mask.into()));
    }
    let bones = (0..count)
        .map(|index| {
            if mask & (1 << index) == 0 {
                return Ok(None);
            }
            Ok(Some(Pose {
                position: quant::read_fixed3(input, BONE_POSITION_STEP)?,
                orientation: quant::read_rotation(input)?,
            }))
        })
        .collect::<Result<_, DecodeError>>()?;
    let targets = read_list(input, "the IK target count", read_ik_target)?;
    let solve_step = if version >= TELEMETRY_VERSION {
        read_opt_label(input, "the pose solve step")?
    } else {
        None
    };
    Ok(PoseSample {
        pass,
        stage,
        character,
        set,
        bones,
        targets,
        solve_step,
    })
}

fn ik_target(out: &mut Encoder, target: &IkTarget) {
    out.i32(target.effector);
    match &target.goal {
        IkGoal::Position(position) => {
            out.u8(0);
            out.vec3(*position);
        }
        IkGoal::Rotation { axis, angle_rad } => {
            out.u8(1);
            out.vec3(*axis);
            out.f32(*angle_rad);
        }
    }
    out.f32(target.reach);
    out.f32(target.pull);
}

fn read_ik_target(input: &mut Decoder) -> Result<IkTarget, DecodeError> {
    let effector = input.i32()?;
    let offset = input.offset();
    let goal = match input.u8()? {
        0 => IkGoal::Position(input.vec3()?),
        1 => IkGoal::Rotation {
            axis: input.vec3()?,
            angle_rad: input.f32()?,
        },
        value => return Err(invalid(offset, "the IK goal", value.into())),
    };
    Ok(IkTarget {
        effector,
        goal,
        reach: input.f32()?,
        pull: input.f32()?,
    })
}

pub(super) fn rig(out: &mut Encoder, rig: &RigSample) {
    let input = &rig.input;
    out.vec3(input.eyes);
    out.quat(input.head);
    for hand in &input.hands {
        opt(out, hand.as_ref(), |out, p| out.vec3(*p));
    }
    out.vec2(input.pelvis);
    super::bools(out, [input.moving, input.sample_height]);
    out.f32(input.dt_s);
    let o = &rig.output;
    out.vec3(o.neck);
    out.vec3(o.waist);
    out.f32(o.spine_m);
    out.vec2(o.offset);
    out.vec2(o.bend);
    out.f32(o.lean_reach_m);
    out.vec2(o.step_demand);
    out.f32(o.crouch_m);
    super::bools(out, [o.hands_reaching, o.turning]);
    label(out, &o.phase);
    out.vec2(o.gap);
    out.f32(o.body_yaw);
    out.f32(o.chest_yaw);
    out.f32(o.yaw_target);
    opt_label(out, &o.turn_cause);
    out.f32(o.standing_neck_m);
    out.u64(o.steps);
    out.f32(rig.floor_m);
    opt(out, rig.snapped_to.as_ref(), |out, p| out.vec2(*p));
}

pub(super) fn read_rig(input: &mut Decoder) -> Result<RigSample, DecodeError> {
    let eyes = input.vec3()?;
    let head = input.quat()?;
    let hands = [
        read_opt(input, "the rig's left hand flag", |input| input.vec3())?,
        read_opt(input, "the rig's right hand flag", |input| input.vec3())?,
    ];
    let pelvis = input.vec2()?;
    let [moving, sample_height] = super::read_bools(input, "the rig's input flags")?;
    let dt_s = input.f32()?;
    let neck = input.vec3()?;
    let waist = input.vec3()?;
    let spine_m = input.f32()?;
    let offset = input.vec2()?;
    let bend = input.vec2()?;
    let lean_reach_m = input.f32()?;
    let step_demand = input.vec2()?;
    let crouch_m = input.f32()?;
    let [hands_reaching, turning] = super::read_bools(input, "the rig's output flags")?;
    Ok(RigSample {
        input: RigInput {
            eyes,
            head,
            hands,
            pelvis,
            moving,
            sample_height,
            dt_s,
        },
        output: RigResult {
            neck,
            waist,
            spine_m,
            offset,
            bend,
            lean_reach_m,
            step_demand,
            crouch_m,
            hands_reaching,
            phase: read_label(input, "the step phase")?,
            gap: input.vec2()?,
            body_yaw: input.f32()?,
            chest_yaw: input.f32()?,
            yaw_target: input.f32()?,
            turning,
            turn_cause: read_opt_label(input, "the turn cause")?,
            standing_neck_m: input.f32()?,
            steps: input.u64()?,
        },
        floor_m: input.f32()?,
        snapped_to: read_opt(input, "the rig's snap flag", |input| -> Result<Vec2, _> {
            input.vec2()
        })?,
    })
}

pub(super) fn rig_config(out: &mut Encoder, config: &RigConfig) {
    out.f32(config.height_m);
    out.f32(config.eye_height_m);
    out.f32(config.body_eye_height_m);
    out.f32(config.body_hip_height_m);
    out.long_str(&config.tuning_json);
    out.bool(config.repeat);
}

pub(super) fn read_rig_config(input: &mut Decoder) -> Result<RigConfig, DecodeError> {
    Ok(RigConfig {
        height_m: input.f32()?,
        eye_height_m: input.f32()?,
        body_eye_height_m: input.f32()?,
        body_hip_height_m: input.f32()?,
        tuning_json: input.long_str("the rig tuning")?.into(),
        repeat: input.bool("the rig config repeat flag")?,
    })
}

pub(super) fn ik_body(out: &mut Encoder, sample: &IkBodySample) {
    label(out, &sample.state);
    opt_label(out, &sample.stand_down);
    label(out, &sample.case);
    let w = &sample.weights;
    out.f32(w.pelvis_position);
    out.f32(w.pelvis_orientation);
    out.f32(w.spine);
    out.f32(w.feet);
    out.f32(w.air_legs);
    label(out, &sample.source);
    out.f32(sample.estimate_weight);
    opt_vec3(out, sample.fk_pelvis);
    opt_vec3(out, sample.seeded_hips);
    out.f32(sample.hips_moved_m);
    out.f32(sample.hips_held_deg);
    out.f32(sample.pelvis_drop_m);
    for foot in &sample.feet {
        label(out, &foot.contact);
        out.bool(foot.planted);
        out.bool(foot.braced);
        opt_vec3(out, foot.target);
    }
    out.u32(sample.targets_queued);
    opt_vec3(out, sample.hips_target);
    for target in &sample.ankle_targets {
        opt_vec3(out, *target);
    }
    opt_label(out, &sample.solve_step);
    opt_f32(out, sample.hips_gap_m);
    for gap in &sample.ankle_gap_m {
        opt_f32(out, *gap);
    }
    opt(out, sample.estimate.as_ref(), |out, estimate| {
        out.f32(estimate.pelvis_yaw);
        out.f32(estimate.chest_yaw);
        out.f32(estimate.age_s);
        out.f32(estimate.readback_s);
        out.bool(estimate.stale);
        label(out, &estimate.posture);
    });
    out.bool(sample.on_moving_support);
}

pub(super) fn read_ik_body(input: &mut Decoder) -> Result<IkBodySample, DecodeError> {
    let state = read_label(input, "the IK body state")?;
    let stand_down = read_opt_label(input, "the IK body stand-down reason")?;
    let case = read_label(input, "the IK body case")?;
    let weights = IkWeightsSample {
        pelvis_position: input.f32()?,
        pelvis_orientation: input.f32()?,
        spine: input.f32()?,
        feet: input.f32()?,
        air_legs: input.f32()?,
    };
    let source = read_label(input, "the FK pelvis source")?;
    let estimate_weight = input.f32()?;
    let fk_pelvis = read_opt_vec3(input, "the FK pelvis flag")?;
    let seeded_hips = read_opt_vec3(input, "the seeded hips flag")?;
    let hips_moved_m = input.f32()?;
    let hips_held_deg = input.f32()?;
    let pelvis_drop_m = input.f32()?;
    let foot = |input: &mut Decoder| -> Result<IkFootSample, DecodeError> {
        Ok(IkFootSample {
            contact: read_label(input, "the foot contact")?,
            planted: input.bool("the foot planted flag")?,
            braced: input.bool("the foot braced flag")?,
            target: read_opt_vec3(input, "the foot target flag")?,
        })
    };
    let feet = [foot(input)?, foot(input)?];
    let targets_queued = input.u32()?;
    let hips_target = read_opt_vec3(input, "the hips target flag")?;
    let ankle_targets = [
        read_opt_vec3(input, "the left ankle target flag")?,
        read_opt_vec3(input, "the right ankle target flag")?,
    ];
    let solve_step = read_opt_label(input, "the IK body solve step")?;
    let hips_gap_m = read_opt_f32(input, "the hips gap flag")?;
    let ankle_gap_m = [
        read_opt_f32(input, "the left ankle gap flag")?,
        read_opt_f32(input, "the right ankle gap flag")?,
    ];
    let estimate = read_opt(input, "the estimate flag", |input| {
        Ok(EstimateSample {
            pelvis_yaw: input.f32()?,
            chest_yaw: input.f32()?,
            age_s: input.f32()?,
            readback_s: input.f32()?,
            stale: input.bool("the estimate stale flag")?,
            posture: read_label(input, "the estimate posture")?,
        })
    })?;
    let on_moving_support = input.bool("the moving support flag")?;
    Ok(IkBodySample {
        state,
        stand_down,
        case,
        weights,
        source,
        estimate_weight,
        fk_pelvis,
        seeded_hips,
        hips_moved_m,
        hips_held_deg,
        pelvis_drop_m,
        feet,
        targets_queued,
        hips_target,
        ankle_targets,
        solve_step,
        hips_gap_m,
        ankle_gap_m,
        estimate,
        on_moving_support,
    })
}

pub(super) fn drawn_arms(out: &mut Encoder, arms: &DrawnArms) {
    out.u64(arms.sequence);
    out.f32(arms.dtf);
    for joint in arms.joints.iter().flatten() {
        out.vec3(*joint);
    }
}

pub(super) fn read_drawn_arms(input: &mut Decoder) -> Result<DrawnArms, DecodeError> {
    let sequence = input.u64()?;
    let dtf = input.f32()?;
    let mut joints = [[Vec3::ZERO; 3]; 2];
    for joint in joints.iter_mut().flatten() {
        *joint = input.vec3()?;
    }
    Ok(DrawnArms {
        sequence,
        dtf,
        joints,
    })
}
