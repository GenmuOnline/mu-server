CREATE TABLE vaults (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id  bigint   NOT NULL REFERENCES accounts ON DELETE CASCADE,
    position    smallint NOT NULL DEFAULT 0 CHECK (position >= 0),
    zen         bigint   NOT NULL DEFAULT 0 CHECK (zen >= 0),
    pin         smallint CHECK (pin BETWEEN 1 AND 9999),
    UNIQUE (account_id, position)
);
