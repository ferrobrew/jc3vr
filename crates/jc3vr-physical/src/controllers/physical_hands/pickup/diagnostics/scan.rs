//! The reach's scan for one hand on one tick: a fixed-size record of the branches the reach
//! evaluated, what each found, and the reach each branch and the whole scan selected.

use glam::Vec3;
use jc3gi::{
    physics::PhysicsGameObject,
    vehicle::vehicle::{DoorSlot, Vehicle},
};
use jc3vr_body::controllers::grab::world_reach::Reach;
use jc3vr_core::game_ptr::GamePtr;

use crate::controllers::physical_hands::{bodies::Unclassified, doors::acquisition::PanelRefusal};

pub(crate) const SCAN_CAPACITY: usize = 12;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Branch {
    Ray,
    Press,
    DoorPanel,
    DoorHandle,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ScanResult {
    Offered,
    StaticWorld,
    StandingOn,
    CharacterUnavailable,
    Unclassified(Unclassified),
    TooHeavy,
    PanelRefused(PanelRefusal),
    NoBox,
    NoHandle,
    OutOfReach,
    NoBody,
    Missed,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct ScanEntry {
    pub branch: Branch,
    pub object: Option<GamePtr<PhysicsGameObject>>,
    pub body: Option<u32>,
    pub door: Option<(GamePtr<Vehicle>, DoorSlot, u32)>,
    pub point: Option<Vec3>,
    pub distance: Option<f32>,
    pub mass_kg: Option<f32>,
    pub result: ScanResult,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Scan {
    pub entries: [Option<ScanEntry>; SCAN_CAPACITY],
    pub omitted: usize,
    pub ray_ran: bool,
    pub handles_ran: bool,
    pub ray_selected: Option<Reach>,
    pub handle_selected: Option<Reach>,
    pub selected: Option<Reach>,
}

impl Scan {
    pub(crate) const fn new() -> Self {
        Self {
            entries: [None; SCAN_CAPACITY],
            omitted: 0,
            ray_ran: false,
            handles_ran: false,
            ray_selected: None,
            handle_selected: None,
            selected: None,
        }
    }

    pub(crate) fn push(&mut self, entry: ScanEntry) {
        if let Some(slot) = self.entries.iter_mut().find(|entry| entry.is_none()) {
            *slot = Some(entry);
        } else {
            self.omitted = self.omitted.saturating_add(1);
        }
    }
}
