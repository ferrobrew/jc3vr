//! The evaluation as Markdown, and its replayed frames as CSV.

use std::{io::Write, path::Path};

use body_rig::stick_gait::{Band, GaitTuning, Handover};

use crate::gait_eval::{
    GaitEval,
    measure::{Bucket, Continuity, Measures, SpeedClass, Zone, quantile, share_below},
};

/// Write the evaluation as Markdown.
pub fn write_markdown(
    eval: &GaitEval,
    recording: &Path,
    out: &mut impl Write,
) -> std::io::Result<()> {
    let tuning = &eval.options.tuning;
    writeln!(out, "# The stick gait against the forward clip\n")?;
    writeln!(
        out,
        "Recording `{}`: {} stick windows, replayed from {:.2} s before each to {:.2} s after. \
         \"Today\" is the forward clip as drawn (the recorded `LeftFoot` and `RightFoot`); \
         \"proposed\" is the stick gait's ankles over the same root, the stepper's held to the leg's \
         length from the drawn hip (`gait_eval::reach`): the foot the leg can place, not the target \
         the gait asks for. Nothing here was drawn by the game: HumanIK's own residual within the \
         leg's reach is not modelled. Ratios are a foot's speed \
         over the ground against the root's. The synthetic cases use the clip model \
         (`gait_eval::clip`) for today's feet. As in the game, where the IK body takes the \
         standing body after a stop, the stepper keeps the feet it holds through a stop rather \
         than handing them back to the stop clip.\n",
        recording.display(),
        eval.replays.len(),
        eval.options.lead_s,
        eval.options.tail_s,
    )?;
    match &eval.options.cap {
        Some(cap) => writeln!(
            out,
            "The backward cap holds the travel, as the shipped game's speed target does: to {:.2} \
             m/s past {:.0} degrees from the head's heading, eased in from {:.0} degrees. The \
             take's root and drawn feet are moved along as the held speed would have moved them, \
             so today's feet are the forward clip's at the held speed.\n",
            cap.speed_mps, cap.full_deg, cap.from_deg,
        )?,
        None => writeln!(out, "No backward cap: the travel is the take's own.\n")?,
    }
    writeln!(out, "## The take\n")?;
    write_buckets(&eval.take, tuning, out)?;
    writeln!(out, "### Continuity\n")?;
    write_continuity(&eval.take.continuity, out)?;
    writeln!(out, "### Windows\n")?;
    write_windows(eval, out)?;
    writeln!(out, "## Synthetic travel\n")?;
    write_cases(eval, out)?;
    writeln!(out, "### Sweeps\n")?;
    write_sweeps(eval, tuning, out)?;
    Ok(())
}

/// Write every replayed frame as CSV.
pub fn write_samples(eval: &GaitEval, out: &mut impl Write) -> std::io::Result<()> {
    writeln!(
        out,
        "window,time_s,zone,speed_mps,travel_deg,band,clip_turn_deg,twist_deg,neck_deg,holder,\
         stepper_feet,today_lx,today_lz,today_rx,today_rz,today_ly,today_ry,lx,lz,rx,rz,ly,ry,\
         root_x,root_z,facing_deg,head_deg,handover,phase,lead,planted_l,planted_r,landed_l,\
         landed_r,off_l,off_r,drop_m,hip_y"
    )?;
    for (index, replay) in eval.replays.iter().enumerate() {
        for row in &replay.rows {
            let o = &row.output;
            let (t, p) = (row.today, o.ankles);
            let handover = o.handover.map_or("", |handover| match handover {
                Handover::Engaged => "engaged",
                Handover::Released => "released",
            });
            let stepper = match &o.stepper {
                Some(step) => {
                    let landed = |i: usize| step.landed[i].map_or("", |l| l.cause.label());
                    format!(
                        "{:.3},{},{},{},{},{}",
                        step.phase,
                        step.lead.label(),
                        u8::from(step.planted[0]),
                        u8::from(step.planted[1]),
                        landed(0),
                        landed(1),
                    )
                }
                None => ",,,,,".to_owned(),
            };
            writeln!(
                out,
                "{index},{:.4},{},{:.3},{:.1},{},{:.1},{:.1},{:.1},{},{},{:.3},{:.3},{:.3},{:.3},\
                 {:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.1},{:.1},{handover},\
                 {stepper},{:.3},{:.3},{:.3},{:.3}",
                row.time_s,
                row.zone.label(),
                o.speed,
                o.travel.to_degrees(),
                o.band.label(),
                o.clip_turn.to_degrees(),
                o.twist.total.to_degrees(),
                o.twist.neck.to_degrees(),
                o.holder().label(),
                stepper_feet(o.stepper_feet),
                t[0].x,
                t[0].z,
                t[1].x,
                t[1].z,
                t[0].y - row.root.y,
                t[1].y - row.root.y,
                p[0].x,
                p[0].z,
                p[1].x,
                p[1].z,
                p[0].y - row.root.y,
                p[1].y - row.root.y,
                row.root.x,
                row.root.z,
                row.facing.to_degrees(),
                row.head.to_degrees(),
                p[0].distance(row.reached[0]),
                p[1].distance(row.reached[1]),
                o.pelvis_drop_m,
                (row.hips[0].y + row.hips[1].y) * 0.5 - row.root.y,
            )?;
        }
    }
    Ok(())
}

