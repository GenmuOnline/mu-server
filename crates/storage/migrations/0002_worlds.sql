CREATE TABLE worlds (
    id                    smallint PRIMARY KEY CHECK (id >= 0),
    name                  text     NOT NULL UNIQUE,
    address               text     NOT NULL CHECK (octet_length(address) BETWEEN 1 AND 15),   -- the client reads 15 bytes
    port                  integer  NOT NULL CHECK (port BETWEEN 1 AND 65535),
    player_count          integer  NOT NULL DEFAULT 0 CHECK (player_count >= 0),
    max_players           integer  NOT NULL CHECK (max_players > 0),
    is_listed             boolean  NOT NULL DEFAULT true,                                    -- false: it can be chosen but is not shown
    is_accepting_players  boolean  NOT NULL DEFAULT false,
    run_id                uuid,                                                              -- changes every time the world starts
    last_seen_at          timestamptz                                                        -- NULL: never, or it left on purpose
);
