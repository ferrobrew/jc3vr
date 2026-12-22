//! The log lines of the held view's spells: riding the body's pitch, and swinging and tilting with the
//! canopy. Each is logged once at its start and once at its end, with its length and its largest
//! values, rather than on every tick.

use crate::controllers::{
    body::procedural::authority::Case,
    locomotion::{
        ride::{BodyPitch, RideGroup},
        swing::BankPitch,
    },
    telemetry::report,
};

/// A spell of the view riding the body's pitch in one group, for the log: its start, with the
/// case and the body's pitch, and its end, with its length and the largest pitches it saw.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct RideSpell {
    group: Option<RideGroup>,
    seconds: f32,
    /// How long of it the lying share had any weight, seconds.
    lying_s: f32,
    /// The largest pitch the view rode, radians, by magnitude.
    peak_ride: f32,
    /// The largest body pitch it measured, radians, by magnitude.
    peak_body: f32,
    /// Whether the thrown body was at rest last tick.
    at_rest: bool,
    /// Whether the view settled onto the flight last tick.
    settling: bool,
}

/// One tick of the ride, for its spell.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct RideTick {
    pub(crate) group: Option<RideGroup>,
    /// The body's pitch, when it was measured.
    pub(crate) body: Option<BodyPitch>,
    /// The view's ridden pitch, radians.
    pub(crate) ride: f32,
    /// The weight of the lying share.
    pub(crate) lying: f32,
    /// Whether the thrown body has come to rest, and its speed, metres per second, when it was
    /// measured.
    pub(crate) at_rest: bool,
    pub(crate) speed_mps: Option<f32>,
    /// Whether the view settles onto the flight out of the boost wingsuit's recovery.
    pub(crate) settling: bool,
    pub(crate) dt: f32,
    /// Whether the view was cut to the root.
    pub(crate) cut: bool,
    pub(crate) case: Option<Case>,
}

impl RideSpell {
    pub(crate) const fn new() -> Self {
        Self {
            group: None,
            seconds: 0.0,
            lying_s: 0.0,
            peak_ride: 0.0,
            peak_body: 0.0,
            at_rest: false,
            settling: false,
        }
    }

    /// Fold in one tick of the ride, and log a spell's start and end.
    pub(crate) fn step(&mut self, tick: RideTick) {
        let RideTick {
            group,
            body,
            ride,
            lying,
            at_rest,
            speed_mps,
            settling,
            dt,
            cut,
            case,
        } = tick;
        if group != self.group {
            if let Some(ended) = self.group {
                let spell = *self;
                report(
                    "view",
                    None,
                    "the view's ride of the body's pitch ends",
                    || {
                        Some(format!(
                            "group={} seconds={:.2} lying_s={:.2} peak_ride_deg={:.1} \
                             peak_body_pitch_deg={:.1} ride_deg={:.1} cut={cut} case={}",
                            ended.label(),
                            spell.seconds,
                            spell.lying_s,
                            spell.peak_ride.to_degrees(),
                            spell.peak_body.to_degrees(),
                            ride.to_degrees(),
                            case.map_or("none", Case::label),
                        ))
                    },
                );
            }
            *self = Self {
                group,
                at_rest: self.at_rest,
                settling: self.settling,
                ..Self::new()
            };
            if let Some(started) = group {
                report("view", None, "the view rides the body's pitch", || {
                    Some(format!(
                        "group={} case={} body_pitch_deg={} ride_deg={:.1}",
                        started.label(),
                        case.map_or("none", Case::label),
                        body.map_or_else(
                            || "unmeasured".to_owned(),
                            |body| format!("{:.1}", body.pitch.to_degrees())
                        ),
                        ride.to_degrees(),
                    ))
                });
            }
        }
        let facts = || {
            Some(format!(
                "speed_mps={} body_pitch_deg={} ride_deg={:.1} case={}",
                speed_mps.map_or_else(|| "none".to_owned(), |speed| format!("{speed:.1}")),
                body.map_or_else(
                    || "unmeasured".to_owned(),
                    |body| format!("{:.1}", body.pitch.to_degrees())
                ),
                ride.to_degrees(),
                case.map_or("none", Case::label),
            ))
        };
        if at_rest != std::mem::replace(&mut self.at_rest, at_rest) && group.is_some() {
            let message = if at_rest {
                "the thrown body comes to rest"
            } else {
                "the body at rest is thrown again"
            };
            report("view", None, message, facts);
        }
        if settling && !std::mem::replace(&mut self.settling, settling) {
            report("view", None, "the view settles onto the flight", facts);
        }
        self.settling = settling;
        if self.group.is_some() {
            let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
            self.seconds += dt;
            if lying > 0.0 {
                self.lying_s += dt;
            }
            if ride.abs() > self.peak_ride.abs() {
                self.peak_ride = ride;
            }
            if let Some(body) = body.filter(|body| body.pitch.abs() > self.peak_body.abs()) {
                self.peak_body = body.pitch;
            }
        }
    }
}

/// A spell of the view swinging with the canopy, for the log: its start, with the case and the
/// root's tilt, and its end, with its length, the largest tilt, and the furthest the held head
/// stood from straight above the root.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct SwingSpell {
    active: bool,
    seconds: f32,
    /// The largest tilt of the root, radians.
    peak_tilt: f32,
    /// The furthest the held head stood from straight above the root, metres.
    peak_offset_m: f32,
}

