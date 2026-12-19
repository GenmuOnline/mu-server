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
