//! The encoding of the controller state, the per-frame sample of the body-bound controllers: the
//! hands' IK, tiers, and late corrections, the aim, the roomscale, the root's tick, and the
//! character's motion, followed by the [`world`] groups a version 8 container appends and the firm
//! ragdoll and proxy support a version 9 container appends.

use crate::{
    event::{
        AimState, CharacterMotion, ControllerState, FirmRagdollState, GrappleAim, GroundHeight,
        HandAim, HandLate, HandTier, IkState, LateState, RoomscaleState, RootTick, TierState,
        WeaponAim,
    },
    event_codec::{
        MOMENTS_VERSION, TELEMETRY_VERSION, WORLD_VERSION, bools, label, opt, opt_f32, opt_hand,
        opt_label, opt_u32, opt_u64, opt_vec3, read_bools, read_label, read_opt, read_opt_f32,
        read_opt_hand, read_opt_label, read_opt_u32, read_opt_u64, read_opt_vec3, world,
    },
    wire::{DecodeError, Decoder, Encoder},
};

pub(super) fn controller_state(out: &mut Encoder, state: &ControllerState) {
    opt_u64(out, state.frame_sequence);
    opt_u64(out, state.publication_age_us);
    label(out, &state.scheme);
    label(out, &state.mode);
    opt_label(out, &state.traversal);
    opt_label(out, &state.held);
    opt_label(out, &state.input_error);
    for ik in &state.ik {
        ik_state(out, ik);
    }
    opt_label(out, &state.tiers.state);
    for tier in &state.tiers.hands {
        hand_tier(out, tier);
    }
    for late in &state.late.hands {
        hand_late(out, late);
    }
    out.u64(state.late.weapons_updated);
    out.u64(state.late.palettes_edited);
    aim_state(out, &state.aim);
    roomscale_state(out, &state.roomscale);
    opt(out, state.root.as_ref(), root_tick);
    opt(out, state.character.as_ref(), character_motion);
    opt(out, state.view.as_ref(), world::view_state);
    opt(out, state.grapple.as_ref(), world::grapple_state);
    opt(out, state.vehicle.as_ref(), world::vehicle_state);
    opt(out, state.frame.as_ref(), world::frame_state);
    opt(out, state.firm_ragdoll.as_ref(), firm_ragdoll);
    opt_label(out, &state.proxy_support);
}

pub(super) fn read_controller_state(
    input: &mut Decoder,
    version: u16,
) -> Result<ControllerState, DecodeError> {
    let frame_sequence = read_opt_u64(input, "the controller state's frame sequence flag")?;
    let publication_age_us = read_opt_u64(input, "the controller state's age flag")?;
    let scheme = read_label(input, "the scheme")?;
    let mode = read_label(input, "the mode")?;
    let traversal = read_opt_label(input, "the traversal")?;
    let held = read_opt_label(input, "the mode hold")?;
    let input_error = read_opt_label(input, "the input error")?;
    let ik = [read_ik_state(input)?, read_ik_state(input)?];
    let tier_state = read_opt_label(input, "the tier state")?;
    let tier_hands = [read_hand_tier(input)?, read_hand_tier(input)?];
    let late_hands = [read_hand_late(input)?, read_hand_late(input)?];
    let late = LateState {
        hands: late_hands,
        weapons_updated: input.u64()?,
        palettes_edited: input.u64()?,
    };
    let aim = read_aim_state(input)?;
    let roomscale = read_roomscale_state(input)?;
    let root = if version >= ROOT_TICK_VERSION {
        read_opt(input, "the root tick flag", read_root_tick)?
    } else {
        None
    };
    let character = if version >= MOMENTS_VERSION {
        read_opt(input, "the character motion flag", read_character_motion)?
    } else {
        None
    };
    let (view, grapple, vehicle, frame) = if version >= WORLD_VERSION {
        (
            read_opt(input, "the view flag", |input| {
                world::read_view_state(input, version)
            })?,
            read_opt(input, "the grapple flag", world::read_grapple_state)?,
            read_opt(input, "the vehicle flag", |input| {
                world::read_vehicle_state(input, version)
            })?,
            read_opt(input, "the frame state flag", world::read_frame_state)?,
        )
    } else {
        (None, None, None, None)
    };
    let (firm_ragdoll, proxy_support) = if version >= TELEMETRY_VERSION {
        (
            read_opt(input, "the firm ragdoll flag", read_firm_ragdoll)?,
            read_opt_label(input, "the proxy support")?,
        )
    } else {
        (None, None)
    };
    Ok(ControllerState {
        frame_sequence,
        publication_age_us,
        scheme,
        mode,
        traversal,
        held,
        input_error,
        ik,
        tiers: TierState {
            state: tier_state,
            hands: tier_hands,
        },
        late,
        aim,
        roomscale,
        root,
        character,
        view,
        grapple,
        vehicle,
        frame,
        firm_ragdoll,
        proxy_support,
    })
}

fn firm_ragdoll(out: &mut Encoder, state: &FirmRagdollState) {
    out.bool(state.active);
    opt_label(out, &state.spell);
    opt_u32(out, state.preset);
    out.f32(state.weight);
    out.f32(state.hips_offset_m);
    out.bool(state.tripped);
}

