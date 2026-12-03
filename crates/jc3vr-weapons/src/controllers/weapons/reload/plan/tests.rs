use TableAction::{Bolt, ChargingHandle, None as NoAction, Pump, Slide};
use WellKind::{Cylinder, Magazine, None as Nothing, Rocket, Shell};
use jc3gi::equipment::weapon::WeaponClass::{
    E_WEAPON_CLASS_ASSAULT_RIFLE, E_WEAPON_CLASS_GRENADE_LAUNCHER, E_WEAPON_CLASS_MORTAR,
    E_WEAPON_CLASS_PISTOL, E_WEAPON_CLASS_RPG, E_WEAPON_CLASS_SHOTGUN, E_WEAPON_CLASS_SMG,
    E_WEAPON_CLASS_SNIPER, E_WEAPON_CLASS_SPECIAL,
};

use super::*;
use crate::controllers::weapons::reload::wells::{self, RoundEntry, TableAction, WellGrade};

const WRIST: Vec3 = Vec3::new(0.0, -0.08, -0.06);

fn facts(class: WeaponClass) -> WeaponFacts {
    WeaponFacts {
        class: class as i32,
        capacity: 30,
        exempt: false,
    }
}

fn entry(kind: WellKind, action: TableAction, grade: WellGrade) -> WellEntry {
    WellEntry {
        weapon: "w000_test".to_owned(),
        weapon_hash: 1,
        kind,
        mouth_m: Some(Vec3::new(0.0, -0.05, -0.16)),
        insert_axis: Some(Vec3::Y * 2.0),
        magazine_part: true,
        part_name: None,
        part_top_m: Some(0.05),
        part_length_m: Some(0.1),
        spare_top_m: Some(Vec3::new(0.0, 0.06, 0.01)),
        spare_from: None,
        spare_origin_m: None,
        round: RoundEntry::default(),
        action,
        handle_m: Some(Vec3::new(0.0, 0.06, 0.1)),
        travel_m: Some(0.07),
        grade,
        notes: None,
    }
}

#[test]
fn the_minigun_specials_and_unlimited_magazines_keep_the_games_reload() {
    assert!(
        plan(
            facts(WeaponClass::E_WEAPON_CLASS_MINIGUN),
            None,
            WRIST,
            0.06
        )
        .is_none()
    );
    assert!(
        plan(
            facts(WeaponClass::E_WEAPON_CLASS_SPECIAL),
            None,
            WRIST,
            0.06
        )
        .is_none()
    );
    let unlimited = WeaponFacts {
        capacity: -1,
        ..facts(WeaponClass::E_WEAPON_CLASS_PISTOL)
    };
    assert!(plan(unlimited, None, WRIST, 0.06).is_none());
    let exempt = WeaponFacts {
        exempt: true,
        ..facts(WeaponClass::E_WEAPON_CLASS_PISTOL)
    };
    assert!(plan(exempt, None, WRIST, 0.06).is_none());
    let nothing = entry(WellKind::None, TableAction::None, WellGrade::Default);
    assert!(
        plan(
            facts(WeaponClass::E_WEAPON_CLASS_PISTOL),
            Some(&nothing),
            WRIST,
            0.06
        )
        .is_none()
    );
}

#[test]
fn a_weapon_without_an_entry_takes_its_class_defaults_at_the_wrist() {
    let p = plan(facts(WeaponClass::E_WEAPON_CLASS_PISTOL), None, WRIST, 0.06).unwrap();
    assert_eq!(p.load, LoadKind::Magazine);
    assert_eq!(p.action, ActionKind::Slide);
    assert_eq!(p.well, WellFrame::Wrist { offset: WRIST });
    assert_eq!(p.travel_m, 0.06);
    let p = plan(facts(WeaponClass::E_WEAPON_CLASS_SNIPER), None, WRIST, 0.06).unwrap();
    assert_eq!(p.action, ActionKind::Bolt);
}