/// One tick of the canopy's swing, for its spell.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct SwingTick {
    /// Whether the view swings with the canopy, or its swing is still going.
    pub(crate) active: bool,
    /// The swing's weight.
    pub(crate) swing: f32,
    /// The root's tilt from upright, radians.
    pub(crate) tilt: f32,
    /// How far the held head stands from straight above the root, metres.
    pub(crate) offset_m: f32,
    /// Whether a change of the swing eases rather than happening at once.
    pub(crate) eased: bool,
    pub(crate) dt: f32,
    pub(crate) case: Option<Case>,
}

impl SwingSpell {
    pub(crate) const fn new() -> Self {
        Self {
            active: false,
            seconds: 0.0,
            peak_tilt: 0.0,
            peak_offset_m: 0.0,
        }
    }

    /// Fold in one tick of the swing, and log a spell's start and end.
    pub(crate) fn step(&mut self, tick: SwingTick) {
        let SwingTick {
            active,
            swing,
            tilt,
            offset_m,
            eased,
            dt,
            case,
        } = tick;
        if active != self.active {
            if active {
                *self = Self::new();
                report("view", None, "the view swings with the canopy", || {
                    Some(format!(
                        "case={} tilt_deg={:.1} swing={swing:.2} eased={eased}",
                        case.map_or("none", Case::label),
                        tilt.to_degrees(),
                    ))
                });
            } else {
                let spell = *self;
                report(
                    "view",
                    None,
                    "the view's swing with the canopy ends",
                    || {
                        Some(format!(
                            "seconds={:.2} peak_tilt_deg={:.1} peak_offset_m={:.2} tilt_deg={:.1} \
                         eased={eased} case={}",
                            spell.seconds,
                            spell.peak_tilt.to_degrees(),
                            spell.peak_offset_m,
                            tilt.to_degrees(),
                            case.map_or("none", Case::label),
                        ))
                    },
                );
            }
            self.active = active;
        }
        if self.active {
            self.seconds += if dt.is_finite() { dt.max(0.0) } else { 0.0 };
            if tilt.is_finite() && tilt > self.peak_tilt {
                self.peak_tilt = tilt;
            }
            if offset_m.is_finite() && offset_m > self.peak_offset_m {
                self.peak_offset_m = offset_m;
            }
        }
    }
}

/// A spell of the view's frame tilting with the canopy, for the log: its start, with the case and
/// the bank and pitch it takes, and its end, with its length, the largest bank and pitch, and the
/// fastest the frame turned.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct TiltSpell {
    active: bool,
    seconds: f32,
    /// The largest bank and pitch, radians, each by magnitude.
    peak: BankPitch,
    /// The fastest the frame's tilt turned, radians per second.
    peak_rate: f32,
}

/// One tick of the view's tilt with the canopy, for its spell.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct TiltTick {
    /// Whether the view tilts with the canopy, or its tilt is still going.
    pub(crate) active: bool,
    /// The tilt's weight.
    pub(crate) weight: f32,
    /// The bank and pitch the frame takes.
    pub(crate) tilt: BankPitch,
    /// How fast the frame's tilt turned this tick, radians per second.
    pub(crate) rate: f32,
    /// Whether a change of the tilt eases rather than happening at once.
    pub(crate) eased: bool,
    pub(crate) dt: f32,
    pub(crate) case: Option<Case>,
}

impl TiltSpell {
    pub(crate) const fn new() -> Self {
        Self {
            active: false,
            seconds: 0.0,
            peak: BankPitch {
                bank: 0.0,
                pitch: 0.0,
            },
            peak_rate: 0.0,
        }
    }

    /// Fold in one tick of the tilt, and log a spell's start and end.
    pub(crate) fn step(&mut self, tick: TiltTick) {
        let TiltTick {
            active,
            weight,
            tilt,
            rate,
            eased,
            dt,
            case,
        } = tick;
        if active != self.active {
            if active {
                *self = Self::new();
                report("view", None, "the view tilts with the canopy", || {
                    Some(format!(
                        "case={} bank_deg={:.1} pitch_deg={:.1} tilt={weight:.2} eased={eased}",
                        case.map_or("none", Case::label),
                        tilt.bank.to_degrees(),
                        tilt.pitch.to_degrees(),
                    ))
                });
            } else {
                let spell = *self;
                report("view", None, "the view's tilt with the canopy ends", || {
                    Some(format!(
                        "seconds={:.2} peak_bank_deg={:.1} peak_pitch_deg={:.1} \
                         peak_rate_deg_s={:.0} eased={eased} case={}",
                        spell.seconds,
                        spell.peak.bank.to_degrees(),
                        spell.peak.pitch.to_degrees(),
                        spell.peak_rate.to_degrees(),
                        case.map_or("none", Case::label),
                    ))
                });
            }
            self.active = active;
        }
        if self.active {
            self.seconds += if dt.is_finite() { dt.max(0.0) } else { 0.0 };
            if tilt.bank.abs() > self.peak.bank.abs() {
                self.peak.bank = tilt.bank;
            }
            if tilt.pitch.abs() > self.peak.pitch.abs() {
                self.peak.pitch = tilt.pitch;
            }
            if rate.is_finite() && rate > self.peak_rate {
                self.peak_rate = rate;
            }
        }
    }
}
