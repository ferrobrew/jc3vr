//! The encoding of the hands' grip acquisitions and gun releases.

use crate::{
    codec::{hand_code, read_hand},
    event::{
        GripAcquisition, GripCandidate, GripDrive, GripScan, GripScanEntry, GripStage, GunRelease,
        ReleaseController, ReleaseDrop,
    },
    event_codec::{
        WORLD_VERSION, bools, invalid, label, list, opt, opt_f32, opt_label, opt_u32, opt_u64,
        opt_vec3, read_bools, read_label, read_list, read_opt, read_opt_f32, read_opt_label,
        read_opt_u32, read_opt_u64, read_opt_vec3, read_world_motion, world_motion,
    },
    wire::{DecodeError, Decoder, Encoder},
};

pub(super) fn grip_acquisition(out: &mut Encoder, grip: &GripAcquisition) {
    out.u8(hand_code(grip.hand));
    out.u8(grip_stage_code(grip.stage));
    out.u64(grip.sequence);
    out.u64(grip.observation);
    out.u64(grip.episode);
    opt_u64(out, grip.request);
    bools(out, [grip.grip_down, grip.grip_pressed, grip.grip_released]);
    label(out, &grip.latch);
    opt_label(out, &grip.grab);
    opt(out, grip.chosen.as_ref(), grip_candidate);
    list(out, &grip.candidates, grip_candidate);
    out.u32(grip.candidates_omitted);
    opt(out, grip.scan.as_ref(), grip_scan);
    label(out, &grip.consumer);
    opt_label(out, &grip.target);
    opt_label(out, &grip.result);
    opt(out, grip.drive.as_ref(), |out, drive| {
        out.u64(drive.object);
        out.u32(drive.body);
        label(out, &drive.before);
        opt_label(out, &drive.commanded);
        opt_label(out, &drive.result);
        opt_label(out, &drive.report);
    });
    opt_vec3(out, grip.target_point);
}

pub(super) fn read_grip_acquisition(
    input: &mut Decoder,
    version: u16,
) -> Result<GripAcquisition, DecodeError> {
    let hand = read_hand(input, "the grip hand")?;
    let stage = read_grip_stage(input)?;
    let sequence = input.u64()?;
    let observation = input.u64()?;
    let episode = input.u64()?;
    let request = read_opt_u64(input, "the grip request flag")?;
    let [grip_down, grip_pressed, grip_released] = read_bools(input, "the grip edges")?;
    Ok(GripAcquisition {
        hand,
        stage,
        sequence,
        observation,
        episode,
        request,
        grip_down,
        grip_pressed,
        grip_released,
        latch: read_label(input, "the grip latch")?,
        grab: read_opt_label(input, "the grab volume")?,
        chosen: read_opt(input, "the chosen candidate flag", read_grip_candidate)?,
        candidates: read_list(input, "the candidate count", read_grip_candidate)?,
        candidates_omitted: input.u32()?,
        scan: read_opt(input, "the scan flag", read_grip_scan)?,
        consumer: read_label(input, "the input consumer")?,
        target: read_opt_label(input, "the request target")?,
        result: read_opt_label(input, "the request result")?,
        drive: read_opt(input, "the drive flag", |input| {
            Ok(GripDrive {
                object: input.u64()?,
                body: input.u32()?,
                before: read_label(input, "the body state")?,
                commanded: read_opt_label(input, "the commanded velocities")?,
                result: read_opt_label(input, "the drive result")?,
                report: read_opt_label(input, "the held report")?,
            })
        })?,
        target_point: if version >= WORLD_VERSION {
            read_opt_vec3(input, "the grip target point flag")?
        } else {
            None
        },
    })
}

fn grip_stage_code(stage: GripStage) -> u8 {
    match stage {
        GripStage::Input => 0,
        GripStage::Request => 1,
        GripStage::Drive => 2,
    }
}

fn read_grip_stage(input: &mut Decoder) -> Result<GripStage, DecodeError> {
    let offset = input.offset();
    let code = input.u8()?;
    GripStage::ALL
        .into_iter()
        .find(|stage| grip_stage_code(*stage) == code)
        .ok_or_else(|| invalid(offset, "the grip stage", code.into()))
}

fn grip_candidate(out: &mut Encoder, candidate: &GripCandidate) {
    out.u32(candidate.resolver_index);
    out.f32(candidate.distance_m);
    label(out, &candidate.tier);
    label(out, &candidate.volume);
    opt_label(out, &candidate.observed);
    opt_label(out, &candidate.lost);
}

fn read_grip_candidate(input: &mut Decoder) -> Result<GripCandidate, DecodeError> {
    Ok(GripCandidate {
        resolver_index: input.u32()?,
        distance_m: input.f32()?,
        tier: read_label(input, "the candidate tier")?,
        volume: read_label(input, "the candidate volume")?,
        observed: read_opt_label(input, "the observed reach")?,
        lost: read_opt_label(input, "the loss reason")?,
    })
}