fn write_buckets(
    measures: &Measures,
    tuning: &GaitTuning,
    out: &mut impl Write,
) -> std::io::Result<()> {
    let rows: Vec<(String, &Bucket)> = Band::ALL
        .iter()
        .enumerate()
        .flat_map(|(b, band)| {
            SpeedClass::ALL.iter().map(move |speed| {
                (
                    format!("{} | {}", band.label(), speed.label(tuning)),
                    &measures.buckets[b][speed.index()],
                )
            })
        })
        .filter(|(_, bucket)| bucket.seconds > 0.0)
        .collect();
    let overall = measures.overall();

    writeln!(out, "### The feet's slide\n")?;
    writeln!(
        out,
        "The slower foot's speed over the ground against the root's, median and 90th percentile, \
         today and proposed; the lower foot's median (the round-2 research's measure); and, where \
         the stepper holds the feet, a planted foot's 95th- and 99th-percentile speed as the leg \
         places it.\n"
    )?;
    writeln!(
        out,
        "| Band | Speed | Seconds | Slower today | Slower proposed | Lower today | Lower proposed | Planted p95 / p99 (stepper) |"
    )?;
    writeln!(out, "|---|---|---|---|---|---|---|---|")?;
    let slide = |label: &str, bucket: &Bucket, out: &mut dyn Write| {
        writeln!(
            out,
            "| {label} | {:.1} | {} / {} | {} / {} | {} | {} | {} / {} m/s |",
            bucket.seconds,
            num(quantile(&bucket.slower_today, 0.5), 2),
            num(quantile(&bucket.slower_today, 0.9), 2),
            num(quantile(&bucket.slower_proposed, 0.5), 2),
            num(quantile(&bucket.slower_proposed, 0.9), 2),
            num(quantile(&bucket.lower_today, 0.5), 2),
            num(quantile(&bucket.lower_proposed, 0.5), 2),
            num(quantile(&bucket.planted_mps, 0.95), 2),
            num(quantile(&bucket.planted_mps, 0.99), 2),
        )
    };
    for (label, bucket) in &rows {
        slide(label, bucket, out)?;
    }
    slide("all | all", &overall, out)?;

    writeln!(out, "\n### The legs' reach\n")?;
    writeln!(
        out,
        "Where the stepper holds both feet: today's hips' height over the root (median); how far the \
         gait lowers the pelvis for its feet (median, 95th percentile, most); how far a planted \
         target stands from the root across the ground (median, 95th percentile, most); the share \
         of planted frames whose target the leg does not reach by more than {:.0} cm; how far the \
         foot stands off its target (median, 95th percentile, most); and a planted target's own \
         99th-percentile speed.\n",
        MISS_M * 100.0
    )?;
    writeln!(
        out,
        "| Band | Speed | Hips | Drop | Target from the root | Out of reach | Off the target | \
         Target's speed |"
    )?;
    writeln!(out, "|---|---|---|---|---|---|---|---|")?;
    let reach = |label: &str, bucket: &Bucket, out: &mut dyn Write| {
        writeln!(
            out,
            "| {label} | {} m | {} / {} / {} m | {} / {} / {} m | {} | {} / {} / {} m | {} m/s |",
            num(quantile(&bucket.hip_m, 0.5), 3),
            num(quantile(&bucket.drop_m, 0.5), 3),
            num(quantile(&bucket.drop_m, 0.95), 3),
            num(quantile(&bucket.drop_m, 1.0), 3),
            num(quantile(&bucket.from_root_m, 0.5), 2),
            num(quantile(&bucket.from_root_m, 0.95), 2),
            num(quantile(&bucket.from_root_m, 1.0), 2),
            pct(share_below(&bucket.gap_m, MISS_M).map(|within| 1.0 - within)),
            num(quantile(&bucket.gap_m, 0.5), 3),
            num(quantile(&bucket.gap_m, 0.95), 3),
            num(quantile(&bucket.gap_m, 1.0), 3),
            num(quantile(&bucket.planted_target_mps, 0.99), 3),
        )
    };
    for (label, bucket) in &rows {
        reach(label, bucket, out)?;
    }
    reach("all | all", &overall, out)?;

    writeln!(out, "\n### The feet's spread across the legs\n")?;
    writeln!(
        out,
        "Right minus left across the legs (today: Rico's facing; proposed: the gait's legs), \
         metres: the least and the 1st percentile, and the share of frames under 0.10 m and under \
         zero (crossed).\n"
    )?;
    writeln!(
        out,
        "| Band | Speed | Least today | 1st pct today | < 0.10 / < 0 today | Least proposed | 1st pct proposed | < 0.10 / < 0 proposed |"
    )?;
    writeln!(out, "|---|---|---|---|---|---|---|---|")?;
    let spread = |label: &str, bucket: &Bucket, out: &mut dyn Write| {
        writeln!(
            out,
            "| {label} | {} | {} | {} / {} | {} | {} | {} / {} |",
            num(quantile(&bucket.spread_today, 0.0), 3),
            num(quantile(&bucket.spread_today, 0.01), 3),
            pct(share_below(&bucket.spread_today, 0.10)),
            pct(share_below(&bucket.spread_today, 0.0)),
            num(quantile(&bucket.spread_proposed, 0.0), 3),
            num(quantile(&bucket.spread_proposed, 0.01), 3),
            pct(share_below(&bucket.spread_proposed, 0.10)),
            pct(share_below(&bucket.spread_proposed, 0.0)),
        )
    };
    for (label, bucket) in &rows {
        spread(label, bucket, out)?;
    }
    spread("all | all", &overall, out)?;

    writeln!(out, "\n### The twist the torso and neck absorb\n")?;
    writeln!(
        out,
        "The turn from the proposed legs to the head, degrees (median, 95th percentile, most); \
         the neck's share past the chest's {:.0} degrees (95th percentile, most); and the share of \
         time the neck turns past its {:.0} degrees.\n",
        tuning.torso_limit_deg, tuning.neck_limit_deg
    )?;
    writeln!(
        out,
        "| Band | Speed | Twist p50 / p95 / most | Neck p95 / most | Neck strained |"
    )?;
    writeln!(out, "|---|---|---|---|---|")?;
    let twist = |label: &str, bucket: &Bucket, out: &mut dyn Write| {
        writeln!(
            out,
            "| {label} | {} / {} / {} | {} / {} | {} |",
            num(quantile(&bucket.twist_deg, 0.5), 0),
            num(quantile(&bucket.twist_deg, 0.95), 0),
            num(quantile(&bucket.twist_deg, 1.0), 0),
            num(quantile(&bucket.neck_deg, 0.95), 0),
            num(quantile(&bucket.neck_deg, 1.0), 0),
            pct((bucket.seconds > 0.0).then(|| (bucket.strained_s / bucket.seconds) as f32)),
        )
    };
    for (label, bucket) in &rows {
        twist(label, bucket, out)?;
    }
    twist("all | all", &overall, out)?;

    writeln!(out, "\n### Who holds the feet, and the stepper's stride\n")?;
    writeln!(
        out,
        "The share of time the clip, the stepper, and a hand-over hold the feet; while the stepper \
         holds them fully, its steps a second, its median step length, and the steps the leash \
         forced.\n"
    )?;
    writeln!(
        out,
        "| Band | Speed | Clip / stepper / hand-over | Steps a second | Step length | Leashed |"
    )?;
    writeln!(out, "|---|---|---|---|---|---|")?;
    let holder = |label: &str, bucket: &Bucket, out: &mut dyn Write| {
        let total: f64 = bucket.held_s.iter().sum();
        let share = |i: usize| pct((total > 0.0).then(|| (bucket.held_s[i] / total) as f32));
        writeln!(
            out,
            "| {label} | {} / {} / {} | {} | {} m | {} |",
            share(0),
            share(1),
            share(2),
            num(
                (bucket.held_s[1] > 0.0)
                    .then(|| (bucket.landings as f64 / bucket.held_s[1]) as f32),
                2
            ),
            num(quantile(&bucket.step_m, 0.5), 2),
            bucket.leashed,
        )
    };
    for (label, bucket) in &rows {
        holder(label, bucket, out)?;
    }
    holder("all | all", &overall, out)?;
    writeln!(out)
}

