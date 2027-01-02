-- What the schema must accept and reject. Run by check_schema.sh.
\set ON_ERROR_STOP on
CREATE FUNCTION pg_temp.must_fail(title text, statement text, expected text) RETURNS text LANGUAGE plpgsql AS $$
BEGIN
    BEGIN
        EXECUTE statement;
        SET CONSTRAINTS ALL IMMEDIATE;                                  -- what is checked at commit
    EXCEPTION WHEN integrity_constraint_violation THEN
        IF SQLSTATE <> expected THEN RAISE EXCEPTION 'CHECK: % failed for another reason: % %', title, SQLSTATE, SQLERRM; END IF;
        RETURN 'rejects: ' || title;
    END;
    RAISE EXCEPTION 'CHECK: should have rejected: %', title;
END $$;

INSERT INTO accounts (login_name, password_hash) VALUES ('ana', '$argon2id$x'), ('beto', '$argon2id$x');
INSERT INTO characters (account_id, slot, name, class, strength, agility, vitality, energy, current_health, current_mana, map_number, position_x, position_y)
SELECT a, s, n, 'dark_knight', 28, 20, 25, 10, 110, 20, 0, 130, 130 FROM (VALUES (1, 0, 'Ana'), (1, 1, 'AnaDos'), (2, 0, 'Beto')) v(a, s, n);
INSERT INTO vaults (account_id) VALUES (1);
INSERT INTO items (id, character_id, location, slot, definition, level, durability) VALUES
    ('00000000-0000-7000-8000-000000000001', 1, 'inventory', 0, 'katana', 0, 27),
    ('00000000-0000-7000-8000-000000000002', 1, 'inventory', 1, 'blade', 0, 30),
    ('00000000-0000-7000-8000-000000000003', 3, 'inventory', 0, 'dragon_helm', 0, 40);
INSERT INTO item_options (item_id, definition, rank) VALUES ('00000000-0000-7000-8000-000000000001', 'luck', 1);

\echo '-- accepts'
BEGIN;      -- swap two items
SET CONSTRAINTS ALL DEFERRED;
UPDATE items SET slot = 1 - slot WHERE character_id = 1;
COMMIT;
BEGIN;      -- trade: each item changes owner
SET CONSTRAINTS ALL DEFERRED;
UPDATE items SET character_id = 3, slot = 0 WHERE id = '00000000-0000-7000-8000-000000000002';
UPDATE items SET character_id = 1, slot = 0 WHERE id = '00000000-0000-7000-8000-000000000003';
COMMIT;
UPDATE items SET location = 'equipment', slot = 11 WHERE id = '00000000-0000-7000-8000-000000000001';
UPDATE items SET slot = 63 WHERE id = '00000000-0000-7000-8000-000000000003';
INSERT INTO inventory_catalog_layouts (definition, width, height, client_group, client_number, client_level)
VALUES ('kris', 1, 2, 0, 0, NULL), ('box_of_kundun_1', 1, 1, 14, 11, 8);
DO $$ BEGIN ASSERT (SELECT count(*) FROM items) = 3 AND (SELECT count(*) FROM item_options) = 1, 'an item or its option was lost'; END $$;
BEGIN;      -- create a guild with its master
INSERT INTO guilds (name, master_character_id, emblem) VALUES ('Wolves', 1, decode(repeat('00', 32), 'hex'));
INSERT INTO guild_members (character_id, guild_id) VALUES (1, 1), (3, 1);
COMMIT;
DELETE FROM guild_members WHERE character_id = 3;       -- a member leaves
INSERT INTO account_vip_grants (account_id, package, starts_at, expires_at) VALUES      -- VIP for 30 days, renewed before it expires
    (1, 'vip', '2027-01-01', '2027-01-31'), (1, 'vip', '2027-01-31', '2027-03-02');
DO $$ DECLARE d timestamptz; BEGIN
    FOREACH d IN ARRAY ARRAY['2027-01-15', '2027-01-31', '2027-02-15']::timestamptz[] LOOP
        ASSERT (SELECT count(*) FROM account_vip_grants WHERE account_id = 1 AND package = 'vip' AND starts_at <= d AND expires_at > d) = 1, 'renewing raised or interrupted the level';
    END LOOP;
END $$;
\echo 'swap, move between characters, equip, create a guild, leave a guild, renew VIP'

BEGIN;
UPDATE characters SET deleted_at = now(), slot = NULL WHERE id = 1;
UPDATE characters SET slot = 0 WHERE id = 2;
SET CONSTRAINTS ALL IMMEDIATE;
ROLLBACK;
\echo 'reuse the slot of a deleted character'

INSERT INTO worlds (id, name, address, port, max_players) VALUES (0, 'C', 'x', 55903, 500);
UPDATE worlds SET run_id = gen_random_uuid() WHERE id = 0;
BEGIN;
UPDATE items SET character_id = NULL, location = 'ground', slot = NULL, ground_world_id = 0,
    ground_run_id = (SELECT run_id FROM worlds WHERE id = 0), ground_map = 0, ground_x = 130, ground_y = 130
