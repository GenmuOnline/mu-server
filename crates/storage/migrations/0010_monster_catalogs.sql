-- Published monster catalogs: each revision holds every species and spawn area of a generation.
CREATE TABLE monster_catalogs (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    published_at timestamptz NOT NULL DEFAULT CURRENT_TIMESTAMP,
    generation text   NOT NULL CHECK (generation <> ''),
    revision   bigint NOT NULL CHECK (revision >= 1),
    CONSTRAINT monster_catalogs_generation_revision_key UNIQUE (generation, revision)
);

CREATE TABLE monster_definitions (
    monster_catalog_id  bigint     NOT NULL REFERENCES monster_catalogs (id),
    position            integer    NOT NULL CHECK (position >= 1),
    monster_key         text       NOT NULL CHECK (monster_key ~ '^[a-z0-9_]+$'),
    monster_number      integer    NOT NULL CHECK (monster_number BETWEEN 0 AND 65535),
    attribute           smallint   NOT NULL CHECK (attribute BETWEEN 0 AND 255),
    level               integer    NOT NULL CHECK (level BETWEEN 0 AND 65535),
    life                bigint     NOT NULL CHECK (life BETWEEN 1 AND 4294967295),
    minimum_damage      bigint     NOT NULL CHECK (minimum_damage BETWEEN 0 AND 4294967295),
    maximum_damage      bigint     NOT NULL CHECK (maximum_damage BETWEEN 0 AND 4294967295),
    defense             bigint     NOT NULL CHECK (defense BETWEEN 0 AND 4294967295),
    magic_defense       bigint     NOT NULL CHECK (magic_defense BETWEEN 0 AND 4294967295),
    accuracy            bigint     NOT NULL CHECK (accuracy BETWEEN 0 AND 4294967295),
    evasion             bigint     NOT NULL CHECK (evasion BETWEEN 0 AND 4294967295),
    move_range          smallint   NOT NULL CHECK (move_range BETWEEN 0 AND 255),
    attack_type         integer    NOT NULL CHECK (attack_type BETWEEN 0 AND 65535),
    attack_range        smallint   NOT NULL CHECK (attack_range BETWEEN 0 AND 255),
    view_range          smallint   NOT NULL CHECK (view_range BETWEEN 0 AND 255),
    move_milliseconds   bigint     NOT NULL CHECK (move_milliseconds > 0),
    attack_milliseconds bigint     NOT NULL CHECK (attack_milliseconds > 0),
    respawn_seconds     bigint     NOT NULL CHECK (respawn_seconds > 0),
    item_rate           bigint     NOT NULL CHECK (item_rate BETWEEN 0 AND 4294967295),
    money_rate          bigint     NOT NULL CHECK (money_rate BETWEEN 0 AND 4294967295),
    max_item_level      smallint   NOT NULL CHECK (max_item_level BETWEEN 0 AND 255),
    skill_number        integer    NOT NULL CHECK (skill_number BETWEEN 0 AND 65535),
    resistances         smallint[] NOT NULL CHECK (
        cardinality(resistances) = 4 AND array_position(resistances, NULL) IS NULL
        AND 0 <= ALL (resistances) AND 255 >= ALL (resistances)
    ),
    PRIMARY KEY (monster_catalog_id, monster_key),
    CONSTRAINT monster_definitions_number_key UNIQUE (monster_catalog_id, monster_number),
    CONSTRAINT monster_definitions_position_key UNIQUE (monster_catalog_id, position),
    CONSTRAINT monster_definitions_damage_check CHECK (minimum_damage <= maximum_damage)
);

CREATE TABLE monster_spawn_areas (
    monster_catalog_id bigint   NOT NULL REFERENCES monster_catalogs (id),
    position           integer  NOT NULL CHECK (position >= 1),
    area_key           text     NOT NULL CHECK (area_key ~ '^[a-z0-9_]{1,64}$'),
    monster_key        text     NOT NULL,
    map_number         smallint NOT NULL CHECK (map_number BETWEEN 0 AND 255),
    distance           smallint NOT NULL CHECK (distance BETWEEN 0 AND 255),
    start_x            smallint NOT NULL CHECK (start_x BETWEEN 0 AND 255),
    start_y            smallint NOT NULL CHECK (start_y BETWEEN 0 AND 255),
    end_x              smallint NOT NULL CHECK (end_x BETWEEN 0 AND 255),
    end_y              smallint NOT NULL CHECK (end_y BETWEEN 0 AND 255),
    facing             smallint NOT NULL CHECK (facing BETWEEN 0 AND 255),
    monster_count      integer  NOT NULL CHECK (monster_count BETWEEN 1 AND 65535),
    life               bigint   CHECK (life BETWEEN 1 AND 4294967295),
    respawn_seconds    bigint   CHECK (respawn_seconds BETWEEN 1 AND 4294967295),
    PRIMARY KEY (monster_catalog_id, area_key),
    CONSTRAINT monster_spawn_areas_position_key UNIQUE (monster_catalog_id, position),
    FOREIGN KEY (monster_catalog_id, monster_key) REFERENCES monster_definitions (monster_catalog_id, monster_key)
);

