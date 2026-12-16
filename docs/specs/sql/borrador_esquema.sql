-- Borrador del esquema nuevo. PostgreSQL 18. Nombres: ../nombres.md. Se revisa y se prueba con revisar_esquema.sh.
-- La base cuida que los datos sean coherentes. Qué clases, ítems u opciones existen lo dice la generación que carga el servidor, no la base:
-- así, pasar de una generación a otra agrega datos y no cambia tablas.
-- Alianzas, matrimonio y asedio no están: cada sistema trae sus tablas cuando se construye (../base-de-datos.md).

CREATE TABLE accounts (
    id                       bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    login_name               text        NOT NULL CHECK (octet_length(login_name) BETWEEN 1 AND 10),     -- el paquete lleva 10 bytes
    password_hash            text        NOT NULL CHECK (password_hash LIKE '$argon2id$%'),              -- una en texto plano no entra ni por error
    personal_code_hash       text,                                           -- lo pide el juego para borrar un personaje
    has_items_locked         boolean     NOT NULL DEFAULT false,
    selected_vault_position  smallint    NOT NULL DEFAULT 0 CHECK (selected_vault_position >= 0),        -- el último baúl elegido se recuerda
    email                    text,
    banned_until             timestamptz,                                    -- 'infinity': para siempre
    last_login_at            timestamptz,
    last_login_address       inet,
    created_at               timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX accounts_login_name_key ON accounts (lower(login_name));

-- Cada mundo escribe su fila al arrancar y la renueva. Si last_seen_at queda viejo, mu-login lo muestra apagado.
CREATE TABLE worlds (
    id            smallint PRIMARY KEY,
    name          text     NOT NULL UNIQUE,
    address       text     NOT NULL,
    port          integer  NOT NULL CHECK (port BETWEEN 1 AND 65535),
    player_count  integer  NOT NULL DEFAULT 0 CHECK (player_count >= 0),
    max_players   integer  NOT NULL CHECK (max_players > 0),
    run_id        uuid,                                     -- cambia en cada arranque del mundo
    last_seen_at  timestamptz
);

-- Permisos con vencimiento, como en OpenMU: 'vip', 'experience_rate'... Valen para todos los personajes de la cuenta, y un mundo puede pedir un mínimo.
-- Lo vigente del mismo atributo se suma. Renovar es agregar una fila que empieza cuando termina la anterior: así suma días y no nivel.
CREATE TABLE account_grants (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id  bigint      NOT NULL REFERENCES accounts ON DELETE CASCADE,
    attribute   text        NOT NULL CHECK (attribute ~ '^[a-z][a-z_]*$'),
    value       real        NOT NULL CHECK (value > 0),
    starts_at   timestamptz NOT NULL DEFAULT now(),
    expires_at  timestamptz,                                    -- NULL: no vence
    reason      text,                                           -- compra, premio, quién lo dio
    created_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (expires_at > starts_at)
);
CREATE INDEX account_grants_account_id_idx ON account_grants (account_id);

CREATE TABLE characters (
    id                   bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id           bigint      NOT NULL REFERENCES accounts ON DELETE RESTRICT,
    slot                 smallint    NOT NULL CHECK (slot >= 0),
    name                 text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 10 AND name !~ '^\s|\s$'),     -- los bytes exactos y el mínimo los cuida el servidor
    class                text        NOT NULL,              -- 'dark_wizard', 'soul_master'...: la generación dice cuáles valen
    level                integer     NOT NULL DEFAULT 1 CHECK (level >= 1),
    experience           bigint      NOT NULL DEFAULT 0 CHECK (experience >= 0),
    unspent_stat_points  integer     NOT NULL DEFAULT 0 CHECK (unspent_stat_points >= 0),
    strength             integer     NOT NULL CHECK (strength >= 0),
    agility              integer     NOT NULL CHECK (agility  >= 0),
    vitality             integer     NOT NULL CHECK (vitality >= 0),
    energy               integer     NOT NULL CHECK (energy   >= 0),
    command              integer     NOT NULL DEFAULT 0 CHECK (command >= 0),
    current_health       real        NOT NULL CHECK (current_health >= 0),         -- el original guarda un decimal
    current_mana         real        NOT NULL CHECK (current_mana   >= 0),
    zen                  bigint      NOT NULL DEFAULT 0 CHECK (zen >= 0),
    map_number           smallint    NOT NULL,
    position_x           smallint    NOT NULL CHECK (position_x BETWEEN 0 AND 255),
    position_y           smallint    NOT NULL CHECK (position_y BETWEEN 0 AND 255),
    facing_direction     smallint    NOT NULL DEFAULT 0 CHECK (facing_direction BETWEEN 0 AND 7),
    reputation           text        NOT NULL DEFAULT 'commoner'
                                     CHECK (reputation IN ('great_hero', 'hero', 'commoner', 'warned', 'outlaw', 'murderer')),
    murder_count         integer     NOT NULL DEFAULT 0 CHECK (murder_count BETWEEN -3 AND 100),     -- baja de cero al matar asesinos
    reputation_progress  integer     NOT NULL DEFAULT 0 CHECK (reputation_progress >= 0),            -- tiempo jugado y monstruos, no una fecha
    is_game_master       boolean     NOT NULL DEFAULT false,
    is_blocked           boolean     NOT NULL DEFAULT false,
    has_items_locked     boolean     NOT NULL DEFAULT false,
    client_settings      bytea       CHECK (octet_length(client_settings) <= 64),    -- teclas y opciones: las entiende el cliente, el servidor solo las guarda
    save_version         bigint      NOT NULL DEFAULT 0 CHECK (save_version >= 0),   -- un guardado atrasado no pisa a uno nuevo
    last_played_at       timestamptz,
    created_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (account_id, slot) DEFERRABLE,
    UNIQUE (id, account_id)                                     -- para que una sesión no juegue con el personaje de otro
);
CREATE UNIQUE INDEX characters_name_key ON characters (lower(name));

