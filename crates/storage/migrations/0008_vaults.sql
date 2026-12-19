CREATE TABLE vaults (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id  bigint   NOT NULL REFERENCES accounts ON DELETE CASCADE,
    position    smallint NOT NULL DEFAULT 0 CHECK (position >= 0),
    zen         bigint   NOT NULL DEFAULT 0 CHECK (zen >= 0),
    pin         smallint CHECK (pin BETWEEN 1 AND 9999),
    UNIQUE (account_id, position)
);

ALTER TABLE items
    ADD COLUMN vault_id bigint REFERENCES vaults ON DELETE RESTRICT,
    DROP CONSTRAINT items_location_check,
    DROP CONSTRAINT items_location_slot_check,
    ADD CONSTRAINT items_location_check CHECK (location IN ('equipment', 'inventory', 'ground', 'vault')),
    ADD CONSTRAINT items_location_slot_check CHECK (
        (location = 'equipment' AND slot IS NOT NULL AND slot BETWEEN 0 AND 11 AND character_id IS NOT NULL
         AND vault_id IS NULL AND num_nonnulls(ground_world_id, ground_run_id, ground_map, ground_x, ground_y) = 0)
        OR (location = 'inventory' AND slot IS NOT NULL AND slot BETWEEN 0 AND 63 AND character_id IS NOT NULL
         AND vault_id IS NULL AND num_nonnulls(ground_world_id, ground_run_id, ground_map, ground_x, ground_y) = 0)
        OR (location = 'ground' AND character_id IS NULL AND slot IS NULL AND vault_id IS NULL
         AND num_nonnulls(ground_world_id, ground_run_id, ground_map, ground_x, ground_y) = 5)
        OR (location = 'vault' AND character_id IS NULL AND slot IS NOT NULL AND slot BETWEEN 0 AND 119
         AND vault_id IS NOT NULL AND num_nonnulls(ground_world_id, ground_run_id, ground_map, ground_x, ground_y) = 0)
    );
ALTER TABLE items ADD CONSTRAINT items_vault_slot_key UNIQUE (vault_id, slot) DEFERRABLE;

ALTER TABLE applied_operations
    DROP CONSTRAINT applied_operations_kind_check,
    ADD CONSTRAINT applied_operations_kind_check
        CHECK (kind IN ('inventory', 'starter_items', 'character_purge', 'ground', 'ground_cleanup', 'vault'));

ALTER TABLE item_history_entries
    ADD COLUMN from_vault_id bigint,
    ADD COLUMN to_vault_id bigint,
    DROP CONSTRAINT item_history_entries_from_check,
    DROP CONSTRAINT item_history_entries_to_check,
    DROP CONSTRAINT item_history_entries_from_location_check,
    DROP CONSTRAINT item_history_entries_to_location_check,
    ADD CONSTRAINT item_history_entries_from_location_check
        CHECK (from_location IN ('equipment', 'inventory', 'vault')),
    ADD CONSTRAINT item_history_entries_to_location_check
        CHECK (to_location IN ('equipment', 'inventory', 'vault')),
    ADD CONSTRAINT item_history_entries_from_check CHECK (
        (kind = 'created' AND num_nonnulls(from_character_id, from_location, from_slot, from_vault_id,
            from_ground_world_id, from_ground_run_id, from_ground_map, from_ground_x, from_ground_y) = 0)
        OR (kind <> 'created' AND (
            (num_nonnulls(from_character_id, from_location, from_slot) = 3 AND from_vault_id IS NULL
             AND num_nonnulls(from_ground_world_id, from_ground_run_id, from_ground_map, from_ground_x, from_ground_y) = 0)
            OR (num_nonnulls(from_character_id, from_location, from_slot) = 0 AND from_vault_id IS NULL
             AND num_nonnulls(from_ground_world_id, from_ground_run_id, from_ground_map, from_ground_x, from_ground_y) = 5)
            OR (from_character_id IS NULL AND from_location = 'vault' AND from_slot IS NOT NULL AND from_vault_id IS NOT NULL
             AND num_nonnulls(from_ground_world_id, from_ground_run_id, from_ground_map, from_ground_x, from_ground_y) = 0)
        ))
    ),
    ADD CONSTRAINT item_history_entries_to_check CHECK (
        (kind IN ('destroyed', 'purged') AND num_nonnulls(to_character_id, to_location, to_slot, to_vault_id,
            to_ground_world_id, to_ground_run_id, to_ground_map, to_ground_x, to_ground_y) = 0)
        OR (kind NOT IN ('destroyed', 'purged') AND (
            (num_nonnulls(to_character_id, to_location, to_slot) = 3 AND to_vault_id IS NULL
             AND num_nonnulls(to_ground_world_id, to_ground_run_id, to_ground_map, to_ground_x, to_ground_y) = 0)
            OR (num_nonnulls(to_character_id, to_location, to_slot) = 0 AND to_vault_id IS NULL
             AND num_nonnulls(to_ground_world_id, to_ground_run_id, to_ground_map, to_ground_x, to_ground_y) = 5)
            OR (to_character_id IS NULL AND to_location = 'vault' AND to_slot IS NOT NULL AND to_vault_id IS NOT NULL
             AND num_nonnulls(to_ground_world_id, to_ground_run_id, to_ground_map, to_ground_x, to_ground_y) = 0)
        ))
    );