fn write_continuity(continuity: &Continuity, out: &mut impl Write) -> std::io::Result<()> {
    writeln!(
        out,
        "The faster foot's speed over the ground, metres per second, 99th percentile and most, \
         today and proposed, by where the frame lies. {} engagements, {} releases, and {} band \
         crossings. The gait turns the legs from the facing at most {} degrees a second (99th \
         percentile {}); with the facing's own turn, the legs turn at most {} degrees a second in \
         the world (99th percentile {}).\n",
        continuity.engaged,
        continuity.released,
        continuity.edges,
        num(quantile(&continuity.turn_deg_s, 1.0), 0),
        num(quantile(&continuity.turn_deg_s, 0.99), 0),
        num(quantile(&continuity.legs_deg_s, 1.0), 0),
        num(quantile(&continuity.legs_deg_s, 0.99), 0),
    )?;
    writeln!(
        out,
        "Where a foot passes between the clip and the stepper ({} times), the drawn ankle moves \
         a median {} m that frame (90th percentile {}, most {}), against the turned clip's own \
         median {} m (90th percentile {}, most {}).\n",
        continuity.switch_jump_m.len(),
        num(quantile(&continuity.switch_jump_m, 0.5), 3),
        num(quantile(&continuity.switch_jump_m, 0.9), 3),
        num(quantile(&continuity.switch_jump_m, 1.0), 3),
        num(quantile(&continuity.switch_clip_m, 0.5), 3),
        num(quantile(&continuity.switch_clip_m, 0.9), 3),
        num(quantile(&continuity.switch_clip_m, 1.0), 3),
    )?;
    writeln!(
        out,
        "| Zone | Frames | Today p99 / most | Proposed p99 / most |"
    )?;
    writeln!(out, "|---|---|---|---|")?;
    for (label, zone) in [
        ("steady", &continuity.steady),
        ("start", &continuity.start),
        ("stop", &continuity.stop),
        ("hand-over", &continuity.handover),
        ("band edge", &continuity.edge),
    ] {
        writeln!(
            out,
            "| {label} | {} | {} / {} | {} / {} |",
            zone[1].len(),
            num(quantile(&zone[0], 0.99), 2),
            num(quantile(&zone[0], 1.0), 2),
            num(quantile(&zone[1], 0.99), 2),
            num(quantile(&zone[1], 1.0), 2),
        )?;
    }
    writeln!(out)
}

