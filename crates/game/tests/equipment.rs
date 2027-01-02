use game::ClassKey;
use game::inventory::equipment::{EquipmentError, EquipmentItem, Wearer, validate_equipment};
use game::items::{ClassRequirement, ClientItem, EquipKind, ItemDefinition, ItemInstance, ItemKey, Requirements};

fn item(key: &str, kind: EquipKind, class: &ClassKey) -> (ItemDefinition, ItemInstance) {
    let key = ItemKey(key.into());
    let instance = ItemInstance {
        definition: key.clone(),
        level: 0,
        durability: 10,
        options: Default::default(),
    };
    let definition = ItemDefinition {
        key,
        client: ClientItem {
            group: 0,
            number: 0,
            level: None,
        },
        size: [1, 1],
        durability: 10,
        base_level: 1,
        requirements: Requirements::default(),
        classes: vec![ClassRequirement {
            key: class.clone(),
            promoted: false,
        }],
        equip: Some(kind),
        weapon: None,
        defense: None,
        blocking: 0,
        max_level: 15,
        upgrade_profile: None,
        options: Default::default(),
        resistance: [0; 4],
        skill: None,
    };
    (definition, instance)
}

fn equipment_item(pair: &(ItemDefinition, ItemInstance)) -> Option<EquipmentItem<'_>> {
    Some(EquipmentItem {
        definition: &pair.0,
        instance: &pair.1,
    })
}

fn wearer(class: &ClassKey) -> Wearer<'_> {
    Wearer {
        class,
        promoted: false,
        stats: Requirements {
            level: 1,
            strength: 22,
            agility: 25,
            vitality: 20,
            energy: 15,
            command: 0,
        },
    }
}

#[test]
fn an_elf_can_wear_a_bow_with_arrows() {
    let elf = ClassKey("fairy_elf".into());
    let arrows = item("arrows", EquipKind::Arrow, &elf);
    let bow = item("bow", EquipKind::Bow, &elf);
    let mut equipment = [None; 12];
    equipment[0] = equipment_item(&arrows);
    equipment[1] = equipment_item(&bow);

    validate_equipment(&equipment, &wearer(&elf)).unwrap();
}

#[test]
fn a_bow_cannot_share_hands_with_a_knife() {
    let elf = ClassKey("fairy_elf".into());
    let kris = item("kris", EquipKind::OneHand, &elf);
    let bow = item("bow", EquipKind::Bow, &elf);
    let mut equipment = [None; 12];
    equipment[0] = equipment_item(&kris);
    equipment[1] = equipment_item(&bow);

    assert_eq!(
        validate_equipment(&equipment, &wearer(&elf)),
        Err(EquipmentError::IncompatibleHands)
    );
}

#[test]
fn a_wizard_cannot_wear_a_second_weapon() {
    let wizard = ClassKey("dark_wizard".into());
    let kris = item("kris", EquipKind::OneHand, &wizard);
    let mut equipment = [None; 12];
    equipment[1] = equipment_item(&kris);

    assert_eq!(
        validate_equipment(&equipment, &wearer(&wizard)),
        Err(EquipmentError::WrongSlot(1))
    );
}

#[test]
fn wings_for_a_promoted_knight_require_promotion() {
    let knight = ClassKey("dark_knight".into());
    let mut wings = item("wings_of_dragon", EquipKind::Wings, &knight);
    wings.0.classes[0].promoted = true;
    let mut equipment = [None; 12];
    equipment[7] = equipment_item(&wings);

    assert_eq!(
        validate_equipment(&equipment, &wearer(&knight)),
        Err(EquipmentError::WrongClass(7))
    );
}

#[test]
fn a_dark_lord_under_the_command_requirement_cannot_wear_a_raven() {
    let lord = ClassKey("dark_lord".into());
    let mut raven = item("dark_raven", EquipKind::Raven, &lord);
    raven.0.requirements.command = 185;
    let mut equipment = [None; 12];
    equipment[1] = equipment_item(&raven);

    assert_eq!(
        validate_equipment(&equipment, &wearer(&lord)),
        Err(EquipmentError::UnmetRequirements(1))
    );
}

#[test]
fn a_raven_without_life_cannot_be_equipped() {
    let lord = ClassKey("dark_lord".into());
    let mut raven = item("dark_raven", EquipKind::Raven, &lord);
    raven.1.durability = 0;
    let mut equipment = [None; 12];
    equipment[1] = equipment_item(&raven);

    assert_eq!(
        validate_equipment(&equipment, &wearer(&lord)),
        Err(EquipmentError::CompanionWithoutLife(1))
    );
}