#[test]
fn a_trusted_entry_places_the_well_on_the_gun() {
    let e = entry(WellKind::Shell, TableAction::Pump, WellGrade::Mesh);
    let p = plan(
        facts(WeaponClass::E_WEAPON_CLASS_SHOTGUN),
        Some(&e),
        WRIST,
        0.06,
    )
    .unwrap();
    assert_eq!(p.load, LoadKind::Shell);
    assert_eq!(p.action, ActionKind::Pump);
    assert_eq!(
        p.well,
        WellFrame::Gun {
            mouth: e.mouth_m.unwrap(),
            axis: Vec3::Y
        }
    );
    assert_eq!(p.travel_m, 0.07);

    let failed = entry(WellKind::Shell, TableAction::Pump, WellGrade::Failed);
    let p = plan(
        facts(WeaponClass::E_WEAPON_CLASS_SHOTGUN),
        Some(&failed),
        WRIST,
        0.06,
    )
    .unwrap();
    assert_eq!(p.action, ActionKind::None);
    assert_eq!(p.well, WellFrame::Wrist { offset: WRIST });
}

#[test]
fn the_upu_210_is_a_launcher_whose_cartridge_rides_the_hand_with_no_action() {
    let upu = wells::lookup(0xE00F_0B63).expect("the UPU-210 is in the wells table");
    let p = plan(
        facts(WeaponClass::E_WEAPON_CLASS_GRENADE_LAUNCHER),
        Some(upu),
        WRIST,
        0.06,
    )
    .unwrap();
    assert!(p.launcher);
    assert_eq!(p.load, LoadKind::Magazine);
    assert_eq!(p.action, ActionKind::None);
    assert!(p.part_top_m.is_some());
    assert_eq!(p.part_axis, Vec3::Y);
}

#[test]
fn only_a_magazine_is_drawn_with_the_spare_magazine_model() {
    let rifle = plan(
        facts(WeaponClass::E_WEAPON_CLASS_ASSAULT_RIFLE),
        Some(&entry(
            WellKind::Magazine,
            TableAction::ChargingHandle,
            WellGrade::Part,
        )),
        WRIST,
        0.06,
    )
    .unwrap();
    assert_eq!(rifle.spare_top_m, Some(Vec3::new(0.0, 0.06, 0.01)));
    let launcher = plan(
        facts(WeaponClass::E_WEAPON_CLASS_RPG),
        Some(&entry(WellKind::Rocket, TableAction::None, WellGrade::Part)),
        WRIST,
        0.06,
    )
    .unwrap();
    assert_eq!(launcher.spare_top_m, None);
}

#[test]
fn the_table_draws_pistol_and_smg_magazines_but_not_the_upu_210s_cartridge() {
    let spare = |name: &str| {
        wells::entries()
            .iter()
            .find(|e| e.weapon == name)
            .unwrap_or_else(|| panic!("{name} is in the wells table"))
            .spare_top_m
    };
    for name in [
        "w011_pistol_u_pozhar_98",
        "w031_smg_prizrak_u4",
        "w111_assault_rifle_up_39",
    ] {
        assert!(spare(name).is_some(), "{name}");
    }
    assert_eq!(spare("w123_grenade_launcher_upu_210"), None);
    assert_eq!(spare("w141_rpg_uvk_13"), None);
}

fn round_entry(count: u32, ring_m: f32) -> RoundEntry {
    RoundEntry {
        round_model: Some("models/test/casing.lod".to_owned()),
        round_top_m: Some(Vec3::Z * 0.035),
        round_axis: Some(Vec3::Z),
        round_radius_m: Some(0.009),
        round_count: Some(count),
        round_ring_m: Some(ring_m),
    }
}

#[test]
fn a_shell_is_drawn_with_the_stand_in_round_turned_onto_the_well() {
    let e = WellEntry {
        spare_top_m: None,
        magazine_part: false,
        round: round_entry(1, 0.0),
        ..entry(WellKind::Shell, TableAction::Pump, WellGrade::Mesh)
    };
    let p = plan(
        facts(WeaponClass::E_WEAPON_CLASS_SHOTGUN),
        Some(&e),
        WRIST,
        0.06,
    )
    .unwrap();
    let round = p.round.unwrap();
    assert_eq!(round.name_hash, hashlittle(b"models/test/casing.lod"));
    assert_eq!(round.count, 1);
    assert_eq!(round.offsets().collect::<Vec<_>>(), [Vec3::ZERO]);
    assert!((round.half_width_m() - 0.009).abs() < 1e-6);
    let hand = p.hand_round().unwrap();
    assert_eq!(hand.model, HandModel::Round(round));
    assert_eq!(hand.top, Vec3::Z * 0.035);
    // The casing goes in along its own +Z, which lies along the well's +Y in the gun.
    assert!((hand.in_gun * hand.axis - p.part_axis).length() < 1e-6);
}

