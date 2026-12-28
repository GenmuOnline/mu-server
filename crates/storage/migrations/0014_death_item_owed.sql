ALTER TABLE items
    ADD COLUMN death_owed_run uuid,
    ADD CONSTRAINT items_death_owed_location_check CHECK (
        death_owed_run IS NULL OR location IN ('inventory', 'equipment')
    ) NOT VALID;

ALTER TABLE items VALIDATE CONSTRAINT items_death_owed_location_check;
