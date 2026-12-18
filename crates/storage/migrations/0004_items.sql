CREATE TABLE items (
    id           uuid        PRIMARY KEY DEFAULT uuidv7() CHECK (uuid_extract_version(id) IS NOT DISTINCT FROM 7),
    character_id bigint      NOT NULL REFERENCES characters ON DELETE RESTRICT,
    location     text        NOT NULL CHECK (location IN ('equipment', 'inventory')),
    slot         smallint    NOT NULL CHECK (slot BETWEEN 0 AND 255),
    definition   text        NOT NULL CHECK (definition ~ '^[a-z][a-z0-9_]*$'),
    level        smallint    NOT NULL CHECK (level BETWEEN 0 AND 255),
    durability   integer     NOT NULL CHECK (durability BETWEEN 0 AND 65535),
    created_at   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT items_character_location_slot_key UNIQUE (character_id, location, slot) DEFERRABLE
);

CREATE TABLE item_options (
    item_id    uuid     NOT NULL REFERENCES items ON DELETE CASCADE,
    definition text     NOT NULL CHECK (definition ~ '^[a-z][a-z0-9_]*$'),
    rank       smallint NOT NULL CHECK (rank BETWEEN 1 AND 255),
    PRIMARY KEY (item_id, definition)
);

CREATE TABLE applied_operations (
    id            uuid        PRIMARY KEY DEFAULT uuidv7() CHECK (uuid_extract_version(id) IS NOT DISTINCT FROM 7),
    kind          text        NOT NULL CHECK (kind IN ('inventory', 'starter_items', 'character_purge')),
    character_ids bigint[]    NOT NULL CHECK (cardinality(character_ids) > 0 AND array_position(character_ids, NULL) IS NULL),
    command       bytea       NOT NULL,
    outcome       text        NOT NULL CHECK (outcome IN ('applied', 'slot_occupied', 'state_changed', 'items_locked', 'invalid_change')),
    created_items uuid[]      NOT NULL DEFAULT '{}' CHECK (array_position(created_items, NULL) IS NULL),
    applied_at    timestamptz NOT NULL DEFAULT now(),
    CHECK (outcome = 'applied' OR cardinality(created_items) = 0)
);

CREATE TABLE item_history_entries (
    id                bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    operation_id      uuid        NOT NULL REFERENCES applied_operations DEFERRABLE INITIALLY DEFERRED,
    item_id           uuid        NOT NULL CHECK (uuid_extract_version(item_id) IS NOT DISTINCT FROM 7),
    kind              text        NOT NULL CHECK (kind IN ('created', 'moved', 'modified', 'destroyed', 'purged')),
    definition        text        NOT NULL CHECK (definition ~ '^[a-z][a-z0-9_]*$'),
    from_character_id bigint,
    from_location     text        CHECK (from_location IN ('equipment', 'inventory')),
    from_slot         smallint    CHECK (from_slot BETWEEN 0 AND 255),
    to_character_id   bigint,
    to_location       text        CHECK (to_location IN ('equipment', 'inventory')),
    to_slot           smallint    CHECK (to_slot BETWEEN 0 AND 255),
    created_at        timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(from_character_id, from_location, from_slot) IN (0, 3)),
    CHECK (num_nonnulls(to_character_id, to_location, to_slot) IN (0, 3)),
    CHECK ((from_character_id IS NULL) = (kind = 'created')),
    CHECK ((to_character_id IS NULL) = (kind IN ('destroyed', 'purged')))
);
CREATE INDEX item_history_entries_operation_id_idx ON item_history_entries (operation_id);
CREATE INDEX item_history_entries_item_id_idx ON item_history_entries (item_id);
