use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::Hand;

use super::*;
use crate::{controllers::weapons::reload::loose::Loose, test_support::ptr_at};

fn request(generation: u64) -> DetachRequest {
    DetachRequest {
        id: MagazineId {
            weapon: ptr_at(1),
            gun: 0,
            holder: Hand::Right,
        },
        generation,
        expected: Identity::test(),
        kind: DetachKind::Pull,
    }
}

fn mailbox() -> Mailbox {
    Mailbox {
        installed: true,
        accepting: true,
        ..Mailbox::new()
    }
}

fn retained() -> DetachOutcome {
    DetachOutcome::Retained(Loose::test(
        GamePtr::new(0x10 as *const _).unwrap(),
        2,
        GamePtr::new(0x30 as *const _).unwrap(),
        4,
        17,
    ))
}

#[test]
fn a_new_mailbox_stays_closed_through_lifecycle_preflight() {
    let mut queue = Mailbox::<()>::new();
    let r = request(1);
    assert!(!queue.can_submit(r));
    assert!(!queue.submit(r));
    assert_eq!(queue.begin(), None);
    assert_eq!(queue.poll(r), None);
    assert!(queue.stop_and_drain());
    assert!(queue.stop_and_drain());
    assert!(!queue.installed);
    assert!(!queue.accepting);
    assert!(!queue.submit(r));
}

#[test]
fn draining_an_installed_callback_closes_admission_without_claiming_hook_removal() {
    let mut queue = mailbox();
    assert!(queue.stop_and_drain());
    assert!(queue.installed);
    assert!(!queue.accepting);
    assert!(queue.stop_and_drain());
    assert!(!queue.submit(request(1)));
}

#[test]
fn draining_executing_work_keeps_the_slot_until_its_completion() {
    let mut queue = mailbox();
    let r = request(1);
    assert!(queue.submit(r));
    assert_eq!(queue.begin(), Some(r));
    queue.installed = false;
    assert!(!queue.stop_and_drain());
    assert!(!queue.authorize(r, true));
    assert!(matches!(
        queue.slot,
        Some(Slot::Executing { canceled: true, .. })
    ));
    queue.complete(r, retained());
    assert_eq!(queue.poll(r), None);
    assert!(queue.stop_and_drain());
    assert!(!queue.submit(request(2)));
}

#[test]
fn a_slot_stays_bounded_through_execution_and_unread_completion() {
    let mut queue = mailbox();
    let r = request(1);
    assert!(queue.submit(r));
    assert!(!queue.submit(request(2)));
    assert_eq!(queue.begin(), Some(r));
    assert_eq!(queue.begin(), None);
    assert!(!queue.submit(request(2)));
    assert!(queue.authorize(r, true));
    queue.complete(r, retained());
    assert!(!queue.submit(request(2)));
    assert_eq!(queue.poll(request(2)), None);
    assert_eq!(queue.poll(r), Some(retained()));
    assert_eq!(queue.poll(r), None);
    assert!(!queue.submit(r));
    assert!(queue.submit(request(2)));
}

#[test]
fn cancel_before_execution_consumes_the_generation_without_an_engine_call() {
    let mut queue = mailbox();
    let r = request(1);
    assert!(queue.submit(r));
    queue.cancel(r);
    assert_eq!(queue.begin(), None);
    assert_eq!(queue.poll(r), None);
    assert!(!queue.submit(r));
}

#[test]
fn cancel_during_execution_keeps_the_slot_until_completion_and_discards_only_the_result() {
    let mut queue = mailbox();
    let r = request(1);
    assert!(queue.submit(r));
    assert_eq!(queue.begin(), Some(r));
    queue.cancel(r);
    assert!(!queue.authorize(r, true));
    assert!(!queue.submit(request(2)));
    // A call already authorized may have returned a physical prop. Completion has no rollback.
    queue.complete(r, retained());
    assert_eq!(queue.poll(r), None);
    assert!(queue.submit(request(2)));
}

#[test]
fn invalid_identity_and_teardown_do_not_authorize_a_call() {
    let mut queue = mailbox();
    let r = request(1);
    assert!(queue.submit(r));
    assert_eq!(queue.begin(), Some(r));
    assert!(!queue.authorize(r, false));
    queue.accepting = false;
    queue.installed = false;
    queue.cancel_all();
    assert!(!queue.authorize(r, true));
    assert!(!queue.submit(request(2)));
    queue.complete(r, retained());
    assert!(queue.slot.is_none());
}

#[test]
fn canceling_an_unread_retained_result_consumes_it_without_rollback() {
    let mut queue = mailbox();
    let r = request(1);
    assert!(queue.submit(r));
    assert_eq!(queue.begin(), Some(r));
    queue.complete(r, retained());
    queue.cancel(r);
    assert_eq!(queue.poll(r), None);
    assert_eq!(queue.poll(r), None);
    assert!(!queue.submit(r));
    assert!(queue.submit(request(2)));
}

#[test]
fn each_hand_has_one_independent_slot_and_a_duplicate_callback_cannot_repeat_a_request() {
    let mut hands = [mailbox(), mailbox()];
    let right = request(1);
    let left = DetachRequest {
        id: MagazineId {
            holder: Hand::Left,
            weapon: ptr_at(2),
            ..right.id
        },
        ..right
    };
    assert!(hands[Hand::Right.index()].submit(right));
    assert!(hands[Hand::Left.index()].submit(left));
    for request in [left, right] {
        let queue = &mut hands[request.id.holder.index()];
        assert_eq!(queue.begin(), Some(request));
        assert_eq!(queue.begin(), None);
        queue.complete(request, retained());
        assert_eq!(queue.begin(), None);
        assert_eq!(queue.poll(request), Some(retained()));
        assert_eq!(queue.poll(request), None);
    }
}

#[test]
fn completion_identity_allows_only_the_native_spare_replacement() {
    let before = Identity::test();
    let after = Identity {
        spare: None,
        spare_control: 0,
        ..before
    };
    assert!(before.same_gun(after));
    assert!(!before.same_gun(Identity {
        world: after.world + 1,
        ..after
    }));
    assert!(!before.same_gun(Identity {
        character_control: after.character_control + 1,
        ..after
    }));
    assert!(!before.same_gun(Identity {
        gun: ptr_at(after.gun.address() + 1),
        ..after
    }));
    assert!(!before.same_gun(Identity {
        tag: after.tag + 1,
        ..after
    }));
}

#[test]
fn the_exact_acquired_spare_is_part_of_request_identity() {
    let r = request(1);
    let mut replaced = r;
    replaced.expected.spare = Some(ptr_at(9));
    assert_ne!(r, replaced);
    replaced = r;
    replaced.expected.spare_control += 1;
    assert_ne!(r, replaced);
    replaced = r;
    replaced.expected.character_control += 1;
    assert_ne!(r, replaced);
}