#[test]
fn a_revolvers_rounds_stand_side_by_side_round_the_cylinders_axis() {
    let e = WellEntry {
        spare_top_m: None,
        magazine_part: false,
        insert_axis: Some(Vec3::NEG_Z),
        round: round_entry(6, 0.013),
        ..entry(WellKind::Cylinder, TableAction::None, WellGrade::Mesh)
    };
    let p = plan(
        facts(WeaponClass::E_WEAPON_CLASS_REVOLVER),
        Some(&e),
        WRIST,
        0.06,
    )
    .unwrap();
    let round = p.round.unwrap();
    let offsets: Vec<Vec3> = round.offsets().collect();
    assert_eq!(offsets.len(), 6);
    for (i, offset) in offsets.iter().enumerate() {
        // Each round's axis is on the ring, square to the group's axis.
        assert!((offset.length() - 0.013).abs() < 1e-6, "{i}");
        assert!(offset.dot(round.axis).abs() < 1e-6, "{i}");
        // Neighbours are a sixth of a turn apart, so the ring's chord equals its radius.
        let next = offsets[(i + 1) % 6];
        assert!((offset.distance(next) - 0.013).abs() < 1e-5, "{i}");
    }
    assert!((round.half_width_m() - 0.022).abs() < 1e-6);
    let hand = p.hand_round().unwrap();
    assert!((hand.in_gun * hand.axis - Vec3::NEG_Z).length() < 1e-6);
}

#[test]
fn a_round_entry_without_a_whole_model_draws_nothing() {
    let mut partial = round_entry(1, 0.0);
    partial.round_top_m = None;
    assert_eq!(RoundModel::from_entry(&partial), None);
    assert_eq!(RoundModel::from_entry(&RoundEntry::default()), None);
    let mut many = round_entry(40, 0.0);
    many.round_axis = Some(Vec3::Z * 3.0);
    let many = RoundModel::from_entry(&many).unwrap();
    assert_eq!(many.count, MAX_HELD_ROUNDS);
    assert_eq!(many.axis, Vec3::Z);
    // A magazine is never drawn with a stand-in round, nor a shell with a spare magazine.
    let rifle = WellEntry {
        round: round_entry(1, 0.0),
        ..entry(
            WellKind::Magazine,
            TableAction::ChargingHandle,
            WellGrade::Part,
        )
    };
    let p = plan(
        facts(WeaponClass::E_WEAPON_CLASS_ASSAULT_RIFLE),
        Some(&rifle),
        WRIST,
        0.06,
    )
    .unwrap();
    assert_eq!(p.round, None);
    assert_eq!(p.hand_round().unwrap().model, HandModel::Spare);
}

#[test]
fn a_rocket_launcher_carries_its_rocket_along_the_tube() {
    let e = WellEntry {
        insert_axis: Some(Vec3::Z),
        ..entry(WellKind::Rocket, TableAction::None, WellGrade::Part)
    };
    let p = plan(
        facts(WeaponClass::E_WEAPON_CLASS_RPG),
        Some(&e),
        WRIST,
        0.06,
    )
    .unwrap();
    assert!(p.launcher);
    assert_eq!(p.load, LoadKind::Rocket);
    assert_eq!(p.part_top_m, Some(0.05));
    assert_eq!(p.part_axis, Vec3::Z);
    let rifle = plan(
        facts(WeaponClass::E_WEAPON_CLASS_ASSAULT_RIFLE),
        None,
        WRIST,
        0.06,
    )
    .unwrap();
    assert!(!rifle.launcher);
    assert_eq!(rifle.part_axis, Vec3::Y);
}

#[test]
fn a_rocket_part_shows_with_the_launchers_rounds_and_a_magazine_while_it_is_in() {
    assert!(LoadKind::Rocket.part_shown(false, 1));
    assert!(!LoadKind::Rocket.part_shown(false, 0));
    assert!(LoadKind::Magazine.part_shown(false, 0));
    assert!(!LoadKind::Magazine.part_shown(true, 5));
}

