use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use content::Generation;
use game::inventory::equipment::EquipmentItem;
use game::items::{ItemInstance, OptionKind, Requirements};
use game::{CombatAttributes, PlayerId, ShareMode, Strike};
use tokio::net::TcpStream;
use tokio::sync::oneshot;

use super::strikes::{with_bull_fighter, with_bull_fighters};
use super::{Arena, knight};
use crate::combat::PlayerCombat;
use crate::world_thread::Connection;
use crate::world_thread::experience::kills_in;

pub(super) fn generation() -> Generation {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    content::load_for_world(&path, "repack-1.02i", None, None)
        .expect("the recovery profile")
        .generation
}

fn with_equipment(
    generation: &Generation,
    (slot, key, options): (usize, &str, &[(OptionKind, u8)]),
) -> CombatAttributes {
    let catalog = generation.items();
    let definition = catalog.get(key).expect("item definition");
    let instance = ItemInstance {
        definition: definition.key.clone(),
        level: 0,
        durability: definition.durability,
        options: options.iter().copied().collect(),
    };
    let mut equipment = [None; 12];
    equipment[slot] = Some(EquipmentItem {
        definition,
        instance: &instance,
    });
    let class = generation
        .classes
        .iter()
        .find(|entry| entry.key.0 == "dark_knight")
        .expect("knight")
        .class_combat()
        .expect("class combat");
    let stats = Requirements {
        level: 1,
        strength: 28,
        agility: 26,
        vitality: 25,
        energy: 10,
        command: 0,
    };
    CombatAttributes::of(&class, stats, &equipment, catalog.durability_rules()).expect("equipped character")
}

pub(super) fn equip_for_recovery(
    arena: &mut Arena,
    player: PlayerId,
    attributes: CombatAttributes,
    resources: (f32, f32),
    generation: &Generation,
) {
    let rules = Arc::new(generation.game_rules().recovery.clone().expect("recovery rules"));
    let mut combat = PlayerCombat::entering(attributes, resources.0, resources.1).recovering(rules, &knight(), true);
    combat.start_clock(arena.sim.now);
    arena.sim.clients.get_mut(&player).expect("joined").combat = Some(combat);
}

fn kill_bull_fighter(arena: &mut Arena, player: PlayerId, index: u16) {
    let mut facts = Vec::new();
    let target = arena.sim.world.monster_at(player, index).expect("Bull Fighter");
    let strike = Strike {
        attacker: player,
        level: 1,
        mode: ShareMode::Individual,
        damage: 120,
    };
    arena
        .sim
        .world
        .strike_monster(target, strike, arena.sim.now, &mut facts)
        .expect("one killing blow");
    arena.sim.request_experience(kills_in(&facts).collect());
}

#[tokio::test]
async fn killing_the_bull_fighter_restores_the_six_life_from_the_capture() {
    let mut arena = with_bull_fighter().await;
    let mut hero = arena.hero("Alice", 2).await;
    let mut attributes = knight();
    attributes.max_health = 31_131.0;
    equip_for_recovery(&mut arena, hero.player, attributes, (20_888.0, 20.0), &generation());
    kill_bull_fighter(&mut arena, hero.player, 1);

    arena.sim.turn(Duration::from_secs(2));
    assert_eq!(arena.sim.combat_of(hero.player).unwrap().life(), 20_888.0);
    arena.sim.turn(Duration::from_millis(2001));
    assert_eq!(arena.sim.combat_of(hero.player).unwrap().life(), 20_894.0);
    let [high, low] = 20_894_u16.to_be_bytes();
    hero.expects(&[0xc1, 7, 0x26, 0xff, high, low, 0]).await;
}

#[tokio::test]
async fn each_bull_fighter_kill_sends_its_life_recovery_in_order() {
    let mut arena = with_bull_fighters(2).await;
    let mut hero = arena.hero("Alice", 3).await;
    equip_for_recovery(&mut arena, hero.player, knight(), (40.0, 4.0), &generation());
    for index in [1, 2] {
        kill_bull_fighter(&mut arena, hero.player, index);
    }

    arena.sim.turn(Duration::from_secs(2));
    assert_eq!(arena.sim.combat_of(hero.player).unwrap().life(), 40.0);
    arena.sim.turn(Duration::from_millis(2001));
    assert_eq!(arena.sim.combat_of(hero.player).unwrap().life(), 52.0);
    hero.expects(&[0xc1, 7, 0x26, 0xff, 0, 46, 0, 0xc1, 7, 0x26, 0xff, 0, 52, 0])
        .await;
}

