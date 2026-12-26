use super::*;
use crate::{controllers::loadout::Socket, test_support::ptr_at};

fn pending() -> Pending {
    Pending {
        records: vec![Record {
            tag_hash: 7,
            magazine: 5,
            socket: Socket::Shoulder(jc3vr_input::frame::Hand::Right),
            single: false,
        }],
        slot_pistol_single: None,
        at: Instant::now(),
        character: None,
    }
}

#[test]
fn due_plan_is_unchanged_until_table_ready_and_consumed_once() {
    clear();
    {
        let mut plan = PLAN.lock();
        plan.from_load = Some(pending());
        plan.due = true;
        assert!(plan.take_due(false, ptr_at(1)).is_none());
        assert!(plan.due);
        assert_eq!(plan.from_load.as_ref().unwrap().records.len(), 1);
        let chosen = plan.take_due(true, ptr_at(1)).unwrap();
        assert_eq!(chosen.records.len(), 1);
        assert!(plan.take_due(true, ptr_at(1)).is_none());
    }
    clear();
}

#[test]
fn reset_and_clear_invalidate_stale_pending_work_without_resurrection() {
    clear();
    PLAN.lock().from_load = Some(pending());
    PLAN.lock().due = true;
    let before = PLAN.lock().generation;
    on_pre_reset(Vec::new(), false, false, false);
    assert_ne!(PLAN.lock().generation, before);
    assert!(!PLAN.lock().due);
    assert!(PLAN.lock().take_due(true, ptr_at(1)).is_none());
    on_post_reset();
    clear();
    assert!(PLAN.lock().from_load.is_none());
    assert!(PLAN.lock().from_reset.is_none());
    assert!(PLAN.lock().take_due(true, ptr_at(1)).is_none());
    assert!(SPAWNED.is_empty());
    assert!(TWINS.is_empty());
}

fn aged(mut pending: Pending, age: std::time::Duration) -> Pending {
    pending.at = Instant::now()
        .checked_sub(age)
        .expect("the test's clock reaches back that far");
    pending
}

#[test]
fn a_load_within_a_load_screen_of_the_reset_is_its_record() {
    let reset = Pending {
        records: Vec::new(),
        character: Some(ptr_at(1)),
        ..pending()
    };
    let chosen = choose(Some(pending()), Some(reset), ptr_at(1));
    assert_eq!(chosen.origin, Origin::Load);
    assert_eq!(chosen.records.len(), 1);
}

#[test]
fn a_load_older_than_a_load_screen_leaves_the_reset_its_own_record() {
    // The session's first load, which no reset the mod sees follows, and the first death long
    // after it.
    let lifetime = INVENTORY.get().restore.reset_record();
    let boot_load = aged(
        Pending {
            records: Vec::new(),
            ..pending()
        },
        lifetime * 3,
    );
    let death = Pending {
        slot_pistol_single: Some(true),
        character: Some(ptr_at(1)),
        ..pending()
    };
    let chosen = choose(Some(boot_load), Some(death), ptr_at(1));
    assert_eq!(chosen.origin, Origin::Reset);
    assert_eq!(chosen.records.len(), 1);
    assert_eq!(chosen.slot_pistol_single, Some(true));
    // With no reset of its own, a stale load restores nothing.
    let stale = aged(pending(), lifetime * 3);
    let chosen = choose(Some(stale), None, ptr_at(1));
    assert_eq!(chosen.origin, Origin::Reset);
    assert!(chosen.records.is_empty());
}

fn record(single: bool) -> Record {
    Record {
        single,
        ..pending().records[0]
    }
}

#[test_case::test_case(true, true, &[], false => true; "a respawn of the only pistol carried")]
#[test_case::test_case(true, true, &[record(true)], false => false; "its twin is carried and comes back")]
#[test_case::test_case(true, true, &[record(false)], false => true; "another carried weapon is no twin")]
#[test_case::test_case(false, true, &[], false => false; "a load or a travel keeps what it has")]
#[test_case::test_case(true, false, &[], false => false; "the slot held the game's pair")]
#[test_case::test_case(true, true, &[], true => false; "a mission's hold respawns nothing carried")]
fn a_respawns_lone_pistol_gets_a_twin(
    respawn: bool,
    slot_single: bool,
    records: &[Record],
    stashed: bool,
) -> bool {
    lone_pistol(respawn, slot_single, records, stashed)
}
