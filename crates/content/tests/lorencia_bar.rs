use std::error::Error;
use std::path::Path;

use game::{Cell, Direction, MapNumber, NpcKind};

#[test]
fn the_bar_sells_the_potion_girls_stock_and_both_arrows() -> Result<(), Box<dyn Error>> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_database(&folder, "repack-1.02i", None, None).map(|server| server.generation)?;
    let stock = |shop: &str| -> Vec<_> {
        let entries = generation.shops.get(shop).into_iter().flat_map(|shop| &shop.entries);
        entries
            .map(|(slot, entry)| (*slot, entry.item.clone(), entry.raw_price, entry.buy_price))
            .collect()
    };
    let (bar, girl) = (stock("lorencia_bar"), stock("lorencia_potions"));
    assert_eq!(bar.len(), girl.len() + 2);
    assert_eq!(bar[..girl.len()], girl[..]);
    let arrows: Vec<_> = bar[girl.len()..]
        .iter()
        .map(|(slot, item, raw, buy)| (*slot, item.definition.0.as_str(), item.durability, *raw, *buy))
        .collect();
    assert_eq!(arrows, [(28, "arrow", 255, 70, 70), (29, "arrow_plus_4", 255, 70, 70)]);

    // The original cell (123, 135) is blocked in the bundled terrain.
    let terrain = &generation.maps[&MapNumber(0)].terrain;
    assert!(!terrain.can_walk(Cell { x: 123, y: 135 }));
    let lumen = generation
        .npcs
        .iter()
        .find(|npc| npc.class == 255)
        .ok_or("no barmaid")?;
    assert_eq!((lumen.cell, lumen.facing), (Cell { x: 123, y: 133 }, Direction::North));
    assert!(matches!(&lumen.kind, NpcKind::Shop(shop) if shop == "lorencia_bar"));
    Ok(())
}