fn grip_scan(out: &mut Encoder, scan: &GripScan) {
    list(out, &scan.entries, |out, entry| {
        label(out, &entry.branch);
        opt_u64(out, entry.object);
        opt_u32(out, entry.body);
        opt_label(out, &entry.door);
        opt_vec3(out, entry.point);
        opt_f32(out, entry.distance_m);
        opt_f32(out, entry.mass_kg);
        label(out, &entry.result);
    });
    out.u32(scan.omitted);
    bools(out, [scan.ray_ran, scan.handles_ran]);
    opt_label(out, &scan.ray_selected);
    opt_label(out, &scan.handle_selected);
    opt_label(out, &scan.selected);
}

fn read_grip_scan(input: &mut Decoder) -> Result<GripScan, DecodeError> {
    let entries = read_list(input, "the scan entry count", |input| {
        Ok(GripScanEntry {
            branch: read_label(input, "the scan branch")?,
            object: read_opt_u64(input, "the scan object flag")?,
            body: read_opt_u32(input, "the scan body flag")?,
            door: read_opt_label(input, "the scan door")?,
            point: read_opt_vec3(input, "the scan point flag")?,
            distance_m: read_opt_f32(input, "the scan distance flag")?,
            mass_kg: read_opt_f32(input, "the scan mass flag")?,
            result: read_label(input, "the scan result")?,
        })
    })?;
    let omitted = input.u32()?;
    let [ray_ran, handles_ran] = read_bools(input, "the scan flags")?;
    Ok(GripScan {
        entries,
        omitted,
        ray_ran,
        handles_ran,
        ray_selected: read_opt_label(input, "the ray selection")?,
        handle_selected: read_opt_label(input, "the handle selection")?,
        selected: read_opt_label(input, "the scan selection")?,
    })
}

pub(super) fn gun_release(out: &mut Encoder, release: &GunRelease) {
    out.u8(hand_code(release.hand));
    out.u64(release.attempt);
    opt_u64(out, release.weapon);
    label(out, &release.route);
    out.f32(release.max_speed_mps);
    opt_label(out, &release.refusal);
    bools(
        out,
        [
            release.before_disarm,
            release.disarm_returned,
            release.slot_clear_returned,
            release.reconcile_returned,
        ],
    );
    opt(out, release.controller.as_ref(), |out, controller| {
        out.u64(controller.frame_sequence);
        out.i64(controller.display_time_ns);
        out.u64(controller.publication_age_ns);
    });
    opt(out, release.drop.as_ref(), |out, drop| {
        out.u64(drop.weapon);
        opt_label(out, &drop.slot);
        label(out, &drop.sample_stage);
        label(out, &drop.sample_source);
        opt(out, drop.cached_motion.as_ref(), world_motion);
        opt_u32(out, drop.native_body);
        opt(out, drop.requested_motion.as_ref(), world_motion);
        label(out, &drop.release_source);
        opt_f32(out, drop.history_age_s);
        label(out, &drop.write);
        bools(out, [drop.on_drop_returned, drop.slot_clear_returned]);
    });
}

pub(super) fn read_gun_release(input: &mut Decoder) -> Result<GunRelease, DecodeError> {
    let hand = read_hand(input, "the release hand")?;
    let attempt = input.u64()?;
    let weapon = read_opt_u64(input, "the released weapon flag")?;
    let route = read_label(input, "the release route")?;
    let max_speed_mps = input.f32()?;
    let refusal = read_opt_label(input, "the release refusal")?;
    let [
        before_disarm,
        disarm_returned,
        slot_clear_returned,
        reconcile_returned,
    ] = read_bools(input, "the release stages")?;
    let controller = read_opt(input, "the release controller flag", |input| {
        Ok(ReleaseController {
            frame_sequence: input.u64()?,
            display_time_ns: input.i64()?,
            publication_age_ns: input.u64()?,
        })
    })?;
    let drop = read_opt(input, "the release drop flag", |input| {
        let weapon = input.u64()?;
        let slot = read_opt_label(input, "the weapon slot")?;
        let sample_stage = read_label(input, "the sample stage")?;
        let sample_source = read_label(input, "the sample source")?;
        let cached_motion = read_opt(input, "the cached motion flag", read_world_motion)?;
        let native_body = read_opt_u32(input, "the native body flag")?;
        let requested_motion = read_opt(input, "the requested motion flag", read_world_motion)?;
        let release_source = read_label(input, "the release source")?;
        let history_age_s = read_opt_f32(input, "the history age flag")?;
        let write = read_label(input, "the native write")?;
        let [on_drop_returned, slot_clear_returned] = read_bools(input, "the drop returns")?;
        Ok(ReleaseDrop {
            weapon,
            slot,
            sample_stage,
            sample_source,
            cached_motion,
            native_body,
            requested_motion,
            release_source,
            history_age_s,
            write,
            on_drop_returned,
            slot_clear_returned,
        })
    })?;
    Ok(GunRelease {
        hand,
        attempt,
        weapon,
        route,
        max_speed_mps,
        refusal,
        before_disarm,
        disarm_returned,
        slot_clear_returned,
        reconcile_returned,
        controller,
        drop,
    })
}
