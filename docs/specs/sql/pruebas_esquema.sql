-- Qué tiene que aceptar y qué tiene que rechazar el esquema. Lo corre revisar_esquema.sh. Corta en la primera diferencia.
\set ON_ERROR_STOP on
CREATE FUNCTION pg_temp.must_fail(title text, statement text, expected text) RETURNS text LANGUAGE plpgsql AS $$
BEGIN
    BEGIN
        EXECUTE statement;
        SET CONSTRAINTS ALL IMMEDIATE;                                  -- lo que se comprueba al confirmar
    EXCEPTION WHEN integrity_constraint_violation THEN
        IF SQLSTATE <> expected THEN RAISE EXCEPTION 'PRUEBA: % falló por otro motivo: % %', title, SQLSTATE, SQLERRM; END IF;
        RETURN 'rechaza: ' || title;
    END;
    RAISE EXCEPTION 'PRUEBA: tenía que rechazar: %', title;
END $$;

INSERT INTO accounts (login_name, password_hash) VALUES ('ana', '$argon2id$x'), ('beto', '$argon2id$x');
INSERT INTO characters (account_id, slot, name, class, strength, agility, vitality, energy, current_health, current_mana, map_number, position_x, position_y)
SELECT a, s, n, 'dark_knight', 28, 20, 25, 10, 110, 20, 0, 130, 130 FROM (VALUES (1, 0, 'Ana'), (1, 1, 'AnaDos'), (2, 0, 'Beto')) v(a, s, n);
INSERT INTO vaults (account_id) VALUES (1);
INSERT INTO items (id, character_id, slot, item_group, item_number, durability) VALUES
    ('00000000-0000-7000-8000-000000000001', 1, 0, 0, 3, 27), ('00000000-0000-7000-8000-000000000002', 1, 1, 0, 5, 30), ('00000000-0000-7000-8000-000000000003', 3, 0, 7, 1, 40);
INSERT INTO item_options (item_id, option_type) VALUES ('00000000-0000-7000-8000-000000000001', 'luck');

\echo '-- acepta'
BEGIN;      -- intercambiar dos ítems de lugar
SET CONSTRAINTS ALL DEFERRED;
UPDATE items SET slot = 1 - slot WHERE character_id = 1;
COMMIT;
BEGIN;      -- comercio: cada ítem cambia de dueño
SET CONSTRAINTS ALL DEFERRED;
UPDATE items SET character_id = 3, slot = 0 WHERE id = '00000000-0000-7000-8000-000000000002';
UPDATE items SET character_id = 1, slot = 0 WHERE id = '00000000-0000-7000-8000-000000000003';
COMMIT;
UPDATE items SET character_id = NULL, slot = NULL WHERE id = '00000000-0000-7000-8000-000000000001';        -- tirar
UPDATE items SET character_id = 3, slot = 5 WHERE id = '00000000-0000-7000-8000-000000000001';              -- levantar, otro
UPDATE items SET character_id = NULL, vault_id = 1, slot = 0 WHERE id = '00000000-0000-7000-8000-000000000001';   -- al baúl
DO $$ BEGIN ASSERT (SELECT count(*) FROM items) = 3 AND (SELECT count(*) FROM item_options) = 1, 'se perdió un ítem o su opción'; END $$;
BEGIN;      -- crear un gremio con su maestro
INSERT INTO guilds (name, master_character_id, emblem) VALUES ('Lobos', 1, decode(repeat('00', 32), 'hex'));
INSERT INTO guild_members (character_id, guild_id) VALUES (1, 1), (3, 1);
COMMIT;
DELETE FROM guild_members WHERE character_id = 3;       -- se va un miembro
INSERT INTO account_grants (account_id, attribute, value, starts_at, expires_at) VALUES      -- VIP por 30 días, renovado antes de vencer
    (1, 'vip', 1, '2027-01-01', '2027-01-31'), (1, 'vip', 1, '2027-01-31', '2027-03-02');