#[test]
fn the_hydras_pod_is_a_launcher_magazine_drawn_from_its_own_part() {
    let hydra = wells::lookup(3_070_823_687).expect("the Hydra is in the wells table");
    let p = plan(
        facts(WeaponClass::E_WEAPON_CLASS_RPG),
        Some(hydra),
        WRIST,
        0.06,
    )
    .unwrap();
    assert!(p.launcher);
    assert_eq!(p.load, LoadKind::Magazine);
    assert!(p.load.ejects());
    assert_eq!(p.action, ActionKind::None);
    assert!(p.part_top_m.is_some());
    assert_eq!(p.part_axis, Vec3::NEG_Z);
}

/// Every weapon in the wells table, with what the game says about its reload: its class, its
/// magazine size, and whether its reload is exempt (untimed, or of the unlimited ammunition
/// kind). `data/weapons/wells.toml` is the wells table.
struct Audited {
    weapon: &'static str,
    class: WeaponClass,
    capacity: i32,
    exempt: bool,
    kind: WellKind,
    action: TableAction,
}

const fn audited(
    weapon: &'static str,
    class: WeaponClass,
    capacity: i32,
    exempt: bool,
    kind: WellKind,
    action: TableAction,
) -> Audited {
    Audited {
        weapon,
        class,
        capacity,
        exempt,
        kind,
        action,
    }
}