fn read_firm_ragdoll(input: &mut Decoder) -> Result<FirmRagdollState, DecodeError> {
    Ok(FirmRagdollState {
        active: input.bool("the firm ragdoll active flag")?,
        spell: read_opt_label(input, "the firm ragdoll spell")?,
        preset: read_opt_u32(input, "the firm ragdoll preset flag")?,
        weight: input.f32()?,
        hips_offset_m: input.f32()?,
        tripped: input.bool("the firm ragdoll tripped flag")?,
    })
}

fn character_motion(out: &mut Encoder, motion: &CharacterMotion) {
    out.vec3(motion.velocity_mps);
    opt(out, motion.height.as_ref(), |out, height| {
        out.f32(height.nearest_m);
        out.f32(height.ground_m);
    });
}

fn read_character_motion(input: &mut Decoder) -> Result<CharacterMotion, DecodeError> {
    Ok(CharacterMotion {
        velocity_mps: input.vec3()?,
        height: read_opt(input, "the ground height flag", |input| {
            Ok(GroundHeight {
                nearest_m: input.f32()?,
                ground_m: input.f32()?,
            })
        })?,
    })
}

/// The first version whose controller state carries the root's tick.
const ROOT_TICK_VERSION: u16 = 6;

fn root_tick(out: &mut Encoder, root: &RootTick) {
    out.u64(root.tick);
    out.f32(root.dt_s);
    out.vec3(root.position);
    out.vec3(root.moved_m);
    out.f32(root.unexplained_m);
    out.vec2(root.task_mps);
    out.vec2(root.stick_mps);
    out.vec2(root.palms_mps);
    out.vec2(root.chase_mps);
    out.vec3(root.wanted_mps);
    out.vec3(root.proxy_mps);
    out.vec3(root.surface_mps);
    label(out, &root.support);
    bools(
        out,
        [
            root.surface_dynamic,
            root.authored,
            root.capsule_owned,
            root.capsule_blocked,
        ],
    );
    opt_u32(out, root.ground_body);
    out.i32(root.proxy_state);
    out.i32(root.pending_proxy_state);
    out.i32(root.default_proxy_state);
    out.u64(root.jumps);
}

fn read_root_tick(input: &mut Decoder) -> Result<RootTick, DecodeError> {
    let tick = input.u64()?;
    let dt_s = input.f32()?;
    let position = input.vec3()?;
    let moved_m = input.vec3()?;
    let unexplained_m = input.f32()?;
    let task_mps = input.vec2()?;
    let stick_mps = input.vec2()?;
    let palms_mps = input.vec2()?;
    let chase_mps = input.vec2()?;
    let wanted_mps = input.vec3()?;
    let proxy_mps = input.vec3()?;
    let surface_mps = input.vec3()?;
    let support = read_label(input, "the root's support")?;
    let [surface_dynamic, authored, capsule_owned, capsule_blocked] =
        read_bools(input, "the root tick's flags")?;
    Ok(RootTick {
        tick,
        dt_s,
        position,
        moved_m,
        unexplained_m,
        task_mps,
        stick_mps,
        palms_mps,
        chase_mps,
        wanted_mps,
        proxy_mps,
        surface_mps,
        support,
        surface_dynamic,
        ground_body: read_opt_u32(input, "the root's ground body flag")?,
        proxy_state: input.i32()?,
        pending_proxy_state: input.i32()?,
        default_proxy_state: input.i32()?,
        authored,
        capsule_owned,
        capsule_blocked,
        jumps: input.u64()?,
    })
}

fn hand_tier(out: &mut Encoder, tier: &HandTier) {
    label(out, &tier.assigned);
    label(out, &tier.effective);
    out.f32(tier.controller_weight);
    out.f32(tier.anchor_weight);
}

fn read_hand_tier(input: &mut Decoder) -> Result<HandTier, DecodeError> {
    Ok(HandTier {
        assigned: read_label(input, "the assigned tier")?,
        effective: read_label(input, "the effective tier")?,
        controller_weight: input.f32()?,
        anchor_weight: input.f32()?,
    })
}

fn ik_state(out: &mut Encoder, ik: &IkState) {
    bools(
        out,
        [
            ik.queued,
            ik.secondary_wrist_off,
            ik.secondary_grip_off,
            ik.overrode_live_target,
        ],
    );
    opt_label(out, &ik.skip);
    out.f32(ik.weight);
    out.f32(ik.reach_distance_m);
    out.f32(ik.rotation_deg);
}

fn read_ik_state(input: &mut Decoder) -> Result<IkState, DecodeError> {
    let [
        queued,
        secondary_wrist_off,
        secondary_grip_off,
        overrode_live_target,
    ] = read_bools(input, "the IK flags")?;
    Ok(IkState {
        queued,
        skip: read_opt_label(input, "the IK skip")?,
        weight: input.f32()?,
        reach_distance_m: input.f32()?,
        rotation_deg: input.f32()?,
        secondary_wrist_off,
        secondary_grip_off,
        overrode_live_target,
    })
}

