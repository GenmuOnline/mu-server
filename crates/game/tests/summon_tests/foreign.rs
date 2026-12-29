use super::*;

#[test]
fn a_visible_foreign_summon_requires_player_combat() {
    let mut arena = Arena::empty();
    let other = enter(&mut arena.world, "Other", MAP, cell(96, 102), &mut arena.facts);
    let summon = arena.call();
    let index = arena.seen(summon).expect("in view").index;
    let target = arena.world.target_at(other, index).expect("visible summon");
    let order = AttackOrder {
        player: other,
        target,
        action: 120,
        facing: Direction::South,
        now: millis(arena.now),
    };
    let judges = AttackJudges {
        combatants: &(),
        dice: &mut Lowest,
        pace: &mut Timing(Pace::OnTime),
    };

    assert_eq!(
        arena.world.attack(order, &elf(), judges, &mut arena.facts),
        Err(AttackRefusal::PvpDisabled)
    );
}

struct ForeignSummon {
    arena: Arena,
    order: AttackOrder,
    index: u16,
    summon: MonsterId,
    witness: PlayerId,
}

impl ForeignSummon {
    fn new() -> Self {
        Self::with_map_and_goblin(&[], |_| {})
    }

    fn with_map_and_goblin(marks: &[(Cell, u8)], change: impl FnOnce(&mut MonsterKind)) -> Self {
        let mut kinds = species();
        kinds[0].level = 3;
        change(&mut kinds[0]);
        let mut arena = Arena::new(marks, &[], kinds);
        let summon = arena.call();
        let index = arena.seen(summon).expect("visible summon").index;
        let player = enter(&mut arena.world, "Other", MAP, cell(96, 102), &mut arena.facts);
        let witness = enter(&mut arena.world, "Witness", MAP, cell(102, 101), &mut arena.facts);
        let target = arena.world.target_at(player, index).expect("bound summon");
        let order = AttackOrder {
            player,
            target,
            action: 120,
            facing: Direction::South,
            now: millis(arena.now),
        };
        enable_pvp(&mut arena);
        arena.facts.clear();
        Self {
            arena,
            order,
            index,
            summon,
            witness,
        }
    }

    fn cast(&mut self, skill: SkillKind, combatants: &dyn Combatants) -> Result<CastOutcome, CastRefusal> {
        let key = skill.key.clone();
        let mut skills = SkillCatalog::default();
        skills.insert(skill).expect("one skill");
        let mut attacker = elf();
        attacker.level = 6;
        let caster = Caster {
            attacker: &attacker,
            wizardry: None,
            energy: 0,
            vitals: Vitals::new(200, 1000, 0),
            book: &self.arena.book,
            skills: &skills,
            limits: LIMITS,
            shot: Ok(None),
        };
        let order = Cast {
            player: self.order.player,
            skill: &key,
            target: self.order.target,
            now: self.order.now,
        };
        let judges = AttackJudges {
            combatants,
            dice: &mut Lowest,
            pace: &mut Timing(Pace::OnTime),
        };
        self.arena.world.cast(order, &caster, judges, &mut self.arena.facts)
    }

    fn swing(&mut self, attacker: &Attacker, combatants: &dyn Combatants) -> Result<Hit, AttackRefusal> {
        self.swing_with(attacker, combatants, &mut Lowest)
    }

    fn swing_with(
        &mut self,
        attacker: &Attacker,
        combatants: &dyn Combatants,
        dice: &mut dyn Dice,
    ) -> Result<Hit, AttackRefusal> {
        let judges = AttackJudges {
            combatants,
            dice,
            pace: &mut Timing(Pace::OnTime),
        };
        self.arena
            .world
            .attack(self.order, attacker, judges, &mut self.arena.facts)
            .map(|outcome| outcome.hit)
    }
}