-- Una cuenta no puede estar dos veces: la clave primaria lo impide.
-- La fila se borra en la misma transacción que el último guardado. Al arrancar, cada mundo borra las suyas; la de un mundo muerto se puede reemplazar.
-- Todo guardado lee su token con FOR KEY SHARE: si otro lo reemplazó, no entra; si está por reemplazarlo, espera.
CREATE TABLE account_sessions (
    account_id  bigint      PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,
    world_id    smallint    NOT NULL REFERENCES worlds ON DELETE CASCADE,
    token       uuid        NOT NULL UNIQUE,
    started_at  timestamptz NOT NULL DEFAULT now(),
    character_id bigint     UNIQUE,                             -- con quién juega; NULL: está eligiendo. Dice en qué mundo está cada uno, para mensajes y gremio
    FOREIGN KEY (character_id, account_id) REFERENCES characters (id, account_id)
);
CREATE INDEX account_sessions_world_id_idx ON account_sessions (world_id);

CREATE TABLE character_skills (
    character_id  bigint   NOT NULL REFERENCES characters ON DELETE CASCADE,
    skill_number  smallint NOT NULL,
    position      smallint NOT NULL CHECK (position >= 0),              -- el orden en que las ve el jugador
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
    position    smallint NOT NULL DEFAULT 0 CHECK (position >= 0),      -- 0 el baúl; 1 en adelante, los extra
    zen         bigint   NOT NULL DEFAULT 0 CHECK (zen >= 0),
    pin         smallint CHECK (pin BETWEEN 1 AND 9999),                -- sin clave: NULL. Son cuatro dígitos: cifrarlos no los protege
    UNIQUE (account_id, position)
);

-- Un ítem es una fila y está en un solo lugar: un personaje, un baúl o, si no tiene dueño, el piso.
-- Cambiar de lugar es un UPDATE de su dueño, nunca borrar y volver a crear. Al arrancar, el mundo borra lo que quedó en el piso.
CREATE TABLE items (
    id            uuid        PRIMARY KEY,                              -- UUID v7: lo crea el servidor, sin esperar a la base; repetir un alta no duplica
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
    UNIQUE (character_id, slot) DEFERRABLE,                             -- así se intercambian dos ítems en una transacción
    UNIQUE (vault_id, slot) DEFERRABLE
);

-- Habilidad, suerte, opción adicional, excelentes, juego ancestral; en otra generación, armonía o engarces, sin tocar la tabla.
CREATE TABLE item_options (
    item_id        uuid     NOT NULL REFERENCES items ON DELETE CASCADE,
    option_type    text     NOT NULL,
    option_number  smallint NOT NULL DEFAULT 0 CHECK (option_number >= 0),
    level          smallint NOT NULL DEFAULT 1 CHECK (level >= 1),
    PRIMARY KEY (item_id, option_type, option_number)
);

-- Comercio, mezcla y compra dejan su marca en la misma transacción. Si la conexión se corta justo al confirmar, se pregunta acá
-- si la operación entró, en lugar de repetirla a ciegas. Las viejas se borran solas.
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
    character_id  bigint      PRIMARY KEY REFERENCES characters ON DELETE CASCADE,       -- un gremio por personaje
    guild_id      bigint      NOT NULL REFERENCES guilds ON DELETE CASCADE,
    joined_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (guild_id, character_id)
);

-- Un gremio siempre tiene un maestro, y es miembro de ese gremio. Se comprueba al confirmar: así se crean los dos juntos,
-- y borrar al maestro sin deshacer el gremio falla.
-- squawk-ignore constraint-missing-not-valid, adding-foreign-key-constraint
ALTER TABLE guilds ADD CONSTRAINT guilds_master_is_member_fkey
    FOREIGN KEY (id, master_character_id) REFERENCES guild_members (guild_id, character_id) DEFERRABLE INITIALLY DEFERRED;
