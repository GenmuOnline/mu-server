-- Draft schema for PostgreSQL 18, explained in ../base-de-datos.md.

-- The tables accounts, worlds, characters and account_sessions come from the migrations.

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
    definition    text        NOT NULL CHECK (definition ~ '^[a-z][a-z0-9_]*$'),   -- key in the item files, such as 'kris'
    level         smallint    NOT NULL DEFAULT 0 CHECK (level >= 0),
    durability    smallint    NOT NULL CHECK (durability >= 0),
    created_at    timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(character_id, vault_id) <= 1),
    CHECK ((num_nonnulls(character_id, vault_id) = 1) = (slot IS NOT NULL)),
    UNIQUE (character_id, slot) DEFERRABLE,                             -- lets two items swap places in one transaction
    UNIQUE (vault_id, slot) DEFERRABLE
);

CREATE TABLE item_options (
    item_id     uuid     NOT NULL REFERENCES items ON DELETE CASCADE,
    definition  text     NOT NULL CHECK (definition ~ '^[a-z][a-z0-9_]*$'),
    rank        smallint NOT NULL DEFAULT 1 CHECK (rank >= 1),
    PRIMARY KEY (item_id, definition)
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