fn hand_late(out: &mut Encoder, late: &HandLate) {
    label(out, &late.reason);
    opt_f32(out, late.physical_displacement_m);
    opt_f32(out, late.relative_rotation_deg);
    opt_vec3(out, late.requested_wrist);
    opt_vec3(out, late.reference_wrist);
    opt_vec3(out, late.latest_wrist);
    opt_vec3(out, late.achieved_wrist_model);
}

fn read_hand_late(input: &mut Decoder) -> Result<HandLate, DecodeError> {
    Ok(HandLate {
        reason: read_label(input, "the late reason")?,
        physical_displacement_m: read_opt_f32(input, "the late displacement flag")?,
        relative_rotation_deg: read_opt_f32(input, "the late rotation flag")?,
        requested_wrist: read_opt_vec3(input, "the requested wrist flag")?,
        reference_wrist: read_opt_vec3(input, "the reference wrist flag")?,
        latest_wrist: read_opt_vec3(input, "the latest wrist flag")?,
        achieved_wrist_model: read_opt_vec3(input, "the achieved wrist flag")?,
    })
}

fn aim_state(out: &mut Encoder, aim: &AimState) {
    opt_label(out, &aim.idle);
    for hand in &aim.hands {
        opt(out, hand.as_ref(), |out, hand| {
            label(out, &hand.source);
            opt_u32(out, hand.gun_index);
            opt_f32(out, hand.hit_distance_m);
            out.bool(hand.hit_object);
            out.vec3(hand.target);
        });
    }
    opt(out, aim.grapple.as_ref(), |out, grapple| {
        bools(out, [grapple.hit, grapple.valid, grapple.tetherable]);
        out.vec3(grapple.point);
    });
    opt(out, aim.weapon.as_ref(), |out, weapon| {
        out.u32(weapon.name_hash);
        for hand in weapon.gun_hands {
            opt_hand(out, hand);
        }
        label(out, &weapon.sight_source);
        opt_vec3(out, weapon.sight_offset_m);
        out.vec2(weapon.sight_angles_deg);
    });
    opt_label(out, &aim.raycast_error);
}

fn read_aim_state(input: &mut Decoder) -> Result<AimState, DecodeError> {
    let idle = read_opt_label(input, "the aim idle reason")?;
    let mut hands = [None, None];
    for hand in &mut hands {
        *hand = read_opt(input, "the hand aim flag", |input| {
            Ok(HandAim {
                source: read_label(input, "the aim source")?,
                gun_index: read_opt_u32(input, "the aim gun flag")?,
                hit_distance_m: read_opt_f32(input, "the aim hit flag")?,
                hit_object: input.bool("the aim object flag")?,
                target: input.vec3()?,
            })
        })?;
    }
    let grapple = read_opt(input, "the grapple aim flag", |input| {
        let [hit, valid, tetherable] = read_bools(input, "the grapple aim flags")?;
        Ok(GrappleAim {
            hit,
            valid,
            tetherable,
            point: input.vec3()?,
        })
    })?;
    let weapon = read_opt(input, "the weapon aim flag", |input| {
        let name_hash = input.u32()?;
        let mut gun_hands = [None; 4];
        for hand in &mut gun_hands {
            *hand = read_opt_hand(input, "the gun hand")?;
        }
        Ok(WeaponAim {
            name_hash,
            gun_hands,
            sight_source: read_label(input, "the sight source")?,
            sight_offset_m: read_opt_vec3(input, "the sight offset flag")?,
            sight_angles_deg: input.vec2()?,
        })
    })?;
    Ok(AimState {
        idle,
        hands,
        grapple,
        weapon,
        raycast_error: read_opt_label(input, "the raycast error")?,
    })
}

fn roomscale_state(out: &mut Encoder, room: &RoomscaleState) {
    bools(out, [room.active, room.crouched, room.seated_crouch]);
    label(out, &room.posture);
    out.f32(room.eye_drop_m);
    opt_label(out, &room.root_owner);
    out.f32(room.gap_m);
    out.f32(room.residual_m);
    out.f32(room.pushback_m);
    out.vec3(room.cockpit_shift_m);
    out.vec2(room.chase_velocity_mps);
    out.vec2(room.task_velocity_mps);
    label(out, &room.seat);
    opt_label(out, &room.probe);
    out.f32(room.fade_level);
}

fn read_roomscale_state(input: &mut Decoder) -> Result<RoomscaleState, DecodeError> {
    let [active, crouched, seated_crouch] = read_bools(input, "the roomscale flags")?;
    Ok(RoomscaleState {
        active,
        posture: read_label(input, "the posture")?,
        eye_drop_m: input.f32()?,
        root_owner: read_opt_label(input, "the root owner")?,
        gap_m: input.f32()?,
        residual_m: input.f32()?,
        pushback_m: input.f32()?,
        cockpit_shift_m: input.vec3()?,
        chase_velocity_mps: input.vec2()?,
        task_velocity_mps: input.vec2()?,
        crouched,
        seated_crouch,
        seat: read_label(input, "the seat")?,
        probe: read_opt_label(input, "the probe")?,
        fade_level: input.f32()?,
    })
}
