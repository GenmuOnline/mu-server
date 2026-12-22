use std::num::NonZeroU32;

use sqlx::PgConnection;
use uuid::Uuid;

use crate::StorageError;
use crate::database::Database;
use crate::error::classify;

/// Where a clean-up of the item history left off; start a pass with [`ItemHistoryCursor::start`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemHistoryCursor(Stage);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Entries { after: i64 },
    Receipts { after: Uuid },
}

impl ItemHistoryCursor {
    #[must_use]
    pub fn start() -> Self {
        Self(Stage::Entries { after: 0 })
    }
}

/// What one batch removed, and where to continue; `next` is `None` once the pass is finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemHistoryStep {
    pub removed: u64,
    pub next: Option<ItemHistoryCursor>,
}

struct Page<Last> {
    removed: i64,
    last: Option<Last>,
    rows: i64,
    last_is_expired: bool,
}

impl<Last> Page<Last> {
    fn continues(&self, batch: i64) -> bool {
        self.rows == batch && self.last_is_expired
    }
}

// Entries and receipts both grow in `id` order, so a pass reads from the oldest and stops at the first recent batch.
const EXPIRE_ENTRIES: &str = "
    WITH cutoff AS (SELECT now() - $3::bigint * interval '1 day' AS at),
    page AS (
        SELECT id, item_id, kind, created_at FROM item_history_entries WHERE id > $1 ORDER BY id LIMIT $2
    ), removed AS (
        DELETE FROM item_history_entries AS entry USING page, cutoff
        WHERE entry.id = page.id AND page.created_at < cutoff.at
          AND NOT (EXISTS (SELECT 1 FROM items WHERE items.id = page.item_id)
                   AND (page.kind = 'created'
                        OR page.id = (SELECT max(id) FROM item_history_entries WHERE item_id = page.item_id)))
        RETURNING 1
    )
    SELECT (SELECT count(*) FROM removed),
           (SELECT id FROM page ORDER BY id DESC LIMIT 1),
           (SELECT count(*) FROM page),
           COALESCE((SELECT created_at < (SELECT at FROM cutoff) FROM page ORDER BY id DESC LIMIT 1), false)";

const EXPIRE_RECEIPTS: &str = "
    WITH cutoff AS (SELECT now() - $3::bigint * interval '1 day' AS at),
    page AS (
        SELECT id, applied_at FROM applied_operations WHERE id > $1 ORDER BY id LIMIT $2
    ), removed AS (
        DELETE FROM applied_operations AS receipt USING page, cutoff
        WHERE receipt.id = page.id AND page.applied_at < cutoff.at
          AND NOT EXISTS (SELECT 1 FROM item_history_entries WHERE operation_id = page.id)
        RETURNING 1
    )
    SELECT (SELECT count(*) FROM removed),
           (SELECT id FROM page ORDER BY id DESC LIMIT 1),
           (SELECT count(*) FROM page),
           COALESCE((SELECT applied_at < (SELECT at FROM cutoff) FROM page ORDER BY id DESC LIMIT 1), false)";

impl Database {
    /// Deletes one batch of old entries, then of old receipts; a living item keeps its first and latest entry.
    pub async fn purge_item_history_step(
        &self,
        older_than_days: NonZeroU32,
        cursor: ItemHistoryCursor,
        rows: NonZeroU32,
    ) -> Result<ItemHistoryStep, StorageError> {
        let operation = "purge_item_history";
        let mut transaction = self.lock_transaction(operation).await?;
        let (days, batch) = (i64::from(older_than_days.get()), i64::from(rows.get()));
        let step = match cursor.0 {
            Stage::Entries { after } => {
                let page = expire(&mut transaction, EXPIRE_ENTRIES, after, batch, days).await?;
                let next = match (page.continues(batch), page.last) {
                    (true, Some(after)) => Stage::Entries { after },
                    _ => Stage::Receipts { after: Uuid::nil() },
                };
                (page.removed, Some(next))
            }
            Stage::Receipts { after } => {
                let page = expire(&mut transaction, EXPIRE_RECEIPTS, after, batch, days).await?;
                let next = match (page.continues(batch), page.last) {
                    (true, Some(after)) => Some(Stage::Receipts { after }),
                    _ => None,
                };
                (page.removed, next)
            }
        };
        transaction
            .commit()
            .await
            .map_err(|error| classify(operation, &error))?;
        Ok(ItemHistoryStep {
            removed: u64::try_from(step.0).unwrap_or_default(),
            next: step.1.map(ItemHistoryCursor),
        })
    }
}

async fn expire<'q, Last>(
    connection: &mut PgConnection,
    statement: &'static str,
    after: impl sqlx::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send + 'q,
    batch: i64,
    days: i64,
) -> Result<Page<Last>, StorageError>
where
    Last: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send + Unpin,
{
    let (removed, last, rows, last_is_expired) = sqlx::query_as::<_, (i64, Option<Last>, i64, bool)>(statement)
        .bind(after)
        .bind(batch)
        .bind(days)
        .fetch_one(connection)
        .await
        .map_err(|error| classify("purge_item_history", &error))?;
    Ok(Page {
        removed,
        last,
        rows,
        last_is_expired,
    })
}

#[cfg(test)]
mod tests;