WHERE id = '00000000-0000-7000-8000-000000000001';
SELECT pg_temp.must_fail('ground item with a character', $q$UPDATE items SET character_id = 1 WHERE location = 'ground'$q$, '23514');
SELECT pg_temp.must_fail('ground item without a run', $q$UPDATE items SET ground_run_id = NULL WHERE location = 'ground'$q$, '23514');
SELECT pg_temp.must_fail('ground item outside a map', $q$UPDATE items SET ground_x = 256 WHERE location = 'ground'$q$, '23514');
SELECT pg_temp.must_fail('ground item in a missing world', $q$UPDATE items SET ground_world_id = 99 WHERE location = 'ground'$q$, '23503');
INSERT INTO applied_operations (id, kind, character_ids, command, outcome)
VALUES ('00000000-0000-7000-8000-000000000099', 'ground', ARRAY[1], '\x00', 'applied');
INSERT INTO item_history_entries (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot,
    to_ground_world_id, to_ground_run_id, to_ground_map, to_ground_x, to_ground_y)
SELECT '00000000-0000-7000-8000-000000000099', id, 'moved', definition, 1, 'inventory', 0,
    ground_world_id, ground_run_id, ground_map, ground_x, ground_y FROM items WHERE location = 'ground';
INSERT INTO item_history_entries (operation_id, item_id, kind, definition, to_character_id, to_location, to_slot,
    from_ground_world_id, from_ground_run_id, from_ground_map, from_ground_x, from_ground_y)
SELECT '00000000-0000-7000-8000-000000000099', id, 'moved', definition, 1, 'inventory', 0,
    ground_world_id, ground_run_id, ground_map, ground_x, ground_y FROM items WHERE location = 'ground';
SELECT pg_temp.must_fail('history missing a character slot', $q$UPDATE item_history_entries SET from_slot = NULL WHERE from_character_id = 1$q$, '23514');
SELECT pg_temp.must_fail('history missing a ground run', $q$UPDATE item_history_entries SET from_ground_run_id = NULL WHERE from_ground_world_id IS NOT NULL$q$, '23514');
SELECT pg_temp.must_fail('history ground coordinate outside a map', $q$UPDATE item_history_entries SET to_ground_y = -1 WHERE to_ground_world_id IS NOT NULL$q$, '23514');
SELECT pg_temp.must_fail('history has two origins', $q$UPDATE item_history_entries SET from_character_id = 1, from_location = 'inventory', from_slot = 0 WHERE from_ground_world_id IS NOT NULL$q$, '23514');
DO $$ BEGIN ASSERT (SELECT count(*) FROM pg_constraint WHERE conrelid = 'item_history_entries'::regclass AND conname IN ('item_history_entries_from_check', 'item_history_entries_to_check') AND convalidated) = 2, 'vault-aware history shape checks are missing'; END $$;
ROLLBACK;
INSERT INTO account_roles (account_id, world_id, role, granted_by) VALUES
    (2, NULL, 'game_master', 'console'), (2, 0, 'moderator', 'console');
\echo 'grant a global role and a world role to the same account'

