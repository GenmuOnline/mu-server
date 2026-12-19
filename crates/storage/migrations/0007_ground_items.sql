ALTER TABLE items
    ALTER COLUMN character_id DROP NOT NULL,
    ALTER COLUMN slot DROP NOT NULL,
    ADD COLUMN ground_world_id smallint REFERENCES worlds ON DELETE RESTRICT,
    ADD COLUMN ground_run_id uuid,
    ADD COLUMN ground_map smallint CHECK (ground_map BETWEEN 0 AND 255),
    ADD COLUMN ground_x smallint CHECK (ground_x BETWEEN 0 AND 255),
    ADD COLUMN ground_y smallint CHECK (ground_y BETWEEN 0 AND 255),
    DROP CONSTRAINT items_location_check,
    DROP CONSTRAINT items_location_slot_check,
    ADD CONSTRAINT items_location_check CHECK (location IN ('equipment', 'inventory', 'ground')),
    ADD CONSTRAINT items_location_slot_check CHECK (
        (location = 'equipment' AND slot IS NOT NULL AND slot BETWEEN 0 AND 11 AND character_id IS NOT NULL
         AND num_nonnulls(ground_world_id, ground_run_id, ground_map, ground_x, ground_y) = 0)
        OR (location = 'inventory' AND slot IS NOT NULL AND slot BETWEEN 0 AND 63 AND character_id IS NOT NULL
         AND num_nonnulls(ground_world_id, ground_run_id, ground_map, ground_x, ground_y) = 0)
        OR (location = 'ground' AND character_id IS NULL AND slot IS NULL
         AND num_nonnulls(ground_world_id, ground_run_id, ground_map, ground_x, ground_y) = 5)
    );
CREATE INDEX items_ground_world_run_map_idx ON items (ground_world_id, ground_run_id, ground_map)
    WHERE location = 'ground';

ALTER TABLE applied_operations
    DROP CONSTRAINT applied_operations_kind_check,
    DROP CONSTRAINT applied_operations_character_ids_check,
    ADD CONSTRAINT applied_operations_kind_check CHECK (kind IN ('inventory', 'starter_items', 'character_purge', 'ground', 'ground_cleanup')),
    ADD CONSTRAINT applied_operations_character_ids_check CHECK (
        array_position(character_ids, NULL) IS NULL
        AND ((kind = 'ground_cleanup' AND cardinality(character_ids) = 0)
          OR (kind <> 'ground_cleanup' AND cardinality(character_ids) > 0))
    );

ALTER TABLE item_history_entries
    ADD COLUMN from_ground_world_id smallint,
    ADD COLUMN from_ground_run_id uuid,
    ADD COLUMN from_ground_map smallint CHECK (from_ground_map BETWEEN 0 AND 255),
    ADD COLUMN from_ground_x smallint CHECK (from_ground_x BETWEEN 0 AND 255),
    ADD COLUMN from_ground_y smallint CHECK (from_ground_y BETWEEN 0 AND 255),
    ADD COLUMN to_ground_world_id smallint,
    ADD COLUMN to_ground_run_id uuid,
    ADD COLUMN to_ground_map smallint CHECK (to_ground_map BETWEEN 0 AND 255),
    ADD COLUMN to_ground_x smallint CHECK (to_ground_x BETWEEN 0 AND 255),
    ADD COLUMN to_ground_y smallint CHECK (to_ground_y BETWEEN 0 AND 255),
    DROP CONSTRAINT item_history_entries_check,
    DROP CONSTRAINT item_history_entries_check1,
    DROP CONSTRAINT item_history_entries_check2,
    DROP CONSTRAINT item_history_entries_check3,
    ADD CONSTRAINT item_history_entries_from_check CHECK (
        (kind = 'created' AND num_nonnulls(from_character_id, from_location, from_slot, from_ground_world_id, from_ground_run_id, from_ground_map, from_ground_x, from_ground_y) = 0)
        OR (kind <> 'created' AND (
            (num_nonnulls(from_character_id, from_location, from_slot) = 3 AND num_nonnulls(from_ground_world_id, from_ground_run_id, from_ground_map, from_ground_x, from_ground_y) = 0)
            OR (num_nonnulls(from_character_id, from_location, from_slot) = 0 AND num_nonnulls(from_ground_world_id, from_ground_run_id, from_ground_map, from_ground_x, from_ground_y) = 5)
        ))
    ),
    ADD CONSTRAINT item_history_entries_to_check CHECK (
        (kind IN ('destroyed', 'purged') AND num_nonnulls(to_character_id, to_location, to_slot, to_ground_world_id, to_ground_run_id, to_ground_map, to_ground_x, to_ground_y) = 0)
        OR (kind NOT IN ('destroyed', 'purged') AND (
            (num_nonnulls(to_character_id, to_location, to_slot) = 3 AND num_nonnulls(to_ground_world_id, to_ground_run_id, to_ground_map, to_ground_x, to_ground_y) = 0)
            OR (num_nonnulls(to_character_id, to_location, to_slot) = 0 AND num_nonnulls(to_ground_world_id, to_ground_run_id, to_ground_map, to_ground_x, to_ground_y) = 5)
        ))
    );
