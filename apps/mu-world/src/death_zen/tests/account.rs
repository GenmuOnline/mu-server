use game::{DeathRules, LevelTier, LevelTiers, MapNumber, Reputation};

use super::super::account::{DeathAccount, DeathCharge, MainVaultUnread, ReadVaults};
use super::*;

const PERDONS: &str = "MUna.on_death_zen_loss(function() return 0, {} end)";
const RAISES_IN_PLAY: &str =
    "MUna.on_death_zen_loss(function(death) if death.level > 1 then error('asked') end return 0 end)";

#[tokio::test]
async fn a_backpack_too_large_for_a_rule_is_charged_from_the_whole_balance() {
    let balances = [(0, 50_000), (1, 0), (2, 0), (3, 0)];
    let (warnings, _subscriber) = capture(MODULE);

    let charge = rule(PERDONS)
        .charge(&main_rules(), account(10_000_000_000, Some(&balances)))
        .await;

    assert_eq!(charge, Ok(taken(100_000_000, &[(0, 500), (1, 0), (2, 0), (3, 0)])));
    let warnings = warnings.lock().unwrap();
    assert!(
        warnings[0].contains("a balance is too large for the rule"),
        "{warnings:?}"
    );
    assert!(!warnings[0].contains("10000000000"), "{warnings:?}");
    assert!(!warnings[0].contains("50000"), "{warnings:?}");
}

#[tokio::test]
async fn a_vault_too_large_for_a_rule_keeps_the_configured_backpack_and_main_losses() {
    let balances = [(0, 6_000_000_000), (1, 5_000_000_000), (2, 0), (3, 0)];

    let charge = rule(PERDONS)
        .charge(&main_rules(), account(10_000, Some(&balances)))
        .await;

    assert_eq!(charge, Ok(taken(100, &[(0, 60_000_000), (1, 0), (2, 0), (3, 0)])));
}

#[tokio::test]
async fn a_whole_account_that_fits_is_decided_by_the_rule() {
    let balances = [(0, 50_000), (1, 0), (2, 7_000), (3, 0)];

    let charge = rule(SEVEN)
        .charge(&main_rules(), account(10_000, Some(&balances)))
        .await;

    assert_eq!(charge, Ok(taken(7, &[(0, 500), (1, 0), (2, 0), (3, 0)])));
}

#[tokio::test]
async fn nothing_is_charged_or_asked_until_a_due_main_vault_is_read() {
    let without_main = [(1, 0), (2, 0), (3, 0)];
    let repeated = [(0, 50_000), (0, 50_000)];
    let read = [(0, 50_000), (1, 0), (2, 0), (3, 0)];
    for losses in [
        rule(RAISES_IN_PLAY),
        DeathZen::prepare(None, &scripts(), None, 3).unwrap(),
    ] {
        let (warnings, _subscriber) = capture(MODULE);

        for balances in [None, Some(&without_main[..]), Some(&repeated[..])] {
            let charge = losses.charge(&main_rules(), account(10_000, balances)).await;
            assert_eq!(charge, Err(MainVaultUnread));
        }
        assert_eq!(*warnings.lock().unwrap(), Vec::<String>::new());

        let charge = losses.charge(&main_rules(), account(10_000, Some(&read))).await;
        assert_eq!(charge, Ok(taken(100, &[(0, 500), (1, 0), (2, 0), (3, 0)])));
    }
}

#[tokio::test]
async fn a_failed_read_does_not_stop_a_world_that_takes_nothing_from_the_main_vault() {
    let (warnings, _subscriber) = capture(MODULE);

    let charge = rule(PERDONS).charge(&flat_rules(1), account(10_000, None)).await;

    assert_eq!(charge, Ok(taken(100, &[])));
    let warnings = warnings.lock().unwrap();
    assert!(warnings[0].contains("the vaults could not be read"), "{warnings:?}");
}

#[test]
fn vaults_are_read_only_when_a_rule_or_the_profile_needs_them() {
    let plain = DeathZen::prepare(None, &scripts(), None, 3).unwrap();
    let main = main_rules();
    let none = flat_rules(1);

    let read = |losses: &DeathZen, rules: &DeathRules| losses.vaults_to_read(rules.penalty(Reputation::Commoner), 50);

    assert_eq!(read(&plain, &none), None);
    assert_eq!(read(&plain, &main), Some(0..=0));
    assert_eq!(read(&rule(PERDONS), &none), Some(0..=3));
}

fn main_rules() -> DeathRules {
    let mut rules = flat_rules(1);
    let one = LevelTiers::new(vec![LevelTier {
        from_level: 1,
        percent: 1,
    }])
    .unwrap();
    for rank in &mut rules.ranks {
        rank.main_vault_zen = one.clone();
    }
    rules
}

fn account(carried: u64, balances: Option<&[(u16, u64)]>) -> DeathAccount<'_> {
    DeathAccount {
        level: 50,
        reputation: Reputation::Commoner,
        map: MapNumber(0),
        carried,
        vaults: balances.map(|balances| ReadVaults { selected: 2, balances }),
    }
}

fn taken(carried: u64, vaults: &[(u16, u64)]) -> DeathCharge {
    DeathCharge {
        carried,
        vaults: vaults.to_vec(),
    }
}

#[tokio::test]
async fn the_default_death_only_charges_the_backpack_without_reading_a_vault() {
    let plain = DeathZen::prepare(None, &scripts(), None, 3).unwrap();
    let (warnings, _subscriber) = capture(MODULE);

    let charge = plain.charge(&flat_rules(1), account(10_000, None)).await;

    assert_eq!(charge, Ok(taken(100, &[])));
    assert!(warnings.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_missing_script_preserves_the_profiles_main_vault_charge() {
    let rules = main_rules();
    let config = settings(PathBuf::from("no-such-rule.luau"));
    let missing = DeathZen::prepare(Some(&config), &scripts(), Some(&rules), 3).unwrap();

    let charge = missing.charge(&rules, account(10_000, Some(&[(0, 50_000)]))).await;

    assert_eq!(charge, Ok(taken(100, &[(0, 500)])));
    assert_eq!(
        missing.vaults_to_read(rules.penalty(Reputation::Commoner), 50),
        Some(0..=0)
    );
}

#[tokio::test]
async fn a_selection_from_another_world_does_not_designate_any_local_vault() {
    let by_selection = rule(
        "MUna.on_death_zen_loss(function(death)
            for _, vault in ipairs(death.vaults) do
                if vault.selected then return 0, { [vault.position] = vault.zen } end
            end
            return if death.carried_zen < 17 then death.carried_zen else 17, {}
        end)",
    );
    let mut player = account(10_000, None);
    player.vaults = Some(ReadVaults {
        selected: 4,
        balances: &[(0, 50_000), (1, 500), (2, 7_000), (3, 1_000)],
    });

    let charge = by_selection.charge(&main_rules(), player).await;

    assert_eq!(charge, Ok(taken(17, &[(0, 0), (1, 0), (2, 0), (3, 0)])));
}
