ALTER TABLE item_options ADD CONSTRAINT item_options_named_rank_check CHECK (
    CASE
        WHEN definition IN ('additional', 'excellent', 'wing_special') THEN false
        WHEN definition IN ('additional_damage', 'additional_blocking', 'additional_life_recovery') THEN rank <= 7
        WHEN definition IN ('skill', 'luck') OR definition ~ '^(excellent|wing)_' THEN rank = 1
        ELSE true
    END
) NOT VALID;

DO $$
DECLARE
    unrecognized record;
BEGIN
    SELECT i.id, i.definition AS item, o.definition AS option, o.rank
    INTO unrecognized
    FROM item_options o
    JOIN items i ON i.id = o.item_id
    WHERE NOT (
        i.definition IN ('kris', 'small_axe', 'short_bow', 'short_sword', 'small_shield', 'wings_of_dragon')
        AND CASE o.definition
            WHEN 'skill' THEN i.definition = 'short_bow' AND o.rank = 1
            WHEN 'luck' THEN o.rank = 1
            WHEN 'additional' THEN o.rank BETWEEN 1 AND 7
            WHEN 'excellent' THEN i.definition <> 'wings_of_dragon' AND o.rank BETWEEN 1 AND 63
            WHEN 'wing_special' THEN i.definition = 'wings_of_dragon' AND (o.rank & ~39) = 0
            ELSE false
        END
    )
    ORDER BY i.id, o.definition
    LIMIT 1;

    IF FOUND THEN
        RAISE EXCEPTION 'item_options: cannot convert item % (%), option % with rank %',
            unrecognized.id, unrecognized.item, unrecognized.option, unrecognized.rank;
    END IF;
END $$;

WITH legacy AS (
    DELETE FROM item_options
    WHERE definition IN ('additional', 'excellent', 'wing_special')
    RETURNING item_id, definition, rank
), bits (weapon, shield, wing, mask) AS (
    VALUES
        ('excellent_mana_per_kill', 'excellent_zen', 'wing_maximum_life', 1),
        ('excellent_life_per_kill', 'excellent_blocking', 'wing_maximum_mana', 2),
        ('excellent_attack_speed', 'excellent_reflect', 'wing_ignore_defense', 4),
        ('excellent_damage_percent', 'excellent_damage_reduction', NULL, 8),
        ('excellent_damage_by_level', 'excellent_maximum_mana', NULL, 16),
        ('excellent_rate', 'excellent_maximum_life', NULL, 32)
)
INSERT INTO item_options (item_id, definition, rank)
SELECT o.item_id,
    CASE
        WHEN i.definition = 'small_shield' THEN 'additional_blocking'
        WHEN i.definition = 'wings_of_dragon' AND (coalesce(w.rank, 0) & 32) = 0 THEN 'additional_life_recovery'
        ELSE 'additional_damage'
    END,
    o.rank
FROM legacy o
JOIN items i ON i.id = o.item_id
LEFT JOIN legacy w ON w.item_id = o.item_id AND w.definition = 'wing_special'
WHERE o.definition = 'additional'
UNION ALL
SELECT o.item_id,
    CASE
        WHEN o.definition = 'wing_special' THEN b.wing
        WHEN i.definition = 'small_shield' THEN b.shield
        ELSE b.weapon
    END,
    1
FROM legacy o
JOIN items i ON i.id = o.item_id
JOIN bits b ON (o.rank & b.mask) <> 0
WHERE o.definition IN ('excellent', 'wing_special')
    AND (o.definition <> 'wing_special' OR b.wing IS NOT NULL)
UNION ALL
SELECT w.item_id, 'wing_additional_damage_selected', 1
FROM legacy w
WHERE w.definition = 'wing_special' AND (w.rank & 32) <> 0
    AND NOT EXISTS (
        SELECT FROM legacy a WHERE a.item_id = w.item_id AND a.definition = 'additional'
    );

ALTER TABLE item_options VALIDATE CONSTRAINT item_options_named_rank_check;
