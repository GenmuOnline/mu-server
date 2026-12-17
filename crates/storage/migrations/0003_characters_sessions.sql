CREATE TABLE characters (
    id                   bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id           bigint      NOT NULL REFERENCES accounts ON DELETE RESTRICT,
    slot                 smallint    CHECK (slot >= 0),
    name                 text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 10 AND name !~ '^\s|\s$'),     -- the server checks the bytes
    class                text        NOT NULL,              -- 'dark_wizard', 'soul_master'...
    level                integer     NOT NULL DEFAULT 1 CHECK (level >= 1),
    experience           bigint      NOT NULL DEFAULT 0 CHECK (experience >= 0),
    unspent_stat_points  integer     NOT NULL DEFAULT 0 CHECK (unspent_stat_points >= 0),
    strength             integer     NOT NULL CHECK (strength >= 0),
    agility              integer     NOT NULL CHECK (agility  >= 0),
    vitality             integer     NOT NULL CHECK (vitality >= 0),
    energy               integer     NOT NULL CHECK (energy   >= 0),
    command              integer     NOT NULL DEFAULT 0 CHECK (command >= 0),
    current_health       real        NOT NULL CHECK (current_health >= 0),         -- the original stores a decimal
    current_mana         real        NOT NULL CHECK (current_mana   >= 0),
    zen                  bigint      NOT NULL DEFAULT 0 CHECK (zen >= 0),
    map_number           smallint    NOT NULL,
    position_x           smallint    NOT NULL CHECK (position_x BETWEEN 0 AND 255),
    position_y           smallint    NOT NULL CHECK (position_y BETWEEN 0 AND 255),
    facing_direction     smallint    NOT NULL DEFAULT 0 CHECK (facing_direction BETWEEN 0 AND 7),
    reputation           text        NOT NULL DEFAULT 'commoner'
                                     CHECK (reputation IN ('great_hero', 'hero', 'commoner', 'warned', 'outlaw', 'murderer')),
    murder_count         integer     NOT NULL DEFAULT 0 CHECK (murder_count BETWEEN -3 AND 100),     -- goes below zero by killing murderers
    reputation_progress  integer     NOT NULL DEFAULT 0 CHECK (reputation_progress >= 0),            -- time played and monsters killed
    is_blocked           boolean     NOT NULL DEFAULT false,
    has_items_locked     boolean     NOT NULL DEFAULT false,
    client_settings      bytea       CHECK (octet_length(client_settings) <= 64),    -- opaque: only the client reads it
    reset_count          integer     NOT NULL DEFAULT 0 CHECK (reset_count >= 0),
    save_version         bigint      NOT NULL DEFAULT 0 CHECK (save_version >= 0),   -- a late save does not overwrite a newer one
    last_played_at       timestamptz,
    created_at           timestamptz NOT NULL DEFAULT now(),
    deleted_at           timestamptz,
    CHECK ((slot IS NULL) = (deleted_at IS NOT NULL)),
    UNIQUE (account_id, slot) DEFERRABLE,
    UNIQUE (id, account_id)                                     -- so a session cannot play someone else's character
);
CREATE UNIQUE INDEX characters_name_key ON characters (lower(name));

-- Every save locks its token with FOR KEY SHARE, so a replaced session cannot write.
CREATE TABLE account_sessions (
    account_id  bigint      PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,
    world_id    smallint    NOT NULL REFERENCES worlds ON DELETE CASCADE,
    token       uuid        NOT NULL UNIQUE,
    started_at  timestamptz NOT NULL DEFAULT now(),
    character_id bigint     UNIQUE,                             -- NULL: still choosing
    FOREIGN KEY (character_id, account_id) REFERENCES characters (id, account_id)
);
CREATE INDEX account_sessions_world_id_idx ON account_sessions (world_id);
