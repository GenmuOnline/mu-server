use game::ClassKey;
use game::inventory::equipment::{EquipmentError, EquipmentItem, Wearer};
use game::inventory::movement::{ItemMove, MoveError, PositionedItem, plan_item_move};
use game::inventory::{CharacterSlot, Grid, Inventory, InventoryError, Position, Size};
use game::items::{ClassRequirement, ClientItem, EquipKind, ItemDefinition, ItemInstance, ItemKey, Requirements};

struct Fixture {
    class: ClassKey,
    definition: ItemDefinition,
    instance: ItemInstance,
}

impl Fixture {
    fn kris() -> Self {
        let class = ClassKey("fairy_elf".into());
        let key = ItemKey("kris".into());
        let definition = ItemDefinition {
            key: key.clone(),
            client: ClientItem {
                group: 0,
                number: 0,
                level: None,
            },
            size: [1, 2],
            durability: 10,
            base_level: 1,
            requirements: Requirements::default(),
            classes: vec![ClassRequirement {
                key: class.clone(),
                promoted: false,
            }],
            equip: Some(EquipKind::OneHand),
            weapon: None,
            defense: None,
            blocking: 0,
            max_level: 15,
            upgrade_profile: None,
            options: Default::default(),
            resistance: [0; 4],
            skill: None,
        };
        let instance = ItemInstance {
            definition: key,
            level: 0,
            durability: 10,
            options: Default::default(),
        };
        Self {
            class,
            definition,
            instance,
        }
    }

    fn arrows() -> Self {
        let mut arrows = Self::kris();
        arrows.definition.key = ItemKey("arrows".into());
        arrows.definition.client.group = 4;
        arrows.definition.client.number = 15;
        arrows.definition.equip = Some(EquipKind::Arrow);
        arrows.definition.size = [1, 1];
        arrows.instance.definition = arrows.definition.key.clone();
        arrows
    }

    fn wearer(&self) -> Wearer<'_> {
        Wearer {
            class: &self.class,
            promoted: false,
            stats: Requirements {
                level: 1,
                ..Requirements::default()
            },
        }
    }

    fn positioned_item(&self, id: u8) -> PositionedItem<'_, u8> {
        PositionedItem {
            id,
            item: EquipmentItem {
                definition: &self.definition,
                instance: &self.instance,
            },
        }
    }

    fn backpack(&self) -> Result<Inventory<u8>, InventoryError> {
        Inventory::from_rows(
            Grid::backpack(),
            [(
                1,
                Position { x: 0, y: 0 },
                Size {
                    width: self.definition.size[0],
                    height: self.definition.size[1],
                },
            )],
        )
    }
}

#[test]
fn moving_down_over_the_original_footprint_preserves_the_identity() {
    let kris = Fixture::kris();
    let backpack = kris.backpack().unwrap();
    let from = CharacterSlot::Backpack(0);
    let to = CharacterSlot::Backpack(8);
    let pending = plan_item_move(&backpack, &kris.wearer(), false, ItemMove { from, to }, |slot| {
        (slot == from).then(|| kris.positioned_item(1))
    })
    .unwrap();

    assert_eq!(pending.moved, 1);
    assert_eq!(pending.backpack.get(1).unwrap().0, Position { x: 0, y: 1 });
    assert_eq!(backpack.get(1).unwrap().0, Position { x: 0, y: 0 });
}

#[test]
fn a_move_to_an_occupied_anchor_preserves_both_arrow_stacks() {
    let arrows = Fixture::arrows();
    let mut backpack = arrows.backpack().unwrap();
    let second = Position { x: 1, y: 0 };
    backpack.place(2, second, Size { width: 1, height: 1 }).unwrap();
    let from = CharacterSlot::Backpack(0);
    let to = CharacterSlot::Backpack(1);
    let result = plan_item_move(&backpack, &arrows.wearer(), false, ItemMove { from, to }, |slot| {
        if slot == from {
            Some(arrows.positioned_item(1))
        } else {
            (slot == to).then(|| arrows.positioned_item(2))
        }
    });

    assert!(matches!(result, Err(MoveError::OccupiedDestination)));
    assert_eq!(backpack.get(1).unwrap().0, Position { x: 0, y: 0 });
    assert_eq!(backpack.get(2).unwrap().0, second);
}

