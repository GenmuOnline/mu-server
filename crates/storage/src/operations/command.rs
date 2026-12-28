use super::{InventoryChange, InventoryOperation, ItemPosition, vault_zen};
use crate::{AccountId, CharacterId, DeathWrite, ItemSlot, SaveVersion, StorageError, StoredItemOption};

pub(super) fn owners(operation: &InventoryOperation) -> Vec<i64> {
    let mut owners = Vec::new();
    for change in &operation.changes {
        match change {
            InventoryChange::CheckVersion { character, .. }
            | InventoryChange::AdvanceVersion { character, .. }
            | InventoryChange::SaveDeath { character, .. } => {
                owners.push(character.0);
            }
            InventoryChange::CheckItem(item) => owners.push(item.at.character.0),
            InventoryChange::Move(movement) => owners.extend([movement.from.character.0, movement.to.character.0]),
            InventoryChange::Create { character, .. } => owners.push(character.0),
            InventoryChange::Destroy { at, .. } => owners.push(at.character.0),
            InventoryChange::Modify(modification) => owners.push(modification.at.character.0),
            InventoryChange::LearnSkill { at, .. } => owners.push(at.character.0),
            InventoryChange::SetZen(balance) => owners.push(balance.character.0),
            InventoryChange::SetVaultZen(change) => owners.push(change.character.0),
        }
    }
    owners.sort_unstable();
    owners.dedup();
    owners
}

pub(super) fn encode(operation: &InventoryOperation) -> Result<Vec<u8>, StorageError> {
    if operation.id.0.get_version_num() != 7 || operation.changes.is_empty() {
        return Err(StorageError::Failed(
            "inventory_operation: requires an operation UUIDv7 and at least one change".into(),
        ));
    }
    let mut command = vec![1]; // The persisted format must survive retries after an upgrade.
    count(&mut command, operation.changes.len())?;
    for change in &operation.changes {
        encode_change(&mut command, change)?;
    }
    Ok(command)
}

fn encode_change(command: &mut Vec<u8>, change: &InventoryChange) -> Result<(), StorageError> {
    match change {
        InventoryChange::CheckVersion {
            character,
            account,
            expected,
        } => version(command, 5, *character, *account, *expected),
        InventoryChange::AdvanceVersion {
            character,
            account,
            expected,
        } => version(command, 7, *character, *account, *expected),
        InventoryChange::CheckItem(item) => encode_expectation(command, item)?,
        InventoryChange::Move(movement) => {
            command.push(0);
            command.extend(movement.id.0.as_bytes());
            position(command, movement.from);
            position(command, movement.to);
        }
        InventoryChange::Create { character, item } => {
            command.push(1);
            position(
                command,
                ItemPosition {
                    character: *character,
                    slot: item.slot,
                },
            );
            string(command, &item.definition)?;
            attributes(command, item.level, item.durability, &item.options)?;
        }
        InventoryChange::Destroy { id, at } => {
            command.push(2);
            command.extend(id.0.as_bytes());
            position(command, *at);
        }
        InventoryChange::Modify(modification) => {
            command.push(3);
            command.extend(modification.id.0.as_bytes());
            position(command, modification.at);
            for item in [&modification.expected, &modification.attributes] {
                attributes(command, item.level, item.durability, &item.options)?;
            }
        }
        InventoryChange::SetZen(balance) => {
            command.push(4);
            command.extend(balance.character.0.to_be_bytes());
            command.extend(balance.expected.to_be_bytes());
            command.extend(balance.balance.to_be_bytes());
        }
        InventoryChange::SetVaultZen(change) => vault_zen::encode(command, change)?,
        InventoryChange::SaveDeath { character, save } => encode_death_save(command, *character, *save),
        InventoryChange::LearnSkill { id, at, skill } => {
            command.push(9);
            command.extend(id.0.as_bytes());
            position(command, *at);
            string(command, &skill.key)?;
            command.extend([skill.position, skill.level]);
        }
    }
    Ok(())
}

fn encode_death_save(command: &mut Vec<u8>, character: CharacterId, write: DeathWrite) {
    version(command, 13, character, write.account, write.expected);
    let save = write.save;
    let position = save.position;
    command.extend([position.map_number, position.x, position.y, position.facing_direction]);
    command.extend(save.level.to_be_bytes());
    command.extend(save.condition.health.to_bits().to_be_bytes());
    command.extend(save.condition.mana.to_bits().to_be_bytes());
    command.push(u8::from(save.condition.experience.is_some()));
    if let Some(experience) = save.condition.experience {
        command.extend(experience.to_be_bytes());
    }
    command.push(u8::from(save.stat_points.is_some()));
    if let Some(points) = save.stat_points {
        command.extend(points.columns().into_iter().flat_map(i32::to_be_bytes));
    }
}

fn version(command: &mut Vec<u8>, tag: u8, character: CharacterId, account: AccountId, expected: SaveVersion) {
    command.push(tag);
    command.extend(character.0.to_be_bytes());
    command.extend(account.0.to_be_bytes());
    command.extend(expected.0.to_be_bytes());
}

fn encode_expectation(command: &mut Vec<u8>, item: &super::ItemExpectation) -> Result<(), StorageError> {
    command.push(6);
    command.extend(item.id.0.as_bytes());
    position(command, item.at);
    string(command, &item.definition)?;
    attributes(
        command,
        item.attributes.level,
        item.attributes.durability,
        &item.attributes.options,
    )
}

fn position(command: &mut Vec<u8>, position: ItemPosition) {
    command.extend(position.character.0.to_be_bytes());
    match position.slot {
        ItemSlot::Equipment(slot) => command.extend([0, slot]),
        ItemSlot::Inventory(slot) => command.extend([1, slot]),
    }
}

fn attributes(
    command: &mut Vec<u8>,
    level: u8,
    durability: u16,
    options: &[StoredItemOption],
) -> Result<(), StorageError> {
    command.push(level);
    command.extend(durability.to_be_bytes());
    count(command, options.len())?;
    let mut options: Vec<_> = options.iter().collect();
    options.sort_unstable_by_key(|option| (&option.definition, option.rank));
    for option in options {
        string(command, &option.definition)?;
        command.push(option.rank);
    }
    Ok(())
}

fn count(command: &mut Vec<u8>, value: usize) -> Result<(), StorageError> {
    let value =
        u32::try_from(value).map_err(|_| StorageError::Failed("inventory_operation: command is too large".into()))?;
    command.extend(value.to_be_bytes());
    Ok(())
}

fn string(command: &mut Vec<u8>, value: &str) -> Result<(), StorageError> {
    count(command, value.len())?;
    command.extend(value.as_bytes());
    Ok(())
}

#[cfg(test)]
mod tests;
