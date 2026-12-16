-- Draft of the new schema. PostgreSQL 18. Naming: ../nombres.md. Reviewed and tested with check_schema.sh.
-- The database keeps the data consistent. Which classes, items or options exist is decided by the generation the server loads, not here:
-- moving from one generation to another adds data and does not change tables.
-- Alliances, marriage and the siege are missing: each system brings its tables when it is built (../base-de-datos.md).

CREATE TABLE accounts (
    id                       bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    login_name               text        NOT NULL CHECK (octet_length(login_name) BETWEEN 1 AND 10),     -- the packet carries 10 bytes
    password_hash            text        NOT NULL CHECK (password_hash LIKE '$argon2id$%'),              -- a plain-text one cannot get in, not even by mistake
    personal_code_hash       text,                                           -- the game asks for it to delete a character
    has_items_locked         boolean     NOT NULL DEFAULT false,
    selected_vault_position  smallint    NOT NULL DEFAULT 0 CHECK (selected_vault_position >= 0),        -- the last chosen vault is remembered
    email                    text,
    banned_until             timestamptz,                                    -- 'infinity': forever
    last_login_at            timestamptz,
    last_login_address       inet,
    created_at               timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX accounts_login_name_key ON accounts (lower(login_name));

-- Each world writes its row at startup and keeps it fresh. If last_seen_at gets old, mu-login shows the world as down.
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

-- Grants that expire, as in OpenMU: 'vip', 'experience_rate'... They apply to every character of the account, and a world may require a minimum.
-- Valid grants of the same attribute add up. To renew, add a row that starts when the previous one ends: that adds days, not levels.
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
    name                 text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 10 AND name !~ '^\s|\s$'),     -- the server enforces the exact bytes and the minimum
    class                text        NOT NULL,              -- 'dark_wizard', 'soul_master'...: the generation says which are valid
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
    reputation_progress  integer     NOT NULL DEFAULT 0 CHECK (reputation_progress >= 0),            -- time played and monsters, not a date
    is_game_master       boolean     NOT NULL DEFAULT false,
    is_blocked           boolean     NOT NULL DEFAULT false,
    has_items_locked     boolean     NOT NULL DEFAULT false,
    client_settings      bytea       CHECK (octet_length(client_settings) <= 64),    -- keys and options: the client understands them, the server only stores them
    save_version         bigint      NOT NULL DEFAULT 0 CHECK (save_version >= 0),   -- a late save does not overwrite a newer one
    last_played_at       timestamptz,
    created_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (account_id, slot) DEFERRABLE,
    UNIQUE (id, account_id)                                     -- so a session cannot play someone else's character
);
CREATE UNIQUE INDEX characters_name_key ON characters (lower(name));

-- An account cannot be online twice: the primary key prevents it.
-- The row is deleted in the same transaction as the last save. At startup, each world deletes its own; one left by a dead world can be replaced.
-- Every save reads its token with FOR KEY SHARE: if another session replaced it, the save is refused; if it is about to, it waits.
CREATE TABLE account_sessions (
    account_id  bigint      PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,
    world_id    smallint    NOT NULL REFERENCES worlds ON DELETE CASCADE,
    token       uuid        NOT NULL UNIQUE,
    started_at  timestamptz NOT NULL DEFAULT now(),
    character_id bigint     UNIQUE,                             -- who is being played; NULL: still choosing. Tells which world each character is in, for messages and guilds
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
    pin         smallint CHECK (pin BETWEEN 1 AND 9999),                -- no PIN: NULL. Four digits: hashing them would not protect them
    UNIQUE (account_id, position)
);

-- An item is one row and is in one place only: a character, a vault or, without an owner, the ground.
-- Moving it is an UPDATE of its owner, never a delete and a new insert. At startup, the world deletes what was left on the ground.
CREATE TABLE items (
    id            uuid        PRIMARY KEY,                              -- UUID v7: created by the server without waiting for the database; repeating an insert does not duplicate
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

-- Skill, luck, additional option, excellent options, ancient set; in another generation, harmony or sockets, without changing the table.
CREATE TABLE item_options (
    item_id        uuid     NOT NULL REFERENCES items ON DELETE CASCADE,
    option_type    text     NOT NULL,
    option_number  smallint NOT NULL DEFAULT 0 CHECK (option_number >= 0),
    level          smallint NOT NULL DEFAULT 1 CHECK (level >= 1),
    PRIMARY KEY (item_id, option_type, option_number)
);

-- Trades, mixes and purchases leave their mark in the same transaction. If the connection drops right at commit, we ask here
-- whether the operation went in, instead of repeating it blindly. Old rows are deleted automatically.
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
    character_id  bigint      PRIMARY KEY REFERENCES characters ON DELETE CASCADE,       -- one guild per character
    guild_id      bigint      NOT NULL REFERENCES guilds ON DELETE CASCADE,
    joined_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (guild_id, character_id)
);

-- A guild always has a master, who is a member of that guild. Checked at commit: both are created together,
-- and deleting the master without disbanding the guild fails.
-- squawk-ignore constraint-missing-not-valid, adding-foreign-key-constraint
ALTER TABLE guilds ADD CONSTRAINT guilds_master_is_member_fkey
    FOREIGN KEY (id, master_character_id) REFERENCES guild_members (guild_id, character_id) DEFERRABLE INITIALLY DEFERRED;
