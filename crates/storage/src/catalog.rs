use std::collections::BTreeMap;

use sqlx::{Postgres, Transaction};

use crate::error::classify;
use crate::{Database, StorageError};

/// The parts of an item definition worlds must agree on to place and display it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InventoryCatalogLayout<'a> {
    pub definition: &'a str,
    pub size: [u8; 2],
    pub client_group: u8,
    pub client_number: u8,
    pub client_level: Option<u8>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum InventoryCatalogError {
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error("persisted item definition {0:?} is missing from this world's catalog")]
    MissingDefinition(String),
    #[error("item definition {0:?} has a different footprint from the registered catalog")]
    ChangedSize(String),
    #[error("item definition {0:?} has a different client identity from the registered catalog")]
    ChangedClientIdentity(String),
}

struct RegisteredLayout {
    definition: String,
    width: i16,
    height: i16,
    client_group: i16,
    client_number: i16,
    client_level: Option<i16>,
}

const REGISTER: &str = "register_inventory_catalog";

impl Database {
    /// Validates the proposed catalog against the shared layouts and registers new definitions.
    pub async fn register_inventory_catalog(
        &self,
        proposed: &[InventoryCatalogLayout<'_>],
    ) -> Result<(), InventoryCatalogError> {
        let mut transaction = self.lock_transaction(REGISTER).await?;
        // Serialize the check and insert, including the first startup against an empty registry.
        sqlx::query!("LOCK TABLE inventory_catalog_layouts IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *transaction)
            .await
            .map_err(|error| classify(REGISTER, &error))?;
        reject_missing_definitions(&mut transaction, proposed).await?;
        let rows = sqlx::query_as!(
            RegisteredLayout,
            "SELECT definition, width, height, client_group, client_number, client_level
             FROM inventory_catalog_layouts"
        )
        .fetch_all(&mut *transaction)
        .await
        .map_err(|error| classify(REGISTER, &error))?;
        let registered: BTreeMap<_, _> = rows.iter().map(|layout| (layout.definition.as_str(), layout)).collect();

        for proposal in proposed {
            if let Some(previous) = registered.get(proposal.definition) {
                previous.check(proposal)?;
            } else {
                proposal.insert(&mut transaction).await?;
            }
        }

        transaction.commit().await.map_err(|error| classify(REGISTER, &error))?;
        Ok(())
    }
}

async fn reject_missing_definitions(
    transaction: &mut Transaction<'_, Postgres>,
    proposed: &[InventoryCatalogLayout<'_>],
) -> Result<(), InventoryCatalogError> {
    let definitions: Vec<_> = proposed.iter().map(|layout| layout.definition.to_owned()).collect();
    let missing = sqlx::query_scalar!(
        "SELECT definition FROM items WHERE definition <> ALL($1) ORDER BY definition LIMIT 1",
        &definitions,
    )
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|error| classify(REGISTER, &error))?;
    if let Some(definition) = missing {
        return Err(InventoryCatalogError::MissingDefinition(definition));
    }
    Ok(())
}

impl RegisteredLayout {
    fn check(&self, proposal: &InventoryCatalogLayout<'_>) -> Result<(), InventoryCatalogError> {
        if [self.width, self.height] != proposal.size.map(i16::from) {
            return Err(InventoryCatalogError::ChangedSize(self.definition.clone()));
        }
        if (self.client_group, self.client_number, self.client_level)
            != (
                i16::from(proposal.client_group),
                i16::from(proposal.client_number),
                proposal.client_level.map(i16::from),
            )
        {
            return Err(InventoryCatalogError::ChangedClientIdentity(self.definition.clone()));
        }
        Ok(())
    }
}

impl InventoryCatalogLayout<'_> {
    async fn insert(&self, transaction: &mut Transaction<'_, Postgres>) -> Result<(), StorageError> {
        let [width, height] = self.size.map(i16::from);
        sqlx::query!(
            "INSERT INTO inventory_catalog_layouts (definition, width, height, client_group, client_number, client_level)
             VALUES ($1, $2, $3, $4, $5, $6)",
            self.definition,
            width,
            height,
            i16::from(self.client_group),
            i16::from(self.client_number),
            self.client_level.map(i16::from),
        )
        .execute(&mut **transaction)
        .await
        .map_err(|error| classify(REGISTER, &error))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
