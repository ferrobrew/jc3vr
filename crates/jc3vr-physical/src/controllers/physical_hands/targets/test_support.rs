use glam::Vec3;
use jc3gi::vehicle::vehicle::DoorSlot;
use jc3vr_body::controllers::grab::{
    GripTarget,
    world_reach::{DoorTarget, Reach, TargetKind},
};
use jc3vr_core::{game_ptr::GamePtr, published::Stamp};
use jc3vr_input::frame::Hand;

use crate::controllers::physical_hands::{
    contact::PointProbe,
    doors::pressure::Press,
    glass_stop::GlassStop,
    grasp::{AngularTracker, VelocityTracker},
    palm::PROBE_POINTS,
    pickup::{HeldReport, PickupState, Request},
    shove::Give,
    state::{State, stale_after},
    status::PhysicalHandsStatus,
    targets::{door_offer_current_in, provided_reach},
};

/// A palms' state of its own, apart from the live one, for testing the door offers the grip
/// targets make and their revalidation: each method reaches, claims, latches, holds, or ages the
/// state as the palms' tick would, and the offers are made and checked by the crate's own code.
pub struct DoorProvider {
    state: State,
    now: Stamp,
}

impl Default for DoorProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl DoorProvider {
    pub fn new() -> Self {
        let now = Stamp::now();
        Self {
            state: State {
                status: PhysicalHandsStatus::default(),
                probes: [[PointProbe::new(); PROBE_POINTS]; 2],
                glass: [GlassStop::new(); 2],
                pressed: [false; 2],
                last_sample: [None; 2],
                clamp: [Vec3::ZERO; 2],
                motion: [(VelocityTracker::new(), AngularTracker::new()); 2],
                gives: [Give::new(); 2],
                at: Some(now),
                epoch: 1,
                seated_vehicle: None,
                door_press: [Press::new(); 2],
                pickup: PickupState::new(),
                reach_notes: [Vec::new(), Vec::new()],
            },
            now,
        }
    }

    pub fn target(&mut self, hand: Hand, kind: TargetKind) -> GripTarget {
        let reach = Reach {
            object: GamePtr::new(0x1000 as *const _).unwrap(),
            body: 1,
            point: Vec3::ZERO,
            distance: 0.02,
            normal: Vec3::Y,
            kind,
        };
        self.state.status.hands[hand.index()].reach = Some(reach);
        provided_reach(hand, &reach, 1.0, &self.state, self.now)
    }

    pub fn door(&mut self, hand: Hand, latched: bool) -> GripTarget {
        self.target(
            hand,
            TargetKind::Door(DoorTarget {
                vehicle: GamePtr::new(0x2000 as *const _).unwrap(),
                vehicle_body: Some(1),
                part_index: 2,
                slot: DoorSlot::FRONT_LEFT,
                latched,
                outward: Vec3::X,
            }),
        )
    }

    pub fn current(&self, hand: Hand, target: GripTarget) -> bool {
        target
            .door_eligibility
            .is_some_and(|offer| door_offer_current_in(offer, hand, &self.state, self.now))
    }

    pub fn expire(&mut self) {
        self.now = self.now + stale_after().duration() + std::time::Duration::from_millis(1);
    }

    pub fn replace_source(&mut self) {
        self.state.epoch += 1;
    }

    pub fn replace_sample(&mut self) {
        self.state.at = Some(self.now + std::time::Duration::from_millis(1));
    }

    pub fn replace_door(&mut self, hand: Hand) {
        let reach = self.state.status.hands[hand.index()]
            .reach
            .as_mut()
            .unwrap();
        if let TargetKind::Door(door) = &mut reach.kind {
            door.part_index += 1;
        }
    }

    pub fn remove_reach(&mut self, hand: Hand) {
        self.state.status.hands[hand.index()].reach = None;
    }

    pub fn claim(&mut self, hand: Hand) {
        self.state.pickup.requests[hand.index()] = Some(Request::Release);
    }

    pub fn claim_same_door(&mut self, hand: Hand) {
        let reach = self.state.status.hands[hand.index()].reach.unwrap();
        self.state.pickup.requests[hand.other().index()] = Some(Request::Grab(reach));
    }

    pub fn latch(&mut self, hand: Hand) {
        self.state.status.hands[hand.index()].latched = true;
    }

    pub fn hold(&mut self, hand: Hand) {
        self.state.status.hands[hand.index()].held = Some(HeldReport {
            mass_kg: 1.0,
            liftable: true,
            shared: false,
            centre: Vec3::ZERO,
            anchor: Vec3::ZERO,
            target: Vec3::ZERO,
            lag_m: 0.0,
            load: 0.0,
            twist: 0.0,
            joined: true,
        });
    }
}