fn write_windows(eval: &GaitEval, out: &mut impl Write) -> std::io::Result<()> {
    writeln!(
        out,
        "| t | Seconds | Mean travel off the facing | Mean speed | Stepper share | Engaged |"
    )?;
    writeln!(out, "|---|---|---|---|---|---|")?;
    for replay in &eval.replays {
        let inside: Vec<_> = replay
            .rows
            .iter()
            .filter(|row| row.zone == Zone::Window)
            .collect();
        let Some((first, last)) = inside.first().zip(inside.last()) else {
            continue;
        };
        let count = inside.len() as f32;
        let (sin, cos) = inside.iter().fold((0.0f32, 0.0f32), |(s, c), row| {
            (s + row.output.travel.sin(), c + row.output.travel.cos())
        });
        let speed = inside.iter().map(|row| row.output.speed).sum::<f32>() / count;
        let stepper = inside
            .iter()
            .filter(|row| row.output.stepper_feet.contains(&true))
            .count() as f32
            / count;
        let engaged = replay
            .rows
            .iter()
            .filter(|row| row.output.handover == Some(Handover::Engaged))
            .count();
        writeln!(
            out,
            "| {:.2} to {:.2} | {:.1} | {:.0}° | {:.2} m/s | {} | {} |",
            first.time_s,
            last.time_s,
            last.time_s - first.time_s,
            sin.atan2(cos).to_degrees(),
            speed,
            pct(Some(stepper)),
            engaged,
        )?;
    }
    writeln!(out)
}

