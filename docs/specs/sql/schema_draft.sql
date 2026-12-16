-- Draft schema for PostgreSQL 18, explained in ../base-de-datos.md.

CREATE TABLE accounts (
    id                       bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    login_name               text        NOT NULL CHECK (octet_length(login_name) BETWEEN 1 AND 10),     -- the packet carries 10 bytes
    password_hash            text        NOT NULL CHECK (password_hash LIKE '$argon2id$%'),              -- rejects plain text
    personal_code_hash       text,                                           -- asked for when deleting a character
    has_items_locked         boolean     NOT NULL DEFAULT false,
    selected_vault_position  smallint    NOT NULL DEFAULT 0 CHECK (selected_vault_position >= 0),
    email                    text,
    banned_until             timestamptz,                                    -- 'infinity': forever
    last_login_at            timestamptz,
    last_login_address       inet,
    created_at               timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX accounts_login_name_key ON accounts (lower(login_name));

-- A world with an old last_seen_at is shown as down.
CREATE TABLE worlds (
    id            smallint PRIMARY KEY,
    name          text     NOT NULL UNIQUE,
    address       text     NOT NULL,
    port          integer  NOT NULL CHECK (port BETWEEN 1 AND 65535),
    player_count  integer  NOT NULL DEFAULT 0 CHECK (player_count >= 0),
    max_players   integer  NOT NULL CHECK (max_players > 0),
    run_id        uuid,                                     -- changes every time the world starts
    last_seen_at  timestamptz
);

-- A role without a world is valid in every world.
CREATE TABLE account_roles (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id  bigint      NOT NULL REFERENCES accounts ON DELETE CASCADE,
    world_id    smallint    REFERENCES worlds ON DELETE CASCADE,
    role        text        NOT NULL CHECK (role IN ('moderator', 'game_master', 'administrator')),
    granted_by  text        NOT NULL,                       -- login name, or 'console'
    created_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE NULLS NOT DISTINCT (account_id, world_id)
);
CREATE INDEX account_roles_world_id_idx ON account_roles (world_id);

-- Valid grants of the same attribute add up, so a renewal starts when the previous one ends.
CREATE TABLE account_grants (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id  bigint      NOT NULL REFERENCES accounts ON DELETE CASCADE,
    attribute   text        NOT NULL CHECK (attribute ~ '^[a-z][a-z_]*$'),
    value       real        NOT NULL CHECK (value > 0),
    starts_at   timestamptz NOT NULL DEFAULT now(),
    expires_at  timestamptz,                                    -- NULL: never expires
    reason      text,                                           -- purchase, prize, who granted it
    created_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (expires_at > starts_at)
);
CREATE INDEX account_grants_account_id_idx ON account_grants (account_id);

CREATE TABLE characters (
    id                   bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id           bigint      NOT NULL REFERENCES accounts ON DELETE RESTRICT,
    slot                 smallint    NOT NULL CHECK (slot >= 0),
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

CREATE TABLE character_skills (
    character_id  bigint   NOT NULL REFERENCES characters ON DELETE CASCADE,
    skill_number  smallint NOT NULL,
    position      smallint NOT NULL CHECK (position >= 0),              -- the order in which the player sees them
    level         smallint NOT NULL DEFAULT 0 CHECK (level >= 0),
    PRIMARY KEY (character_id, skill_number),
    UNIQUE (character_id, position) DEFERRABLE
);

CREATE TABLE character_quests (
    character_id  bigint   NOT NULL REFERENCES characters ON DELETE CASCADE,
    quest_number  smallint NOT NULL,
    state         text     NOT NULL CHECK (state IN ('active', 'completed', 'repeatable')),
    PRIMARY KEY (character_id, quest_number)
);

CREATE TABLE vaults (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id  bigint   NOT NULL REFERENCES accounts ON DELETE CASCADE,
    position    smallint NOT NULL DEFAULT 0 CHECK (position >= 0),      -- 0 is the vault; 1 and up, the extra ones
    zen         bigint   NOT NULL DEFAULT 0 CHECK (zen >= 0),
    pin         smallint CHECK (pin BETWEEN 1 AND 9999),                -- four digits: hashing would not protect them
    UNIQUE (account_id, position)
);

-- An item without an owner is on the ground.
CREATE TABLE items (
    id            uuid        PRIMARY KEY,                              -- UUID v7, created by the server
    character_id  bigint      REFERENCES characters ON DELETE CASCADE,
    vault_id      bigint      REFERENCES vaults ON DELETE CASCADE,
    slot          smallint    CHECK (slot >= 0),
    item_group    smallint    NOT NULL CHECK (item_group  >= 0),
    item_number   smallint    NOT NULL CHECK (item_number >= 0),
    level         smallint    NOT NULL DEFAULT 0 CHECK (level >= 0),
    durability    smallint    NOT NULL CHECK (durability >= 0),
    created_at    timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(character_id, vault_id) <= 1),
    CHECK ((num_nonnulls(character_id, vault_id) = 1) = (slot IS NOT NULL)),
    UNIQUE (character_id, slot) DEFERRABLE,                             -- lets two items swap places in one transaction
    UNIQUE (vault_id, slot) DEFERRABLE
);

CREATE TABLE item_options (
    item_id        uuid     NOT NULL REFERENCES items ON DELETE CASCADE,
    option_type    text     NOT NULL,
    option_number  smallint NOT NULL DEFAULT 0 CHECK (option_number >= 0),
    level          smallint NOT NULL DEFAULT 1 CHECK (level >= 1),
    PRIMARY KEY (item_id, option_type, option_number)
);

-- Tells whether an operation went in when the connection drops at commit.
CREATE TABLE applied_operations (
    id          uuid        PRIMARY KEY,
    kind        text        NOT NULL,
    applied_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE guilds (
    id                   bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name                 text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 8 AND name !~ '^\s|\s$'),
    master_character_id  bigint      NOT NULL,
    emblem               bytea       NOT NULL CHECK (octet_length(emblem) = 32),
    score                integer     NOT NULL DEFAULT 0,
    notice               text        NOT NULL DEFAULT '' CHECK (char_length(notice) <= 60),
    created_at           timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX guilds_name_key ON guilds (lower(name));

CREATE TABLE guild_members (
    character_id  bigint      PRIMARY KEY REFERENCES characters,       -- a character leaves its guild before being deleted
    guild_id      bigint      NOT NULL REFERENCES guilds ON DELETE CASCADE,
    joined_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (guild_id, character_id)
);

-- squawk-ignore constraint-missing-not-valid, adding-foreign-key-constraint
ALTER TABLE guilds ADD CONSTRAINT guilds_master_is_member_fkey
    FOREIGN KEY (id, master_character_id) REFERENCES guild_members (guild_id, character_id) DEFERRABLE INITIALLY DEFERRED;