CREATE INDEX monster_spawn_areas_monster_idx ON monster_spawn_areas (monster_catalog_id, monster_key);

INSERT INTO monster_catalogs (generation, revision) VALUES ('season-1', 1);

INSERT INTO monster_definitions (monster_catalog_id, position, monster_key, monster_number, attribute, level, life, minimum_damage, maximum_damage, defense, magic_defense, accuracy, evasion, move_range, attack_type, attack_range, view_range, move_milliseconds, attack_milliseconds, respawn_seconds, item_rate, money_rate, max_item_level, skill_number, resistances)
SELECT catalog.id, seed.*
FROM monster_catalogs AS catalog CROSS JOIN (VALUES
    (1, 'bull_fighter', 0, 2, 6, 120, 19, 26, 6, 0, 30, 6, 3, 0, 1, 5, 400, 1600, 10, 130, 10, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (2, 'hound', 1, 2, 9, 160, 25, 35, 9, 0, 45, 9, 3, 0, 1, 5, 400, 1600, 10, 130, 10, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (3, 'budge_dragon', 2, 2, 4, 80, 12, 17, 3, 0, 20, 3, 3, 0, 1, 4, 400, 2000, 10, 120, 10, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (4, 'spider', 3, 2, 2, 40, 6, 8, 1, 0, 10, 1, 2, 0, 1, 5, 400, 1800, 10, 120, 10, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (5, 'elite_bull_fighter', 4, 2, 12, 220, 35, 44, 12, 0, 60, 12, 3, 0, 1, 4, 400, 1400, 10, 140, 12, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (6, 'hell_hound', 5, 2, 38, 1400, 125, 130, 55, 0, 190, 45, 3, 0, 1, 4, 400, 1200, 10, 190, 14, 4, 0, ARRAY[0, 0, 0, 3]::smallint[]),
    (7, 'lich', 6, 2, 14, 260, 45, 52, 14, 0, 70, 14, 3, 2, 4, 7, 400, 2000, 10, 150, 12, 5, 0, ARRAY[0, 0, 0, 1]::smallint[]),
    (8, 'giant', 7, 2, 17, 500, 60, 70, 18, 0, 85, 18, 2, 0, 2, 3, 400, 2200, 10, 150, 12, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (9, 'thunder_lich', 9, 2, 44, 2000, 140, 145, 70, 0, 220, 55, 3, 3, 4, 7, 400, 2200, 10, 190, 14, 3, 0, ARRAY[0, 0, 3, 0]::smallint[]),
    (10, 'skeleton_warrior', 14, 2, 19, 600, 70, 78, 22, 0, 95, 22, 2, 0, 1, 4, 400, 1400, 10, 160, 12, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (11, 'goblin', 26, 2, 3, 60, 9, 11, 2, 0, 15, 2, 2, 0, 1, 4, 400, 1800, 10, 120, 10, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (12, 'beetle_monster', 28, 2, 10, 180, 30, 40, 10, 0, 50, 10, 3, 0, 1, 5, 400, 1600, 10, 140, 10, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (13, 'hunter', 29, 2, 13, 240, 40, 48, 13, 0, 65, 13, 3, 0, 4, 4, 400, 1600, 10, 140, 12, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (14, 'forest_monster', 30, 2, 15, 320, 50, 58, 15, 0, 75, 15, 3, 0, 1, 4, 400, 1600, 10, 150, 12, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (15, 'agon', 31, 2, 16, 400, 55, 62, 16, 0, 80, 16, 2, 0, 1, 4, 400, 1400, 10, 150, 12, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (16, 'stone_golem', 32, 2, 18, 550, 65, 74, 20, 0, 90, 20, 2, 0, 2, 3, 400, 2200, 10, 160, 12, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (17, 'elite_goblin', 33, 2, 8, 140, 22, 32, 8, 0, 40, 8, 3, 0, 1, 5, 400, 1600, 10, 130, 10, 5, 0, ARRAY[0, 0, 0, 0]::smallint[]),
    (18, 'red_dragon', 42, 2, 149, 9999999, 99999, 200000, 500000, 5000, 99999, 50000, 3, 150, 3, 5, 400, 50000, 10, 120, 10, 4, 0, ARRAY[9, 7, 9, 9]::smallint[])
) AS seed(position, monster_key, monster_number, attribute, level, life, minimum_damage, maximum_damage, defense, magic_defense, accuracy, evasion, move_range, attack_type, attack_range, view_range, move_milliseconds, attack_milliseconds, respawn_seconds, item_rate, money_rate, max_item_level, skill_number, resistances)
WHERE catalog.generation = 'season-1' AND catalog.revision = 1;

INSERT INTO monster_spawn_areas (monster_catalog_id, position, area_key, monster_key, map_number, distance, start_x, start_y, end_x, end_y, facing, monster_count)
SELECT catalog.id, seed.*
FROM monster_catalogs AS catalog CROSS JOIN (VALUES
    (1, 'spot_001', 'budge_dragon', 0, 5, 178, 127, 179, 128, 255, 15),
    (2, 'spot_002', 'skeleton_warrior', 0, 5, 133, 173, 134, 174, 254, 15),
    (3, 'spot_003', 'thunder_lich', 0, 5, 131, 176, 132, 177, 254, 15),
    (4, 'spot_004', 'elite_bull_fighter', 0, 5, 92, 127, 93, 94, 254, 15),
    (5, 'spot_005', 'hell_hound', 0, 5, 89, 127, 88, 128, 254, 15),
    (6, 'spot_006', 'bull_fighter', 0, 5, 180, 127, 181, 128, 254, 15),
    (7, 'spot_007', 'beetle_monster', 3, 5, 156, 115, 157, 116, 254, 15),
    (8, 'spot_008', 'agon', 3, 5, 155, 116, 156, 117, 254, 15),
    (9, 'spot_009', 'stone_golem', 3, 5, 207, 133, 208, 134, 254, 15),
    (10, 'spot_010', 'spider', 0, 30, 180, 90, 226, 244, 255, 80),
    (11, 'spot_011', 'budge_dragon', 0, 30, 180, 90, 226, 244, 255, 80),
    (12, 'spot_012', 'budge_dragon', 0, 30, 135, 20, 240, 88, 255, 80),
    (13, 'spot_013', 'bull_fighter', 0, 30, 135, 20, 240, 88, 255, 45),
    (14, 'spot_014', 'lich', 0, 30, 95, 168, 175, 244, 255, 20),
    (15, 'spot_015', 'skeleton_warrior', 0, 30, 95, 168, 175, 244, 255, 15),
    (16, 'spot_016', 'hound', 0, 30, 8, 11, 94, 244, 255, 45),
    (17, 'spot_017', 'elite_bull_fighter', 0, 30, 8, 11, 94, 244, 255, 45),
    (18, 'spot_018', 'giant', 0, 30, 8, 11, 60, 80, 255, 15),
    (19, 'spot_019', 'red_dragon', 0, 10, 198, 108, 199, 109, 255, 1),
    (20, 'spot_020', 'goblin', 3, 30, 128, 0, 251, 128, 255, 45),
    (21, 'spot_021', 'beetle_monster', 3, 30, 0, 0, 128, 128, 255, 50),
    (22, 'spot_022', 'hunter', 3, 30, 0, 0, 128, 128, 255, 55),
    (23, 'spot_023', 'forest_monster', 3, 30, 0, 128, 251, 245, 255, 55),
    (24, 'spot_024', 'agon', 3, 30, 0, 128, 251, 245, 255, 55),
    (25, 'spot_025', 'stone_golem', 3, 30, 128, 128, 251, 245, 255, 55),
    (26, 'spot_026', 'elite_goblin', 3, 30, 0, 128, 128, 245, 255, 55)
) AS seed(position, area_key, monster_key, map_number, distance, start_x, start_y, end_x, end_y, facing, monster_count)
WHERE catalog.generation = 'season-1' AND catalog.revision = 1;
