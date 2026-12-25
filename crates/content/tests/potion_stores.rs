use std::error::Error;
use std::path::Path;

use game::ammunition::{Weapon, plan_shot};
use game::items::ItemKey;
use game::{Direction, Npc, NpcKind};

// Displayed slot, catalog key, level, units, raw price and charged price.
type Offer = (u8, &'static str, u8, u8, u32, u32);

// MuServer shop5.txt.
const AMY: [Offer; 13] = [
    (0, "apple", 0, 1, 20, 20),
    (2, "small_healing_potion", 0, 1, 83, 83),
    (3, "healing_potion", 0, 1, 333, 330),
    (4, "large_healing_potion", 0, 1, 750, 750),
    (5, "small_mana_potion", 0, 1, 83, 83),
    (6, "mana_potion", 0, 1, 333, 330),
    (7, "large_mana_potion", 0, 1, 750, 750),
    (10, "small_healing_potion_11", 0, 255, 21165, 21100),
    (11, "healing_potion_11", 0, 255, 84915, 84900),
    (12, "large_healing_potion_11", 0, 255, 191250, 191200),
    (13, "small_mana_potion_11", 0, 255, 21165, 21100),
    (14, "mana_potion_11", 0, 255, 84915, 84900),
    (15, "large_mana_potion_11", 0, 255, 191250, 191200),
];

// MuServer shop9.txt.
const CRAFTSMAN: [Offer; 8] = [
    (0, "apple", 0, 1, 20, 20),
    (2, "small_healing_potion_11", 0, 255, 21165, 21100),
    (3, "healing_potion_11", 0, 255, 84915, 84900),
    (4, "large_healing_potion_11", 0, 255, 191250, 191200),
    (5, "small_mana_potion_11", 0, 255, 21165, 21100),
    (6, "mana_potion_11", 0, 255, 84915, 84900),
    (7, "large_mana_potion_11", 0, 255, 191250, 191200),
    (15, "arrow_plus_4", 0, 255, 70, 70),
];

type Listed = (u8, String, u8, u8, u32, u32);

fn season_one() -> Result<content::Generation, content::ContentError> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    content::load_for_database(&folder, "repack-1.02i", None, None).map(|server| server.generation)
}

fn offers(generation: &content::Generation, shop: &str) -> Vec<Listed> {
    let entries = generation.shops.get(shop).into_iter().flat_map(|shop| &shop.entries);
    entries
        .map(|(slot, entry)| {
            let item = &entry.item;
            assert!(item.options.is_empty(), "{shop} slot {slot}");
            let key = item.definition.0.clone();
            (
                *slot,
                key,
                item.level,
                item.durability,
                entry.raw_price,
                entry.buy_price,
            )
        })
        .collect()
}

fn expected(offers: &[Offer]) -> Vec<Listed> {
    offers
        .iter()
        .map(|&(slot, key, level, units, raw, buy)| (slot, key.to_owned(), level, units, raw, buy))
        .collect()
}

fn shopkeeper(npc: &Npc) -> (u8, u8, u8, u16, Direction, &str) {
    let shop = match &npc.kind {
        NpcKind::Shop(shop) => shop.as_str(),
        _ => "",
    };
    (npc.map.0, npc.cell.x, npc.cell.y, npc.class, npc.facing, shop)
}

#[test]
fn the_potion_sellers_offer_the_muserver_stock() -> Result<(), Box<dyn Error>> {
    let generation = season_one()?;
    assert_eq!(offers(&generation, "lorencia_potions"), expected(&AMY));
    assert_eq!(offers(&generation, "noria_craftsman"), expected(&CRAFTSMAN));
    Ok(())
}

#[test]
fn each_seller_stands_where_the_muserver_spawns_it() -> Result<(), Box<dyn Error>> {
    let generation = season_one()?;
    let keepers: Vec<_> = generation.npcs.iter().map(shopkeeper).collect();
    for keeper in [
        (0, 127, 86, 253, Direction::NorthEast, "lorencia_potions"),
        (3, 195, 124, 243, Direction::NorthEast, "noria_craftsman"),
    ] {
        assert!(keepers.contains(&keeper), "{keeper:?} in {keepers:?}");
    }
    Ok(())
}

#[test]
fn the_other_shops_keep_their_stock_and_sell_no_potions() -> Result<(), Box<dyn Error>> {
    let generation = season_one()?;
    let kept = [(0, "kris", 0, 20, 245, 240), (1, "small_axe", 0, 18, 84, 84)];
    assert_eq!(offers(&generation, "lorencia"), expected(&kept));
    assert_eq!(offers(&generation, "noria"), expected(&kept));
    Ok(())
}

// The client byte level each sold key must show: group, number and level.
#[test]
fn every_item_sold_keeps_its_client_level_and_can_be_consumed() -> Result<(), Box<dyn Error>> {
    let generation = season_one()?;
    let rules = generation.game_rules().recovery.as_ref().ok_or("no recovery rules")?;
    let catalog = generation.items();
    for (number, key) in [
        (1, "small_healing_potion"),
        (2, "healing_potion"),
        (3, "large_healing_potion"),
        (4, "small_mana_potion"),
        (5, "mana_potion"),
        (6, "large_mana_potion"),
    ] {
        let leveled = ItemKey(format!("{key}_11"));
        assert_eq!(
            catalog.from_client(14, number, 11).map(|item| &item.key),
            Some(&leveled)
        );
        assert_eq!(rules.potions.get(&leveled), rules.potions.get(&ItemKey(key.to_owned())));
        assert!(rules.potions.contains_key(&leveled), "{key}");
    }
    let bow = catalog.get("short_bow").ok_or("no bow")?;
    let arrows = catalog.from_client(4, 15, 4).ok_or("no +4 arrows")?;
    let held = |definition, units| Some(Weapon { definition, units });
    let shot = plan_shot(held(arrows, 255), held(bow, 20))?.ok_or("no shot")?;
    assert_eq!((shot.slot, shot.remaining), (0, 254));
    Ok(())
}
