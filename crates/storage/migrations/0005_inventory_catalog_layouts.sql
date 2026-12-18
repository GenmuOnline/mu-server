CREATE TABLE inventory_catalog_layouts (
    definition    text     PRIMARY KEY CHECK (definition ~ '^[a-z][a-z0-9_]*$'),
    width         smallint NOT NULL CHECK (width BETWEEN 1 AND 8),
    height        smallint NOT NULL CHECK (height BETWEEN 1 AND 8),
    client_group  smallint NOT NULL CHECK (client_group BETWEEN 0 AND 255),
    client_number smallint NOT NULL CHECK (client_number BETWEEN 0 AND 255),
    client_level  smallint CHECK (client_level BETWEEN 0 AND 255)
);

ALTER TABLE items ADD CONSTRAINT items_location_slot_check CHECK (
    (location = 'equipment' AND slot BETWEEN 0 AND 11)
    OR (location = 'inventory' AND slot BETWEEN 0 AND 63)
) NOT VALID;

ALTER TABLE items VALIDATE CONSTRAINT items_location_slot_check;
