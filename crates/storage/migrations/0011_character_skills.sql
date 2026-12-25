-- The skills each character has learned; those given by equipment are never saved.
CREATE TABLE character_skills (
    character_id  bigint   NOT NULL REFERENCES characters ON DELETE CASCADE,
    skill_key     text     NOT NULL CHECK (skill_key ~ '^[a-z][a-z0-9_]*$'),  -- the catalog's name, not a client's number
    position      smallint NOT NULL CHECK (position BETWEEN 0 AND 255),      -- the order in which the player sees them
    level         smallint NOT NULL DEFAULT 0 CHECK (level BETWEEN 0 AND 31),  -- five bits in the skill list
    PRIMARY KEY (character_id, skill_key),
    UNIQUE (character_id, position) DEFERRABLE
);
