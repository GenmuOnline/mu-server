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
