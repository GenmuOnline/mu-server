-- The five species an elf summons that the first catalog lacks, as a revision on top of whatever is published.
WITH previous AS (
    SELECT id, revision
    FROM monster_catalogs
    WHERE generation = 'season-1'
    ORDER BY revision DESC
    LIMIT 1
),
missing AS (
    SELECT seed.*, previous.id AS previous_id
    FROM previous CROSS JOIN (VALUES
        (1, 'dark_knight', 10, 2, 48, 3000, 150, 155, 80, 0, 240, 70, 3, 0, 1, 5, 400, 1400, 10, 200, 14, 3, 0, ARRAY[3, 3, 3, 3]::smallint[]),
        (2, 'elite_yeti', 20, 2, 36, 1200, 120, 125, 50, 0, 180, 43, 3, 0, 1, 6, 400, 1400, 10, 180, 14, 4, 0, ARRAY[0, 3, 0, 0]::smallint[]),
        (3, 'assassin', 21, 2, 26, 800, 95, 100, 33, 0, 130, 33, 2, 0, 1, 7, 400, 2000, 10, 180, 14, 4, 0, ARRAY[0, 0, 0, 0]::smallint[]),
        (4, 'bali', 150, 2, 55, 15000, 165, 200, 300, 0, 260, 75, 3, 0, 1, 7, 400, 1600, 10, 160, 10, 3, 0, ARRAY[6, 6, 6, 6]::smallint[]),
        (5, 'soldier', 151, 2, 44, 10000, 145, 180, 250, 0, 290, 86, 3, 0, 4, 7, 400, 1600, 10, 160, 10, 3, 0, ARRAY[6, 6, 6, 6]::smallint[])
    ) AS seed(ordinal, monster_key, monster_number, attribute, level, life, minimum_damage, maximum_damage, defense, magic_defense, accuracy, evasion, move_range, attack_type, attack_range, view_range, move_milliseconds, attack_milliseconds, respawn_seconds, item_rate, money_rate, max_item_level, skill_number, resistances)
    -- A species an operator already published under the same key or number stays as they wrote it.
    WHERE NOT EXISTS (
        SELECT 1
        FROM monster_definitions AS kept
        WHERE kept.monster_catalog_id = previous.id
          AND (kept.monster_key = seed.monster_key OR kept.monster_number = seed.monster_number)
    )
),
published AS (
    INSERT INTO monster_catalogs (generation, revision)
    SELECT 'season-1', revision + 1
    FROM previous
    WHERE EXISTS (SELECT 1 FROM missing)
    RETURNING id
),
carried_species AS (
    INSERT INTO monster_definitions (monster_catalog_id, position, monster_key, monster_number, attribute, level, life, minimum_damage, maximum_damage, defense, magic_defense, accuracy, evasion, move_range, attack_type, attack_range, view_range, move_milliseconds, attack_milliseconds, respawn_seconds, item_rate, money_rate, max_item_level, skill_number, resistances)
    SELECT published.id, kept.position, kept.monster_key, kept.monster_number, kept.attribute, kept.level, kept.life, kept.minimum_damage, kept.maximum_damage, kept.defense, kept.magic_defense, kept.accuracy, kept.evasion, kept.move_range, kept.attack_type, kept.attack_range, kept.view_range, kept.move_milliseconds, kept.attack_milliseconds, kept.respawn_seconds, kept.item_rate, kept.money_rate, kept.max_item_level, kept.skill_number, kept.resistances
    FROM published CROSS JOIN previous
    JOIN monster_definitions AS kept ON kept.monster_catalog_id = previous.id
),
added_species AS (
    INSERT INTO monster_definitions (monster_catalog_id, position, monster_key, monster_number, attribute, level, life, minimum_damage, maximum_damage, defense, magic_defense, accuracy, evasion, move_range, attack_type, attack_range, view_range, move_milliseconds, attack_milliseconds, respawn_seconds, item_rate, money_rate, max_item_level, skill_number, resistances)
    SELECT published.id,
        (SELECT max(position) FROM monster_definitions WHERE monster_catalog_id = missing.previous_id)
            + row_number() OVER (ORDER BY missing.ordinal),
        missing.monster_key, missing.monster_number, missing.attribute, missing.level, missing.life, missing.minimum_damage, missing.maximum_damage, missing.defense, missing.magic_defense, missing.accuracy, missing.evasion, missing.move_range, missing.attack_type, missing.attack_range, missing.view_range, missing.move_milliseconds, missing.attack_milliseconds, missing.respawn_seconds, missing.item_rate, missing.money_rate, missing.max_item_level, missing.skill_number, missing.resistances
    FROM published CROSS JOIN missing
)
INSERT INTO monster_spawn_areas (monster_catalog_id, position, area_key, monster_key, map_number, distance, start_x, start_y, end_x, end_y, facing, monster_count, life, respawn_seconds)
SELECT published.id, kept.position, kept.area_key, kept.monster_key, kept.map_number, kept.distance, kept.start_x, kept.start_y, kept.end_x, kept.end_y, kept.facing, kept.monster_count, kept.life, kept.respawn_seconds
FROM published CROSS JOIN previous
JOIN monster_spawn_areas AS kept ON kept.monster_catalog_id = previous.id;