#[test]
fn a_foreign_summon_is_bound_to_its_original_life_and_owner() {
    let mut fight = ForeignSummon::new();
    assert!(matches!(fight.order.target, Target::Summon(target) if target.owner == fight.arena.elf));
    assert!(fight.arena.world.dismiss(fight.arena.elf, &mut fight.arena.facts));
    let replacement = (0..4799)
        .find_map(|_| {
            fight.arena.mana = 1000;
            let Ok(SummonOutcome::Arrived { summon, .. }) = fight.arena.cast(fight.witness, GOBLIN) else {
                panic!("the witness summons a new Goblin");
            };
            if fight.arena.seen(summon).expect("visible Goblin").index == fight.index {
                return Some(summon);
            }
            assert!(fight.arena.world.dismiss(fight.witness, &mut fight.arena.facts));
            fight.arena.facts.clear();
            None
        })
        .expect("the original number is reused");
    assert_eq!(fight.arena.world.summoner(replacement), Some(fight.witness));

    assert_eq!(fight.swing(&elf(), &Opponent), Err(AttackRefusal::TargetDead));
}

#[test]
fn a_player_cannot_hit_their_own_summon() {
    let mut fight = ForeignSummon::new();
    fight.order.player = fight.arena.elf;

    assert_eq!(fight.swing(&elf(), &Opponent), Err(AttackRefusal::Untargetable));
}

#[test]
fn a_foreign_summon_requires_the_minimum_level_and_a_different_party() {
    let mut fight = ForeignSummon::new();
    assert_eq!(
        fight.swing(&Attacker { level: 5, ..elf() }, &Opponent),
        Err(AttackRefusal::LevelTooLow)
    );
    assert_eq!(
        fight.swing(&Attacker { level: 6, ..elf() }, &SameParty),
        Err(AttackRefusal::SameParty)
    );
    assert!(matches!(
        fight.swing(&Attacker { level: 6, ..elf() }, &Opponent),
        Ok(Hit::Damaged { .. })
    ));
}

#[test]
fn the_summon_of_a_hidden_game_master_can_still_take_damage() {
    let mut fight = ForeignSummon::new();
    let owner = fight.arena.elf;
    fight.arena.world.set_game_master(owner, true);
    assert!(fight.arena.world.set_hidden(owner, true, &mut fight.arena.facts));

    assert!(matches!(
        fight.swing(&elf(), &Opponent),
        Ok(Hit::Damaged { amount: 2, .. })
    ));
    assert!(fight.arena.facts.contains(&Fact::SummonLife { to: owner, percent: 96 }));
    assert!(fight.arena.facts.contains(&Fact::SummonAggression {
        attacker: fight.order.player,
        owner
    }));
}