const AUDIT: &[Audited] = &[
    audited(
        "w011_pistol_u_pozhar_98",
        E_WEAPON_CLASS_PISTOL,
        16,
        false,
        Magazine,
        Slide,
    ),
    audited(
        "w012_pistol_cs_spectre_mark_v",
        E_WEAPON_CLASS_PISTOL,
        14,
        false,
        Magazine,
        Slide,
    ),
    audited(
        "w013_pistol_balloon_head",
        E_WEAPON_CLASS_PISTOL,
        16,
        true,
        Magazine,
        Slide,
    ),
    audited(
        "w014_handgun_little_general",
        E_WEAPON_CLASS_PISTOL,
        12,
        false,
        Cylinder,
        NoAction,
    ),
    audited(
        "w021_handgun_peacekeeper",
        E_WEAPON_CLASS_PISTOL,
        12,
        false,
        Cylinder,
        NoAction,
    ),
    audited(
        "w031_smg_prizrak_u4",
        E_WEAPON_CLASS_SMG,
        40,
        false,
        Magazine,
        ChargingHandle,
    ),
    audited(
        "w032_smg_cs_wraith_2000",
        E_WEAPON_CLASS_SMG,
        60,
        false,
        Magazine,
        ChargingHandle,
    ),
    audited(
        "w033_smg_cs_9",
        E_WEAPON_CLASS_SMG,
        36,
        false,
        Magazine,
        ChargingHandle,
    ),
    audited(
        "w111_assault_rifle_up_39",
        E_WEAPON_CLASS_ASSAULT_RIFLE,
        35,
        false,
        Magazine,
        ChargingHandle,
    ),
    audited(
        "w112_assault_rifle_cs_predator",
        E_WEAPON_CLASS_ASSAULT_RIFLE,
        30,
        false,
        Magazine,
        ChargingHandle,
    ),
    audited(
        "w117_assault_rifle_csv",
        E_WEAPON_CLASS_ASSAULT_RIFLE,
        40,
        false,
        Magazine,
        ChargingHandle,
    ),
    audited(
        "w118_assault_rifle_up_61",
        E_WEAPON_CLASS_ASSAULT_RIFLE,
        25,
        false,
        Magazine,
        ChargingHandle,
    ),
    audited(
        "w119_molten_bavarium_spitter",
        E_WEAPON_CLASS_ASSAULT_RIFLE,
        60,
        false,
        Magazine,
        ChargingHandle,
    ),
    audited(
        "w121_grenade_launcher_cs_bildt_negotiator",
        E_WEAPON_CLASS_GRENADE_LAUNCHER,
        3,
        false,
        Magazine,
        NoAction,
    ),
    audited(
        "w123_grenade_launcher_upu_210",
        E_WEAPON_CLASS_GRENADE_LAUNCHER,
        1,
        false,
        Magazine,
        NoAction,
    ),
    audited(
        "w131_machine_gun_urga_vdova_89",
        E_WEAPON_CLASS_ASSAULT_RIFLE,
        80,
        false,
        Magazine,
        ChargingHandle,
    ),
    audited(
        "w132_machine_gun_capstone_a_92",
        E_WEAPON_CLASS_ASSAULT_RIFLE,
        60,
        false,
        Magazine,
        ChargingHandle,
    ),
    audited(
        "w141_rpg_uvk_13",
        E_WEAPON_CLASS_RPG,
        1,
        false,
        Rocket,
        NoAction,
    ),
    audited(
        "w141_rpg_uvk_13_mm110",
        E_WEAPON_CLASS_RPG,
        1,
        false,
        Rocket,
        NoAction,
    ),
    audited(
        "w142_rpg_capstone_bloodhound",
        E_WEAPON_CLASS_RPG,
        1,
        false,
        Rocket,
        NoAction,
    ),
    audited(
        "w143_rpg_fire_leach",
        E_WEAPON_CLASS_RPG,
        1,
        false,
        Rocket,
        NoAction,
    ),
    audited(
        "w144_rpg_capstone_hydra",
        E_WEAPON_CLASS_RPG,
        1,
        false,
        Magazine,
        NoAction,
    ),
    audited(
        "w146_rpg_javelin",
        E_WEAPON_CLASS_RPG,
        1,
        false,
        Rocket,
        NoAction,
    ),
    audited(
        "w147_rpg_guitar_case",
        E_WEAPON_CLASS_RPG,
        1,
        true,
        Nothing,
        NoAction,
    ),
    audited(
        "w151_shotgun_u_rys_96",
        E_WEAPON_CLASS_SHOTGUN,
        6,
        false,
        Shell,
        Pump,
    ),
    audited(
        "w153_shotgun_automat_12",
        E_WEAPON_CLASS_SHOTGUN,
        14,
        false,
        Magazine,
        NoAction,
    ),
    audited(
        "w155_shotgun_u_rys_12",
        E_WEAPON_CLASS_SHOTGUN,
        4,
        false,
        Shell,
        NoAction,
    ),
    audited(
        "w161_sniper_rifle_u_sv_45",
        E_WEAPON_CLASS_SNIPER,
        4,
        false,
        Magazine,
        Bolt,
    ),
    audited(
        "w162_sniper_rifle_cs111_archangel",
        E_WEAPON_CLASS_SNIPER,
        6,
        false,
        Magazine,
        Bolt,
    ),
    audited(
        "w163_sniper_rifle_final_argument",
        E_WEAPON_CLASS_SNIPER,
        6,
        false,
        Magazine,
        Bolt,
    ),
    audited(
        "w173_ragnarok",
        E_WEAPON_CLASS_SPECIAL,
        10,
        false,
        Nothing,
        NoAction,
    ),
    audited(
        "w176_stupka_210",
        E_WEAPON_CLASS_MORTAR,
        1,
        false,
        Rocket,
        NoAction,
    ),
    audited(
        "w177_typhoon",
        E_WEAPON_CLASS_SPECIAL,
        -1,
        true,
        Nothing,
        NoAction,
    ),
    audited(
        "w178_balloon",
        E_WEAPON_CLASS_SPECIAL,
        0,
        true,
        Nothing,
        NoAction,
    ),
    audited(
        "w179_namaste",
        E_WEAPON_CLASS_SPECIAL,
        0,
        true,
        Nothing,
        NoAction,
    ),
    audited(
        "w701_missile_strike",
        E_WEAPON_CLASS_SPECIAL,
        1,
        true,
        Nothing,
        NoAction,
    ),
    audited(
        "w701_missile_strike_ai",
        E_WEAPON_CLASS_SPECIAL,
        1,
        true,
        Nothing,
        NoAction,
    ),
    audited(
        "w702_emp",
        E_WEAPON_CLASS_SPECIAL,
        1,
        true,
        Nothing,
        NoAction,
    ),
    audited(
        "w703_sungun",
        E_WEAPON_CLASS_SPECIAL,
        -1,
        false,
        Nothing,
        NoAction,
    ),
    audited("w704_m488", E_WEAPON_CLASS_RPG, 1, false, Rocket, NoAction),
];

