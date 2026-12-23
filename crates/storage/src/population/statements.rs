pub(super) const READ: &str = r#"
SELECT catalog.revision,
    COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
            'key', monster_key, 'number', monster_number, 'attribute', attribute, 'level', level, 'life', life,
            'damage', jsonb_build_array(minimum_damage, maximum_damage), 'defense', defense,
            'magic_defense', magic_defense, 'accuracy', accuracy, 'evasion', evasion, 'move_range', move_range,
            'attack_type', attack_type, 'attack_range', attack_range, 'view_range', view_range,
            'move_milliseconds', move_milliseconds, 'attack_milliseconds', attack_milliseconds,
            'respawn_seconds', respawn_seconds, 'item_rate', item_rate, 'money_rate', money_rate,
            'max_item_level', max_item_level, 'skill', skill_number, 'resistances', to_jsonb(resistances)
        ) ORDER BY position)
        FROM monster_definitions WHERE monster_catalog_id = catalog.id
    ), '[]'::jsonb)::text AS monsters,
    COALESCE((
        SELECT jsonb_agg(jsonb_strip_nulls(jsonb_build_object(
            'id', area_key, 'monster', monster_key, 'map', map_number, 'distance', distance,
            'start', jsonb_build_array(start_x, start_y), 'end', jsonb_build_array(end_x, end_y),
            'facing', facing, 'count', monster_count, 'life', life, 'respawn_seconds', respawn_seconds
        )) ORDER BY position)
        FROM monster_spawn_areas WHERE monster_catalog_id = catalog.id
    ), '[]'::jsonb)::text AS rows
FROM monster_catalogs AS catalog
WHERE catalog.generation = $1 AND ($2::bigint IS NULL OR catalog.revision = $2::bigint)
ORDER BY catalog.revision DESC
LIMIT 1"#;

pub(super) const HISTORY: &str = "SELECT revision FROM monster_catalogs WHERE generation = $1 ORDER BY revision DESC";

pub(super) const CLAIM_REVISION: &str = r#"
INSERT INTO monster_catalogs (generation, revision)
SELECT $1, $2::bigint + 1
WHERE $2::bigint = COALESCE((SELECT max(revision) FROM monster_catalogs WHERE generation = $1), 0)
ON CONFLICT (generation, revision) DO NOTHING
RETURNING id, revision"#;

pub(super) const INSERT_DEFINITIONS: &str = r#"
INSERT INTO monster_definitions (
    monster_catalog_id, position, monster_key, monster_number, attribute, level, life, minimum_damage,
    maximum_damage, defense, magic_defense, accuracy, evasion, move_range, attack_type, attack_range, view_range,
    move_milliseconds, attack_milliseconds, respawn_seconds, item_rate, money_rate, max_item_level, skill_number,
    resistances
)
SELECT $1, item.position, record.key, record.number, record.attribute, record.level, record.life,
    (item.value #>> '{damage,0}')::bigint, (item.value #>> '{damage,1}')::bigint, record.defense,
    record.magic_defense, record.accuracy, record.evasion, record.move_range, record.attack_type,
    record.attack_range, record.view_range, record.move_milliseconds, record.attack_milliseconds,
    record.respawn_seconds, record.item_rate, record.money_rate, record.max_item_level, record.skill,
    ARRAY(
        SELECT resistance.value::smallint
        FROM jsonb_array_elements_text(item.value -> 'resistances') WITH ORDINALITY AS resistance(value, position)
        ORDER BY resistance.position
    )
FROM jsonb_array_elements($2::text::jsonb) WITH ORDINALITY AS item(value, position)
CROSS JOIN LATERAL jsonb_to_record(item.value) AS record(
    key text, number integer, attribute smallint, level integer, life bigint, defense bigint, magic_defense bigint,
    accuracy bigint, evasion bigint, move_range smallint, attack_type integer, attack_range smallint,
    view_range smallint, move_milliseconds bigint, attack_milliseconds bigint, respawn_seconds bigint,
    item_rate bigint, money_rate bigint, max_item_level smallint, skill integer
)"#;

pub(super) const INSERT_AREAS: &str = r#"
INSERT INTO monster_spawn_areas (
    monster_catalog_id, position, area_key, monster_key, map_number, distance, start_x, start_y, end_x, end_y,
    facing, monster_count, life, respawn_seconds
)
SELECT $1, item.position, record.id, record.monster, record.map, record.distance,
    (item.value #>> '{start,0}')::smallint, (item.value #>> '{start,1}')::smallint,
    (item.value #>> '{end,0}')::smallint, (item.value #>> '{end,1}')::smallint,
    record.facing, record.count, record.life, record.respawn_seconds
FROM jsonb_array_elements($2::text::jsonb) WITH ORDINALITY AS item(value, position)
CROSS JOIN LATERAL jsonb_to_record(item.value) AS record(
    id text, monster text, map smallint, distance smallint, facing smallint, count integer, life bigint,
    respawn_seconds bigint
)"#;