#[test]
fn a_move_to_a_covered_cell_is_refused_even_when_the_anchor_is_empty() {
    let kris = Fixture::kris();
    let mut backpack = kris.backpack().unwrap();
    backpack
        .place(2, Position { x: 1, y: 0 }, Size { width: 1, height: 2 })
        .unwrap();
    let from = CharacterSlot::Backpack(0);
    let to = CharacterSlot::Backpack(9);
    let result = plan_item_move(&backpack, &kris.wearer(), false, ItemMove { from, to }, |slot| {
        (slot == from).then(|| kris.positioned_item(1))
    });

    assert!(matches!(result, Err(MoveError::Backpack(InventoryError::Overlap))));
}

#[test]
fn a_locked_character_cannot_equip_arrows() {
    let arrows = Fixture::arrows();
    let backpack = arrows.backpack().unwrap();
    let from = CharacterSlot::Backpack(0);
    let to = CharacterSlot::Equipment(0);
    let result = plan_item_move(&backpack, &arrows.wearer(), true, ItemMove { from, to }, |slot| {
        (slot == from).then(|| arrows.positioned_item(1))
    });

    assert!(matches!(result, Err(MoveError::Locked)));
    assert_eq!(backpack.len(), 1);
}

#[test]
fn a_move_cannot_equip_a_knife_beside_an_existing_bow() {
    let kris = Fixture::kris();
    let mut bow = Fixture::kris();
    bow.definition.equip = Some(EquipKind::Bow);
    let backpack = kris.backpack().unwrap();
    let from = CharacterSlot::Backpack(0);
    let to = CharacterSlot::Equipment(0);
    let result = plan_item_move(&backpack, &kris.wearer(), false, ItemMove { from, to }, |slot| {
        if slot == from {
            Some(kris.positioned_item(1))
        } else {
            (slot == CharacterSlot::Equipment(1)).then(|| bow.positioned_item(2))
        }
    });

    assert!(matches!(
        result,
        Err(MoveError::Equipment(EquipmentError::IncompatibleHands))
    ));
    assert_eq!(backpack.len(), 1);
}

#[test]
fn equipping_and_unequipping_keep_one_item_with_the_same_footprint() {
    let kris = Fixture::kris();
    let backpack = kris.backpack().unwrap();
    let from = CharacterSlot::Backpack(0);
    let to = CharacterSlot::Equipment(0);
    let equipped = plan_item_move(&backpack, &kris.wearer(), false, ItemMove { from, to }, |slot| {
        (slot == from).then(|| kris.positioned_item(1))
    })
    .unwrap();
    assert!(equipped.backpack.is_empty());

    let from = to;
    let to = CharacterSlot::Backpack(63);
    let result = plan_item_move(
        &equipped.backpack,
        &kris.wearer(),
        false,
        ItemMove { from, to },
        |slot| (slot == from).then(|| kris.positioned_item(1)),
    );
    assert!(matches!(result, Err(MoveError::Backpack(InventoryError::OutOfBounds))));

    let to = CharacterSlot::Backpack(55);
    let unequipped = plan_item_move(
        &equipped.backpack,
        &kris.wearer(),
        false,
        ItemMove { from, to },
        |slot| (slot == from).then(|| kris.positioned_item(1)),
    )
    .unwrap();
    assert_eq!(unequipped.moved, 1);
    assert_eq!(
        unequipped.backpack.get(1),
        Some((Position { x: 7, y: 6 }, Size { width: 1, height: 2 }))
    );
}