#[test]
fn every_weapon_in_the_table_loads_what_the_audit_says() {
    let entries = wells::entries();
    for e in entries {
        assert!(
            AUDIT.iter().any(|a| a.weapon == e.weapon),
            "{} is in the wells table but not in the audit",
            e.weapon
        );
    }
    for a in AUDIT {
        let e = entries
            .iter()
            .find(|e| e.weapon == a.weapon)
            .unwrap_or_else(|| panic!("{} is in the audit but not in the wells table", a.weapon));
        assert_eq!(e.kind, a.kind, "{}", a.weapon);
        assert_eq!(e.action, a.action, "{}", a.weapon);
        let facts = WeaponFacts {
            class: a.class as i32,
            capacity: a.capacity,
            exempt: a.exempt,
        };
        let Some(p) = plan(facts, Some(e), WRIST, 0.06) else {
            assert!(
                a.exempt
                    || a.capacity <= 0
                    || a.kind == WellKind::None
                    || class_defaults(facts.class).is_none(),
                "{}: no plan",
                a.weapon
            );
            continue;
        };
        assert!(
            !a.exempt && a.kind != WellKind::None,
            "{}: planned",
            a.weapon
        );
        // Every reloaded weapon's well sits on the gun, not at the wrist.
        assert!(matches!(p.well, WellFrame::Gun { .. }), "{}", a.weapon);
        let launcher = matches!(
            a.class,
            WeaponClass::E_WEAPON_CLASS_GRENADE_LAUNCHER
                | WeaponClass::E_WEAPON_CLASS_RPG
                | WeaponClass::E_WEAPON_CLASS_MORTAR
        );
        assert_eq!(p.launcher, launcher, "{}", a.weapon);
        assert_eq!(
            p.spent_round_replaced,
            launcher && a.capacity == 1,
            "{}",
            a.weapon
        );
        // A round the hand carries is drawn from the gun's spare magazine model (borrowed
        // for the Automat 12), its own round part, or for a shell or a cylinder the casing the
        // gun ejects.
        let drawn = p.hand_round().is_some() || p.part_top_m.is_some();
        assert!(drawn, "{}: nothing is drawn in the hand", a.weapon);
        // One push loads one shell, or a revolver's whole cylinder, and the hand shows as many.
        let rounds = p.round.map(|r| r.count);
        let expected = match a.kind {
            Shell => Some(1),
            Cylinder => Some(MAX_HELD_ROUNDS),
            _ => None,
        };
        assert_eq!(rounds, expected, "{}", a.weapon);
    }
}

#[test]
fn a_cocked_plan_works_no_action_by_hand() {
    for (class, action) in [
        (WeaponClass::E_WEAPON_CLASS_PISTOL, TableAction::Slide),
        (WeaponClass::E_WEAPON_CLASS_SNIPER, TableAction::Bolt),
        (WeaponClass::E_WEAPON_CLASS_SHOTGUN, TableAction::Pump),
    ] {
        let e = entry(WellKind::Magazine, action, WellGrade::Mesh);
        let p = plan(facts(class), Some(&e), WRIST, 0.06).unwrap();
        assert_ne!(p.action, ActionKind::None, "{class:?}");
        let cocked = p.cocked();
        assert_eq!(cocked.action, ActionKind::None, "{class:?}");
        assert_eq!(cocked.load, p.load);
        assert_eq!(cocked.well, p.well);
    }
}

#[test]
fn the_action_switch_picks_between_the_plan_and_its_cocked_form() {
    let e = entry(WellKind::Magazine, TableAction::Slide, WellGrade::Mesh);
    let p = plan(
        facts(WeaponClass::E_WEAPON_CLASS_PISTOL),
        Some(&e),
        WRIST,
        0.06,
    )
    .unwrap();
    assert_eq!(p.with_action_switch(true), p);
    assert_eq!(p.with_action_switch(false), p.cocked());
    assert_eq!(p.with_action_switch(false).action, ActionKind::None);
}

#[test]
fn only_a_magazine_still_in_occupies_the_well() {
    assert!(LoadKind::Magazine.well_occupied(false));
    assert!(!LoadKind::Magazine.well_occupied(true));
    // A speedloader loads a revolver's cylinder over the rounds in it.
    for load in [LoadKind::Shell, LoadKind::Rocket, LoadKind::Cylinder] {
        assert!(!load.well_occupied(false), "{load:?}");
        assert!(!load.well_occupied(true), "{load:?}");
    }
}