#[test]
fn a_lethal_blow_announces_the_summon_to_three_observers_without_a_monster_reward() {
    let mut fight = ForeignSummon::new();
    let (attacker, owner, index) = (fight.order.player, fight.arena.elf, fight.index);
    let mut strong = elf();
    strong.damage.left = DamageRange { min: 60, max: 60 };

    assert!(matches!(
        fight.swing(&strong, &Opponent),
        Ok(Hit::Damaged { amount: 60, .. })
    ));

    let facts = &fight.arena.facts;
    let life = facts
        .iter()
        .position(|fact| *fact == Fact::SummonLife { to: owner, percent: 0 })
        .expect("owner life");
    let mut deaths = facts
        .iter()
        .enumerate()
        .filter_map(|(order, fact)| match fact {
            Fact::MonsterDied { to, key } if *key == index => {
                assert!(order > life);
                Some(*to)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    deaths.sort_unstable();
    let mut observers = [attacker, owner, fight.witness];
    observers.sort_unstable();
    assert_eq!(deaths, observers);
    assert!(facts.contains(&Fact::SummonKilled {
        attacker,
        index,
        level: 3
    }));
    assert!(facts.contains(&Fact::SummonAggression { attacker, owner }));
    assert!(!facts.iter().any(|fact| matches!(
        fact,
        Fact::MonsterKilled(_) | Fact::AttackResult { .. } | Fact::MonstersDisappeared { .. }
    )));
    assert_eq!(fight.arena.world.summon_level_at(index), None);
    assert_eq!(fight.arena.world.summon_of(owner), None);
    assert!(fight.arena.seen(fight.summon).is_none());
}

#[test]
fn a_held_shot_keeps_the_party_eligibility_from_admission() {
    let mut fight = ForeignSummon::new();
    let judges = AttackJudges {
        combatants: &Opponent,
        dice: &mut Lowest,
        pace: &mut Timing(Pace::OnTime),
    };
    let bow = game::WeaponReach::Bow;
    fight
        .arena
        .world
        .hold_swing(fight.order, (&elf(), bow), judges, &mut fight.arena.facts)
        .expect("held arrow");

    let released = fight
        .arena
        .world
        .release(
            fight.order.player,
            (Vitals::new(200, 10, 5), millis(10), bow),
            (&mut Lowest, &SameParty),
            &mut fight.arena.facts,
        )
        .expect("released")
        .expect("an attack");
    assert_eq!(released.blows[0].index, fight.index);
    assert!(matches!(released.blows[0].attack.hit, Hit::Damaged { amount: 2, .. }));
}

#[test]
fn a_held_shot_never_rebinds_a_dismissed_summon() {
    let mut fight = ForeignSummon::new();
    let judges = AttackJudges {
        combatants: &Opponent,
        dice: &mut Lowest,
        pace: &mut Timing(Pace::OnTime),
    };
    let bow = game::WeaponReach::Bow;
    fight
        .arena
        .world
        .hold_swing(fight.order, (&elf(), bow), judges, &mut fight.arena.facts)
        .expect("held arrow");
    assert!(fight.arena.world.dismiss(fight.arena.elf, &mut fight.arena.facts));
    fight.arena.call();

    assert_eq!(
        fight.arena.world.release(
            fight.order.player,
            (Vitals::new(200, 10, 5), millis(10), bow),
            (&mut Lowest, &Opponent),
            &mut fight.arena.facts,
        ),
        Err(CastRefusal::Attack(AttackRefusal::TargetDead))
    );
}

#[test]
fn a_directed_skill_checks_the_owner_before_spending_mana() {
    let mut fight = ForeignSummon::new();

    assert_eq!(
        fight.cast(hitting(SkillTarget::Enemy), &SameParty),
        Err(CastRefusal::Attack(AttackRefusal::SameParty))
    );
    assert!(
        !fight
            .arena
            .facts
            .iter()
            .any(|fact| matches!(fact, Fact::AttackResult { .. } | Fact::SummonLife { .. }))
    );
    assert!(fight.arena.facts.iter().any(
        |fact| matches!(fact, Fact::SkillCast { to, target: game::CastTarget::Monster(index), .. }
        if *to == fight.order.player && *index == fight.index)
    ));
}

#[test]
fn a_directed_skill_hits_the_creature_without_a_player_blow() {
    let mut fight = ForeignSummon::new();
    let outcome = fight.cast(hitting(SkillTarget::Enemy), &Opponent).expect("paid cast");

    assert_eq!(outcome.mana, Amount::from_units(990));
    assert!(matches!(outcome.attack.hit, Hit::Damaged { .. }));
    assert!(
        !fight
            .arena
            .facts
            .iter()
            .any(|fact| matches!(fact, Fact::PlayerBlow { .. }))
    );
}

#[test]
fn an_idle_summon_does_not_retaliate_against_a_neighbor() {
    let mut fight = ForeignSummon::new();
    let cell = fight.arena.seen(fight.summon).expect("visible summon").cell;
    fight
        .arena
        .world
        .relocate(
            fight.order.player,
            Location {
                map: MAP,
                cell,
                facing: Direction::South,
            },
            &mut fight.arena.facts,
        )
        .expect("move beside the summon");
    assert!(matches!(fight.swing(&elf(), &Opponent), Ok(Hit::Damaged { .. })));

    fight.arena.run(3_000);

    assert!(
        !fight
            .arena
            .facts
            .iter()
            .any(|fact| matches!(fact, Fact::SummonPlayerStrike { .. }))
    );
}

#[test]
fn a_summon_attacked_from_afar_retaliates_as_a_summon() {
    let mut fight = ForeignSummon::new();
    assert!(matches!(fight.swing(&elf(), &Opponent), Ok(Hit::Damaged { .. })));
    fight.arena.run(100);
    assert!(
        !fight
            .arena
            .facts
            .iter()
            .any(|fact| matches!(fact, Fact::SummonPlayerStrike { .. }))
    );

    fight.arena.run(4_000);

    assert!(
        fight
            .arena
            .facts
            .iter()
            .any(|fact| matches!(fact, Fact::SummonPlayerStrike { summon, target }
        if *summon == fight.summon && target.player == fight.order.player))
    );
}

#[test]
fn a_goblin_uses_its_own_defense_and_evasion_against_a_level_six_knight() {
    let mut knight = Attacker {
        level: 6,
        attack_rating: 67,
        ..elf()
    };
    knight.damage.left = DamageRange { min: 4, max: 7 };
    for (rolls, amount, life) in [
        (vec![(67, 0)], None, None),
        (vec![(4, 0), (1, 0), (67, 1)], Some(2), Some(96)),
        (vec![(26, 1), (4, 3), (1, 0), (67, 1)], Some(5), Some(91)),
    ] {
        let mut fight = ForeignSummon::with_map_and_goblin(&[], |kind| {
            kind.defense = 2;
            kind.evasion = 2;
        });
        let mut dice = GoblinRolls(rolls);
        let hit = fight
            .swing_with(&knight, &Opponent, &mut dice)
            .expect("an admitted swing");

        match hit {
            Hit::Missed => assert_eq!(amount, None),
            Hit::Damaged { amount: damage, .. } => assert_eq!(Some(damage), amount),
        }
        assert!(dice.0.is_empty());
        assert_eq!(fight.arena.life_reports(), life.into_iter().collect::<Vec<_>>());
        assert_eq!(
            fight
                .arena
                .facts
                .iter()
                .any(|fact| matches!(fact, Fact::SummonAggression { .. })),
            amount.is_some()
        );
    }
}

#[test]
fn a_normal_hit_for_zero_sends_only_the_attackers_result_and_still_queues_a_reaction() {
    let mut fight = ForeignSummon::new();
    let mut attacker = elf();
    attacker.damage.boosts.push(game::Boost {
        percent: 0,
        life_cost: 0,
        plain_swing_only: false,
    });

    assert!(matches!(
        fight.swing(&attacker, &Opponent),
        Ok(Hit::Damaged {
            amount: 0,
            critical: false,
            excellent: false,
            ignored_defense: false
        })
    ));
    assert!(fight.arena.life_reports().is_empty());
    assert!(
        !fight
            .arena
            .facts
            .iter()
            .any(|fact| matches!(fact, Fact::SummonAggression { .. }))
    );
    let results = fight
        .arena
        .facts
        .iter()
        .filter_map(|fact| match fact {
            Fact::AttackResult { to, target, .. } => Some((*to, *target)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(results, [(fight.order.player, fight.index)]);

    fight.arena.run(4_000);
    assert!(
        fight
            .arena
            .facts
            .iter()
            .any(|fact| matches!(fact, Fact::SummonPlayerStrike { summon, .. } if *summon == fight.summon))
    );
}

#[test]
fn only_the_attacker_and_the_summons_own_cells_control_safety() {
    let mut sheltered_owner = ForeignSummon::with_map_and_goblin(&[(HOME, SAFE)], |_| {});
    assert!(sheltered_owner.swing(&elf(), &Opponent).is_ok());
    let mut sheltered_attacker = ForeignSummon::with_map_and_goblin(&[(cell(96, 102), SAFE)], |_| {});
    assert_eq!(
        sheltered_attacker.swing(&elf(), &Opponent),
        Err(AttackRefusal::SafeZone)
    );
    let mut sheltered_summon = ForeignSummon::with_map_and_goblin(&[(cell(99, 101), SAFE)], |_| {});
    assert_eq!(sheltered_summon.swing(&elf(), &Opponent), Err(AttackRefusal::SafeZone));
}

#[test]
fn a_bound_summon_on_another_map_is_out_of_view() {
    let mut fight = ForeignSummon::new();
    fight
        .arena
        .world
        .relocate(
            fight.arena.elf,
            Location {
                map: ELSEWHERE,
                cell: HOME,
                facing: Direction::North,
            },
            &mut fight.arena.facts,
        )
        .expect("owner and summon change map");
    assert_eq!(fight.swing(&elf(), &Opponent), Err(AttackRefusal::OutOfView));
    assert!(fight.arena.world.summon_of(fight.arena.elf).is_some());
}

fn wizardry(min: u32, max: u32) -> game::Wizardry {
    game::Wizardry {
        damage: DamageRange { min, max },
        rise: 0,
        bonus: 0,
    }
}

fn magic(target: SkillTarget, base: u16, mana: u16) -> SkillKind {
    SkillKind {
        action: SkillAction::Damage(SkillDamage::Magic { base, element: None }),
        mana,
        ..hitting(target)
    }
}

#[test]
fn energy_ball_uses_the_summons_physical_defense_in_the_damage_formula() {
    for (face, damage, percent) in [(0, 4, 93), (5, 9, 85)] {
        let mut fight = ForeignSummon::with_map_and_goblin(&[], |kind| {
            kind.defense = 2;
            kind.evasion = 2;
        });
        let skill = magic(SkillTarget::Enemy, 3, 1);
        let key = skill.key.clone();
        let mut skills = SkillCatalog::default();
        skills.insert(skill).expect("energy ball");
        let attacker = Attacker {
            attack_rating: 67,
            level: 6,
            ..elf()
        };
        let caster = Caster {
            attacker: &attacker,
            wizardry: Some(wizardry(3, 7)),
            energy: 30,
            vitals: Vitals::new(200, 1000, 0),
            book: &fight.arena.book,
            skills: &skills,
            limits: LIMITS,
            shot: Ok(None),
        };
        let rolls = if damage < 5 {
            vec![(6, face), (1, 0), (67, 1)]
        } else {
            vec![(26, 1), (6, face), (1, 0), (67, 1)]
        };
        let mut dice = GoblinRolls(rolls);
        let judges = AttackJudges {
            dice: &mut dice,
            pace: &mut Timing(Pace::OnTime),
            combatants: &Opponent,
        };
        let cast = Cast {
            player: fight.order.player,
            target: fight.order.target,
            now: fight.order.now,
            skill: &key,
        };

        let outcome = fight
            .arena
            .world
            .cast(cast, &caster, judges, &mut fight.arena.facts)
            .expect("energy ball hits");

        assert!(matches!(outcome.attack.hit, Hit::Damaged { amount, .. } if amount == damage));
        assert_eq!(fight.arena.life_reports(), [percent]);
        assert!(dice.0.is_empty());
    }
}

#[test]
fn an_explicit_evil_spirit_list_accepts_a_summon_and_skips_the_life_already_killed() {
    for (face, damage) in [(0, 67), (53, 120)] {
        let mut fight = ForeignSummon::with_map_and_goblin(&[], |kind| {
            kind.defense = 2;
            kind.evasion = 2;
        });
        let skill = magic(SkillTarget::Listed { radius: 8 }, 45, 90);
        let key = skill.key.clone();
        let mut skills = SkillCatalog::default();
        skills.insert(skill).expect("evil spirit");
        let attacker = Attacker {
            attack_rating: 67,
            level: 6,
            ..elf()
        };
        let caster = Caster {
            attacker: &attacker,
            wizardry: Some(wizardry(24, 55)),
            energy: 220,
            vitals: Vitals::new(200, 1000, 0),
            book: &fight.arena.book,
            skills: &skills,
            limits: LIMITS,
            shot: Ok(None),
        };
        let cast = AreaCast {
            player: fight.order.player,
            skill: &key,
            cell: HOME,
            heading: 0,
            now: fight.order.now,
        };
        let judges = AttackJudges {
            dice: &mut Lowest,
            pace: &mut Timing(Pace::OnTime),
            combatants: &Opponent,
        };
        let announced = fight
            .arena
            .world
            .cast_area(cast, &caster, judges, &mut fight.arena.facts)
            .expect("evil spirit");
        assert_eq!(announced.mana, Amount::from_units(910));
        let targets = [Some(fight.order.target); 2];
        let list = game::AreaList {
            player: fight.order.player,
            skill: &key,
            targets: &targets,
            now: fight.order.now,
        };
        let mut dice = GoblinRolls(vec![(26, 1), (54, face), (1, 0), (67, 1)]);

        let blows = fight
            .arena
            .world
            .area_hits(list, &caster, (&mut dice, &Opponent), &mut fight.arena.facts)
            .expect("list resolves");

        assert_eq!(blows.len(), 1);
        assert!(matches!(blows[0].attack.hit, Hit::Damaged { amount, .. } if amount == damage));
        assert!(dice.0.is_empty());
    }
}

#[test]
fn automatic_area_requires_the_mode_that_includes_players_to_choose_a_summon() {
    for (mode, included) in [
        (AutomaticAreaTargets::MonstersOnly, false),
        (AutomaticAreaTargets::MonstersAndPlayers, true),
    ] {
        let mut fight = ForeignSummon::new();
        fight.arena.world.set_versus_rules(Some(VersusRules {
            minimum_level: NonZeroU16::MIN.saturating_add(5),
            automatic_area_targets: mode,
        }));
        let skill = hitting(SkillTarget::Around { radius: 3 });
        let key = skill.key.clone();
        let mut skills = SkillCatalog::default();
        skills.insert(skill).expect("area skill");
        let attacker = elf();
        let caster = Caster {
            attacker: &attacker,
            wizardry: None,
            energy: 0,
            vitals: Vitals::new(200, 1000, 0),
            book: &fight.arena.book,
            skills: &skills,
            limits: LIMITS,
            shot: Ok(None),
        };
        let cast = AreaCast {
            player: fight.order.player,
            skill: &key,
            cell: HOME,
            heading: 0,
            now: fight.order.now,
        };
        let judges = AttackJudges {
            dice: &mut Lowest,
            pace: &mut Timing(Pace::OnTime),
            combatants: &Opponent,
        };

        fight
            .arena
            .world
            .cast_area(cast, &caster, judges, &mut fight.arena.facts)
            .expect("area cast");

        assert_eq!(!fight.arena.life_reports().is_empty(), included);
    }
}

#[test]
fn attacking_a_foreign_summon_does_not_send_the_attackers_summon_after_it() {
    let mut fight = ForeignSummon::new();
    let attacker = fight.order.player;
    let own_summon = match fight.arena.cast(attacker, GOBLIN).expect("second summon") {
        SummonOutcome::Arrived { summon, .. } => summon,
        SummonOutcome::Dismissed => panic!("the attacker had no summon"),
    };
    assert!(fight.swing(&elf(), &Opponent).is_ok());
    fight.arena.run(4_000);

    assert!(
        !fight
            .arena
            .facts
            .iter()
            .any(|fact| matches!(fact, Fact::SummonStrike { summon, .. } if *summon == own_summon))
    );
}

#[test]
fn a_held_shot_rechecks_reach_before_hurting_the_summon() {
    let mut fight = ForeignSummon::new();
    let judges = AttackJudges {
        combatants: &Opponent,
        dice: &mut Lowest,
        pace: &mut Timing(Pace::OnTime),
    };
    let bow = game::WeaponReach::Bow;
    fight
        .arena
        .world
        .hold_swing(fight.order, (&elf(), bow), judges, &mut fight.arena.facts)
        .expect("admitted in reach");
    let route = game::Path {
        from: cell(96, 102),
        steps: vec![Direction::West; 7],
        facing: Direction::West,
    };
    fight
        .arena
        .world
        .walk(fight.order.player, route, Duration::ZERO, &mut fight.arena.facts);
    fight.arena.run(100);

    assert_eq!(
        fight.arena.world.release(
            fight.order.player,
            (Vitals::new(200, 10, 5), millis(100), bow),
            (&mut Lowest, &Opponent),
            &mut fight.arena.facts,
        ),
        Err(CastRefusal::Attack(AttackRefusal::OutOfRange))
    );
    assert!(fight.arena.life_reports().is_empty());
}

struct UnderageOwner;

impl Combatants for UnderageOwner {
    fn defense(&self, player: PlayerId) -> Option<PlayerDefense> {
        Opponent
            .defense(player)
            .map(|defense| PlayerDefense { level: 5, ..defense })
    }

    fn same_party(&self, _: PlayerId, _: PlayerId) -> bool {
        false
    }
}

#[test]
fn a_summons_owner_must_also_reach_the_minimum_pvp_level() {
    let mut fight = ForeignSummon::new();

    assert_eq!(fight.swing(&elf(), &UnderageOwner), Err(AttackRefusal::LevelTooLow));
}

#[test]
fn a_missed_directed_cast_reports_the_result_before_the_echo_only_to_the_attacker() {
    let mut fight = ForeignSummon::with_map_and_goblin(&[], |kind| kind.evasion = 2);
    let cast = fight
        .cast(hitting(SkillTarget::Enemy), &Opponent)
        .expect("admitted skill");

    assert_eq!(cast.attack.hit, Hit::Missed);
    let facts = &fight.arena.facts;
    let result = facts
        .iter()
        .position(|fact| {
            *fact
                == Fact::AttackResult {
                    to: fight.order.player,
                    target: fight.index,
                    hit: Hit::Missed,
                }
        })
        .expect("attacker result");
    let echoes = facts
        .iter()
        .enumerate()
        .filter_map(|(index, fact)| match fact {
            Fact::SkillCast { to, .. } => {
                assert!(index > result);
                Some(*to)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    for observer in [fight.order.player, fight.arena.elf, fight.witness] {
        assert!(echoes.contains(&observer));
    }
    assert_eq!(
        facts
            .iter()
            .filter(|fact| matches!(fact, Fact::AttackResult { .. }))
            .count(),
        1
    );
    assert!(
        !facts
            .iter()
            .any(|fact| matches!(fact, Fact::SummonAggression { .. } | Fact::SummonLife { .. }))
    );
}

#[test]
fn a_busy_summon_does_not_replace_its_quarry_when_a_player_hits_it() {
    let (mut arena, summon, quarry) = fighting_summon(&[]);
    enable_pvp(&mut arena);
    point_at_opponent(&mut arena, quarry);
    arena.run(1_000);
    let other = enter(&mut arena.world, "Other", MAP, cell(96, 102), &mut arena.facts);
    let index = arena.seen(summon).expect("visible summon").index;
    let target = arena.world.target_at(other, index).expect("bound summon");
    let order = AttackOrder {
        player: other,
        target,
        action: 120,
        facing: Direction::South,
        now: millis(arena.now),
    };
    arena.facts.clear();
    let judges = AttackJudges {
        combatants: &Opponent,
        dice: &mut Lowest,
        pace: &mut Timing(Pace::OnTime),
    };
    assert!(arena.world.attack(order, &elf(), judges, &mut arena.facts).is_ok());

    arena.run(3_000);

    let strikes = arena
        .facts
        .iter()
        .filter_map(|fact| match fact {
            Fact::SummonPlayerStrike {
                summon: striker,
                target,
            } if *striker == summon => Some(*target),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(!strikes.is_empty());
    assert!(strikes.iter().all(|&target| target == quarry));
}

#[test]
fn a_bound_summon_dies_for_queued_attacks_as_soon_as_its_owner_leaves_or_falls() {
    for fell in [false, true] {
        let mut fight = ForeignSummon::new();
        let owner = fight.arena.elf;
        if fell {
            fight.arena.world.set_fallen(owner, true);
        } else {
            fight.arena.world.set_connected(owner, false);
        }

        assert_eq!(fight.swing(&elf(), &Opponent), Err(AttackRefusal::TargetDead));
    }
}