DO $$ DECLARE d timestamptz; BEGIN
    FOREACH d IN ARRAY ARRAY['2027-01-15', '2027-01-31', '2027-02-15']::timestamptz[] LOOP
        ASSERT (SELECT sum(value) FROM account_grants WHERE account_id = 1 AND attribute = 'vip' AND starts_at <= d AND (expires_at IS NULL OR expires_at > d)) = 1, 'renovar subió o cortó el nivel';
    END LOOP;
END $$;
\echo 'intercambiar, comerciar, tirar, levantar, guardar en el baúl, crear gremio, irse del gremio, renovar el VIP'

\echo '-- rechaza'
SELECT pg_temp.must_fail('dos ítems en la misma casilla', $q$INSERT INTO items (id, character_id, slot, item_group, item_number, durability) VALUES (gen_random_uuid(), 3, 0, 0, 0, 1)$q$, '23505');
SELECT pg_temp.must_fail('un ítem en dos lugares', $q$UPDATE items SET character_id = 1 WHERE vault_id = 1$q$, '23514');
SELECT pg_temp.must_fail('un ítem con dueño y sin casilla', $q$UPDATE items SET slot = NULL WHERE vault_id = 1$q$, '23514');
SELECT pg_temp.must_fail('un ítem en el piso con casilla', $q$UPDATE items SET vault_id = NULL WHERE vault_id = 1$q$, '23514');
SELECT pg_temp.must_fail('repetir el alta de un ítem', $q$INSERT INTO items (id, item_group, item_number, durability) VALUES ('00000000-0000-7000-8000-000000000001', 0, 0, 1)$q$, '23505');
SELECT pg_temp.must_fail('zen negativo', $q$UPDATE characters SET zen = -1 WHERE id = 1$q$, '23514');
SELECT pg_temp.must_fail('mismo nombre con otra mayúscula', $q$UPDATE characters SET name = 'ANA' WHERE id = 3$q$, '23505');
SELECT pg_temp.must_fail('nombre con espacio al final', $q$UPDATE characters SET name = 'Ana ' WHERE id = 1$q$, '23514');
SELECT pg_temp.must_fail('contraseña en texto plano', $q$UPDATE accounts SET password_hash = '1234' WHERE id = 1$q$, '23514');
SELECT pg_temp.must_fail('borrar al maestro de un gremio', $q$DELETE FROM characters WHERE id = 1$q$, '23503');
SELECT pg_temp.must_fail('sacar al maestro de su gremio', $q$DELETE FROM guild_members WHERE character_id = 1$q$, '23503');
SELECT pg_temp.must_fail('un maestro que no es miembro', $q$UPDATE guilds SET master_character_id = 2$q$, '23503');
SELECT pg_temp.must_fail('un gremio sin miembros', $q$INSERT INTO guilds (name, master_character_id, emblem) VALUES ('Osos', 2, decode(repeat('00', 32), 'hex'))$q$, '23503');
SELECT pg_temp.must_fail('estar en dos gremios', $q$INSERT INTO guild_members (character_id, guild_id) VALUES (1, 1)$q$, '23505');
SELECT pg_temp.must_fail('un permiso que vence antes de empezar', $q$INSERT INTO account_grants (account_id, attribute, value, starts_at, expires_at) VALUES (1, 'vip', 1, '2027-02-01', '2027-01-01')$q$, '23514');
SELECT pg_temp.must_fail('jugar con el personaje de otra cuenta', $q$INSERT INTO worlds (id, name, address, port, max_players) VALUES (2, 'B', 'x', 55902, 500); INSERT INTO account_sessions (account_id, world_id, token, character_id) VALUES (1, 2, gen_random_uuid(), 3)$q$, '23503');
SELECT pg_temp.must_fail('la misma cuenta conectada dos veces', $q$INSERT INTO worlds (id, name, address, port, max_players) VALUES (1, 'A', 'x', 55901, 500); INSERT INTO account_sessions VALUES (1, 1, gen_random_uuid()), (1, 1, gen_random_uuid())$q$, '23505');
