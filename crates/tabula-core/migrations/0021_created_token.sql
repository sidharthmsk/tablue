-- Records made through an access token note which one (#143), so query_rows
-- can find "rows this token created". `_created_by` still names the token's
-- owner. Tables whose relation has gone missing are skipped.

DO $$
DECLARE
  r record;
BEGIN
  FOR r IN
    SELECT p.db_schema, t.db_name
    FROM tabula.tables t JOIN tabula.projects p ON p.id = t.project_id
  LOOP
    IF to_regclass(format('%I.%I', r.db_schema, r.db_name)) IS NOT NULL THEN
      EXECUTE format('ALTER TABLE %I.%I ADD COLUMN IF NOT EXISTS _created_token text',
                     r.db_schema, r.db_name);
    END IF;
  END LOOP;
END $$;
