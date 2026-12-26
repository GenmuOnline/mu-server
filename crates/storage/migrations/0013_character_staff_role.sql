ALTER TABLE characters ADD COLUMN staff_role text
    CHECK (staff_role IN ('moderator', 'game_master', 'administrator'));

COMMENT ON COLUMN characters.staff_role IS
    'Global staff role assigned manually to this character. Existing account_roles rows are preserved. Only administrator rows still grant VIP admission. Assign character permissions explicitly on this column.';
