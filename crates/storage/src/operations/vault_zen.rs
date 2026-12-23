use std::collections::BTreeSet;

use sqlx::PgConnection;

use crate::error::classify;
use crate::{InventoryChange, InventoryRejection, StorageError, VaultPosition, VaultZenChange, ZenLoss};

#[cfg(test)]
#[path = "vault_zen_tests.rs"]
mod tests;

/// Whether two changes of one operation charge the vaults of the same character.
pub(super) fn repeats_owner(changes: &[InventoryChange]) -> bool {
    let mut owners = BTreeSet::new();
    changes.iter().any(|change| match change {
        InventoryChange::SetVaultZen(change) => !owners.insert(change.character.0),
        _ => false,
    })
}

/// What can be refused without reading the vaults. A `ZenLoss` can never credit.
pub(super) fn validate(change: &VaultZenChange) -> Result<(), InventoryRejection> {
    let fits = |position: u16| i16::try_from(position).is_ok();
    let mut positions = BTreeSet::new();
    let valid = change.vaults.losses.iter().all(|&(position, loss)| {
        fits(position.number()) && i64::try_from(loss.expected()).is_ok() && positions.insert(position.number())
    });
    if !valid || !fits(change.vaults.selected.number()) {
        return Err(InventoryRejection::InvalidChange);
    }
    Ok(())
}

/// Tag 8 of the persisted command, with the vaults in position order.
pub(super) fn encode(command: &mut Vec<u8>, change: &VaultZenChange) -> Result<(), StorageError> {
    let count = u32::try_from(change.vaults.losses.len())
        .map_err(|_| StorageError::Failed("inventory_operation: command is too large".into()))?;
    let mut losses = change.vaults.losses.clone();
    losses.sort_unstable_by_key(|&(position, loss)| (position.number(), loss.expected(), loss.balance()));
    command.push(8);
    command.extend(change.character.0.to_be_bytes());
    command.extend(change.vaults.selected.number().to_be_bytes());
    command.extend(count.to_be_bytes());
    for (position, loss) in losses {
        command.extend(position.number().to_be_bytes());
        command.extend(loss.expected().to_be_bytes());
        command.extend(loss.balance().to_be_bytes());
    }
    Ok(())
}

/// Locks the existing vaults and compares the selection and every balance in one query.
pub(super) async fn current(connection: &mut PgConnection, changes: &[InventoryChange]) -> Result<bool, StorageError> {
    for change in changes {
        let InventoryChange::SetVaultZen(change) = change else {
            continue;
        };
        let wanted = Columns::of(change.vaults.losses.iter())?;
        let selected = column(change.vaults.selected.number())?;
        // A vault without a row holds 0, and the session lock keeps it from being created meanwhile.
        let current = sqlx::query_scalar!(
            r#"WITH held AS (
                   SELECT vaults.position, vaults.zen
                   FROM vaults JOIN characters ON characters.account_id = vaults.account_id
                   WHERE characters.id = $1 AND vaults.position = ANY($3::smallint[])
                   ORDER BY vaults.position
                   FOR UPDATE OF vaults
               )
               SELECT (accounts.selected_vault_position = $2 AND NOT EXISTS (
                   SELECT 1 FROM unnest($3::smallint[], $4::bigint[]) AS wanted(position, expected)
                   LEFT JOIN held ON held.position = wanted.position
                   WHERE COALESCE(held.zen, 0) <> wanted.expected
               )) AS "current!"
               FROM characters JOIN accounts ON accounts.id = characters.account_id
               WHERE characters.id = $1"#,
            change.character.0,
            selected,
            &wanted.positions,
            &wanted.expected,
        )
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| classify("check_vault_zen", &error))?;
        if current != Some(true) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Writes the positive losses at once, each over the balance it was planned from.
pub(super) async fn write(connection: &mut PgConnection, change: &VaultZenChange) -> Result<(), StorageError> {
    // A vault that loses nothing is left alone, so a credit to one made meanwhile survives.
    let charged = change.vaults.losses.iter();
    let charged = Columns::of(charged.filter(|(_, loss)| loss.balance() < loss.expected()))?;
    let updated = sqlx::query!(
        "UPDATE vaults SET zen = wanted.balance
         FROM characters, unnest($2::smallint[], $3::bigint[], $4::bigint[]) AS wanted(position, expected, balance)
         WHERE characters.id = $1 AND vaults.account_id = characters.account_id
           AND vaults.position = wanted.position AND vaults.zen = wanted.expected",
        change.character.0,
        &charged.positions,
        &charged.expected,
        &charged.balances,
    )
    .execute(connection)
    .await
    .map_err(|error| classify("set_vault_zen", &error))?
    .rows_affected();
    if usize::try_from(updated) != Ok(charged.positions.len()) {
        let wanted = charged.positions.len();
        return Err(StorageError::Failed(format!(
            "set_vault_zen: charged {updated} of {wanted} vaults"
        )));
    }
    Ok(())
}

/// The losses as parallel query arrays.
#[derive(Default)]
struct Columns {
    positions: Vec<i16>,
    expected: Vec<i64>,
    balances: Vec<i64>,
}

impl Columns {
    fn of<'a>(losses: impl Iterator<Item = &'a (VaultPosition, ZenLoss)>) -> Result<Self, StorageError> {
        let zen = |balance: u64| {
            i64::try_from(balance).map_err(|_| StorageError::Failed("set_vault_zen: balance is out of range".into()))
        };
        let mut columns = Self::default();
        for &(position, loss) in losses {
            columns.positions.push(column(position.number())?);
            columns.expected.push(zen(loss.expected())?);
            columns.balances.push(zen(loss.balance())?);
        }
        Ok(columns)
    }
}

fn column(position: u16) -> Result<i16, StorageError> {
    i16::try_from(position).map_err(|_| StorageError::Failed("set_vault_zen: position is out of range".into()))
}
