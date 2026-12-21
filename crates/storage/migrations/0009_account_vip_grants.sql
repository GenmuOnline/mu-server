CREATE TABLE account_vip_grants (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id bigint NOT NULL REFERENCES accounts ON DELETE CASCADE,
    package text NOT NULL CHECK (package ~ '^[a-z][a-z0-9_]*$'),
    world_id smallint REFERENCES worlds ON DELETE CASCADE,
    starts_at timestamptz NOT NULL CHECK (isfinite(starts_at)),
    expires_at timestamptz NOT NULL CHECK (isfinite(expires_at)),
    origin text NOT NULL DEFAULT 'console',
    is_overlap boolean NOT NULL DEFAULT false,
    CHECK (starts_at < expires_at)
);
CREATE INDEX account_vip_grants_account_idx ON account_vip_grants (account_id, expires_at);
CREATE INDEX account_vip_grants_world_idx ON account_vip_grants (world_id);