#[tokio::test]
async fn an_excellent_weapon_restores_one_eighth_of_life_and_mana_on_a_kill() {
    let mut arena = with_bull_fighter().await;
    let hero = arena.hero("Alice", 2).await;
    let generation = generation();
    let attributes = with_equipment(&generation, (0, "kris", &[(OptionKind::Excellent, 0x03)]));
    equip_for_recovery(&mut arena, hero.player, attributes, (40.0, 4.0), &generation);
    kill_bull_fighter(&mut arena, hero.player, 1);
    arena.sim.turn(Duration::from_millis(2001));

    let combat = arena.sim.combat_of(hero.player).unwrap();
    assert_eq!((combat.life(), combat.mana()), (59.75, 6.5));
}

#[tokio::test]
async fn a_worn_wings_recovery_option_applies_on_the_seventh_standing_pulse() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    let generation = generation();
    let attributes = with_equipment(&generation, (7, "wings_of_dragon", &[(OptionKind::Additional, 3)]));
    equip_for_recovery(&mut arena, hero.player, attributes, (40.0, 20.0), &generation);
    arena.sim.turn(Duration::from_secs(6));
    assert_eq!(arena.sim.combat_of(hero.player).unwrap().life(), 40.0);
    arena.sim.turn(Duration::from_secs(7));
    assert!((arena.sim.combat_of(hero.player).unwrap().life() - 43.3).abs() < 0.01);
}

#[tokio::test]
async fn an_ending_session_cancels_kill_recovery_before_the_final_save() {
    let mut arena = with_bull_fighter().await;
    let hero = arena.hero("Alice", 2).await;
    equip_for_recovery(&mut arena, hero.player, knight(), (40.0, 4.0), &generation());
    kill_bull_fighter(&mut arena, hero.player, 1);

    arena.sim.turn(Duration::from_secs(1));
    arena
        .sim
        .stop_for_exit(hero.player)
        .expect("the character starts leaving");
    arena.sim.turn(Duration::from_millis(2001));
    let saved = arena.sim.save_snapshot(hero.player, true).unwrap().condition.unwrap();
    assert_eq!((saved.health, saved.mana), (40.0, 4.0));
}

#[tokio::test]
async fn entering_again_before_the_old_kill_deadline_gives_no_recovery() {
    let mut arena = with_bull_fighter().await;
    let hero = arena.hero("Alice", 2).await;
    let generation = generation();
    equip_for_recovery(&mut arena, hero.player, knight(), (40.0, 4.0), &generation);
    kill_bull_fighter(&mut arena, hero.player, 1);

    arena.sim.turn(Duration::from_secs(1));
    let saved = arena.sim.save_snapshot(hero.player, true).unwrap().condition.unwrap();
    arena.sim.leave(hero.player);
    arena.sim.turn(Duration::from_millis(1500));
    let returned = arena.hero("Alice", 2).await;
    equip_for_recovery(
        &mut arena,
        returned.player,
        knight(),
        (saved.health, saved.mana),
        &generation,
    );

    arena.sim.turn(Duration::from_millis(2001));
    let combat = arena.sim.combat_of(returned.player).unwrap();
    assert_eq!((combat.life(), combat.mana()), (40.0, 4.0));
}

#[tokio::test]
async fn reconnecting_during_grace_keeps_the_pending_kill_recovery() {
    let mut arena = with_bull_fighter().await;
    let mut hero = arena.hero("Alice", 2).await;
    equip_for_recovery(&mut arena, hero.player, knight(), (40.0, 4.0), &generation());
    kill_bull_fighter(&mut arena, hero.player, 1);

    arena.sim.turn(Duration::from_secs(1));
    arena.sim.detach(hero.player).expect("detached");
    arena.sim.turn(Duration::from_millis(1500));
    hero.socket = TcpStream::connect(arena.address).await.expect("reconnect");
    let outbox = arena.outboxes.recv().await.expect("outbox");
    let (attached, mut position) = oneshot::channel();
    assert!(
        arena
            .sim
            .reattach(hero.player, Connection::new(2, outbox), Box::new(|_, _| true), attached)
    );
    position.try_recv().expect("reattached");

    arena.sim.turn(Duration::from_secs(2));
    assert_eq!(arena.sim.combat_of(hero.player).unwrap().life(), 40.0);
    arena.sim.turn(Duration::from_millis(2001));
    assert_eq!(arena.sim.combat_of(hero.player).unwrap().life(), 46.0);
    hero.expects(&[0xc1, 7, 0x26, 0xff, 0, 46, 0]).await;
}