\echo '-- rejects'
SELECT pg_temp.must_fail('two items in the same slot', $q$INSERT INTO items (character_id, location, slot, definition, level, durability) VALUES (3, 'inventory', 0, 'kris', 0, 1)$q$, '23505');
SELECT pg_temp.must_fail('equipment past the last slot', $q$UPDATE items SET slot = 12 WHERE location = 'equipment'$q$, '23514');
SELECT pg_temp.must_fail('inventory past the last slot', $q$UPDATE items SET slot = 64 WHERE location = 'inventory'$q$, '23514');
SELECT pg_temp.must_fail('a negative equipment slot', $q$UPDATE items SET slot = -1 WHERE location = 'equipment'$q$, '23514');
SELECT pg_temp.must_fail('a negative inventory slot', $q$UPDATE items SET slot = -1 WHERE location = 'inventory'$q$, '23514');
SELECT pg_temp.must_fail('a footprint wider than the inventory', $q$UPDATE inventory_catalog_layouts SET width = 9 WHERE definition = 'kris'$q$, '23514');
SELECT pg_temp.must_fail('an item on the floor', $q$UPDATE items SET location = 'floor' WHERE character_id = 1$q$, '23514');
SELECT pg_temp.must_fail('an item without a slot', $q$UPDATE items SET slot = NULL WHERE character_id = 1$q$, '23514');
SELECT pg_temp.must_fail('an item without an owner', $q$UPDATE items SET character_id = NULL WHERE character_id = 1$q$, '23514');
SELECT pg_temp.must_fail('inserting the same item twice', $q$INSERT INTO items (id, character_id, location, slot, definition, level, durability) VALUES ('00000000-0000-7000-8000-000000000001', 1, 'inventory', 42, 'kris', 0, 1)$q$, '23505');
SELECT pg_temp.must_fail('an item identified by UUIDv4', $q$INSERT INTO items (id, character_id, location, slot, definition, level, durability) VALUES (gen_random_uuid(), 1, 'inventory', 42, 'kris', 0, 1)$q$, '23514');
SELECT pg_temp.must_fail('an item named by its number', $q$INSERT INTO items (character_id, location, slot, definition, level, durability) VALUES (1, 'inventory', 42, '0-3', 0, 1)$q$, '23514');
SELECT pg_temp.must_fail('the old option mask cannot be written', $q$INSERT INTO item_options (item_id, definition, rank) VALUES ('00000000-0000-7000-8000-000000000001', 'excellent', 48)$q$, '23514');
SELECT pg_temp.must_fail('an Excellent option represents one flag', $q$INSERT INTO item_options (item_id, definition, rank) VALUES ('00000000-0000-7000-8000-000000000001', 'excellent_rate', 2)$q$, '23514');
SELECT pg_temp.must_fail('the same option twice', $q$INSERT INTO item_options (item_id, definition, rank) VALUES ('00000000-0000-7000-8000-000000000001', 'luck', 1)$q$, '23505');
SELECT pg_temp.must_fail('negative zen', $q$UPDATE characters SET zen = -1 WHERE id = 1$q$, '23514');
SELECT pg_temp.must_fail('same name with different case', $q$UPDATE characters SET name = 'ANA' WHERE id = 3$q$, '23505');
SELECT pg_temp.must_fail('a name ending in a space', $q$UPDATE characters SET name = 'Ana ' WHERE id = 1$q$, '23514');
SELECT pg_temp.must_fail('a plain-text password', $q$UPDATE accounts SET password_hash = '1234' WHERE id = 1$q$, '23514');
SELECT pg_temp.must_fail('deleting a character who still owns an item', $q$DELETE FROM characters WHERE id = 3$q$, '23001');
SELECT pg_temp.must_fail('deleting a member of a guild', $q$DELETE FROM items WHERE character_id = 3; INSERT INTO guild_members (character_id, guild_id) VALUES (3, 1); DELETE FROM characters WHERE id = 3$q$, '23503');
SELECT pg_temp.must_fail('deleting the master of a guild', $q$DELETE FROM items WHERE character_id = 1; DELETE FROM characters WHERE id = 1$q$, '23503');
SELECT pg_temp.must_fail('removing the master from its guild', $q$DELETE FROM guild_members WHERE character_id = 1$q$, '23503');
SELECT pg_temp.must_fail('a master who is not a member', $q$UPDATE guilds SET master_character_id = 2$q$, '23503');
SELECT pg_temp.must_fail('a guild without members', $q$INSERT INTO guilds (name, master_character_id, emblem) VALUES ('Bears', 2, decode(repeat('00', 32), 'hex'))$q$, '23503');
SELECT pg_temp.must_fail('being in two guilds', $q$INSERT INTO guild_members (character_id, guild_id) VALUES (1, 1)$q$, '23505');
SELECT pg_temp.must_fail('two roles for the same account everywhere', $q$INSERT INTO account_roles (account_id, role, granted_by) VALUES (1, 'moderator', 'console'), (1, 'game_master', 'console')$q$, '23505');
SELECT pg_temp.must_fail('two roles for the same account in one world', $q$INSERT INTO account_roles (account_id, world_id, role, granted_by) VALUES (2, 0, 'administrator', 'console')$q$, '23505');
SELECT pg_temp.must_fail('an unknown role', $q$INSERT INTO account_roles (account_id, role, granted_by) VALUES (1, 'operator', 'console')$q$, '23514');
SELECT pg_temp.must_fail('a grant that expires before it starts', $q$INSERT INTO account_vip_grants (account_id, package, starts_at, expires_at) VALUES (1, 'vip', '2027-02-01', '2027-01-01')$q$, '23514');
SELECT pg_temp.must_fail('an infinite VIP expiry', $q$INSERT INTO account_vip_grants (account_id, package, starts_at, expires_at) VALUES (1, 'vip', now(), 'infinity')$q$, '23514');
SELECT pg_temp.must_fail('playing another account''s character', $q$INSERT INTO worlds (id, name, address, port, max_players) VALUES (2, 'B', 'x', 55902, 500); INSERT INTO account_sessions (account_id, world_id, token, character_id) VALUES (1, 2, gen_random_uuid(), 3)$q$, '23503');
SELECT pg_temp.must_fail('the same account online twice', $q$INSERT INTO worlds (id, name, address, port, max_players) VALUES (1, 'A', 'x', 55901, 500); INSERT INTO account_sessions VALUES (1, 1, gen_random_uuid()), (1, 1, gen_random_uuid())$q$, '23505');
SELECT pg_temp.must_fail('a deleted character with a slot', $q$UPDATE characters SET deleted_at = now() WHERE id = 1$q$, '23514');
SELECT pg_temp.must_fail('an active character without a slot', $q$UPDATE characters SET slot = NULL WHERE id = 1$q$, '23514');