fn write_cases(eval: &GaitEval, out: &mut impl Write) -> std::io::Result<()> {
    writeln!(
        out,
        "Each case stands, ramps up over 0.4 s, cruises for 4 s, ramps down, and stands; the \
         measures cover the cruise after its first half-second. Lower and slower foot: median \
         ratio, today and proposed. Off: how far a planted foot stands off its target as the leg \
         places it, 95th percentile. Drop: the most the gait lowers the pelvis. Spread: the least across the legs, proposed. Twist and neck: the most, \
         degrees. Stepper: its share of the cruise, steps a second, and median step length. Start \
         and stop: the faster foot's most speed, proposed, metres per second.\n"
    )?;
    writeln!(
        out,
        "| Travel | Speed | Lower today | Lower proposed | Slower today | Slower proposed | Least spread | Twist / neck | Stepper | Steps/s | Step | Off | Drop | Start / stop |"
    )?;
    writeln!(
        out,
        "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"
    )?;
    for case in &eval.cases {
        let all = case.measures.overall();
        let total: f64 = all.held_s.iter().sum();
        let continuity = &case.measures.continuity;
        let most = |zone: &[Vec<f32>; 2]| quantile(&zone[1], 1.0);
        writeln!(
            out,
            "| {:.0}° | {:.1} m/s | {} | {} | {} | {} | {} | {} / {} | {} | {} | {} | {} | {} | {} / {} |",
            case.travel_deg,
            case.speed,
            num(quantile(&all.lower_today, 0.5), 2),
            num(quantile(&all.lower_proposed, 0.5), 2),
            num(quantile(&all.slower_today, 0.5), 2),
            num(quantile(&all.slower_proposed, 0.5), 2),
            num(quantile(&all.spread_proposed, 0.0), 2),
            num(quantile(&all.twist_deg, 1.0), 0),
            num(quantile(&all.neck_deg, 1.0), 0),
            pct((total > 0.0).then(|| ((all.held_s[1] + all.held_s[2]) / total) as f32)),
            num(
                (all.held_s[1] > 0.0).then(|| (all.landings as f64 / all.held_s[1]) as f32),
                2
            ),
            num(quantile(&all.step_m, 0.5), 2),
            num(quantile(&all.gap_m, 0.95), 3),
            num(quantile(&all.drop_m, 1.0), 3),
            num(
                larger(most(&continuity.start), most(&continuity.handover)),
                2
            ),
            num(most(&continuity.stop), 2),
        )?;
    }
    writeln!(out)
}

fn write_sweeps(eval: &GaitEval, tuning: &GaitTuning, out: &mut impl Write) -> std::io::Result<()> {
    writeln!(
        out,
        "The travel swept once round the facing over 16 s at a steady speed: the faster foot's \
         speed (99th percentile and most, today and proposed, metres per second), the legs' \
         fastest turn, the most twist and neck turn, and the share of time the neck turns past \
         its {:.0} degrees.\n",
        tuning.neck_limit_deg
    )?;
    writeln!(
        out,
        "| Speed | Today p99 / most | Proposed p99 / most | Gait's fastest turn | Twist / neck most | Neck strained |"
    )?;
    writeln!(out, "|---|---|---|---|---|---|")?;
    for sweep in &eval.sweeps {
        let continuity = &sweep.measures.continuity;
        let all = sweep.measures.overall();
        let feet = |i: usize| {
            let values: Vec<f32> = [
                &continuity.steady[i],
                &continuity.handover[i],
                &continuity.edge[i],
            ]
            .into_iter()
            .flatten()
            .copied()
            .collect();
            (quantile(&values, 0.99), quantile(&values, 1.0))
        };
        let (today, proposed) = (feet(0), feet(1));
        writeln!(
            out,
            "| {:.1} m/s | {} / {} | {} / {} | {} °/s | {} / {} | {} |",
            sweep.speed,
            num(today.0, 2),
            num(today.1, 2),
            num(proposed.0, 2),
            num(proposed.1, 2),
            num(quantile(&continuity.turn_deg_s, 1.0), 0),
            num(quantile(&all.twist_deg, 1.0), 0),
            num(quantile(&all.neck_deg, 1.0), 0),
            pct((all.seconds > 0.0).then(|| (all.strained_s / all.seconds) as f32)),
        )?;
    }
    writeln!(out)
}

/// A planted foot further than this from its target, as the leg places it, is out of reach, metres.
const MISS_M: f32 = 0.01;

/// Which feet the stepper holds: `l`, `r`, `lr`, or `-`.
fn stepper_feet(feet: [bool; 2]) -> &'static str {
    match feet {
        [false, false] => "-",
        [true, false] => "l",
        [false, true] => "r",
        [true, true] => "lr",
    }
}

fn larger(a: Option<f32>, b: Option<f32>) -> Option<f32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

fn num(value: Option<f32>, decimals: usize) -> String {
    value.map_or_else(|| "–".to_owned(), |v| format!("{v:.decimals$}"))
}

fn pct(value: Option<f32>) -> String {
    value.map_or_else(|| "–".to_owned(), |v| format!("{:.0}%", v * 100.0))
}
