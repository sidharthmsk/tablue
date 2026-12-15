-- Live updates. Every user table and junction table gets AFTER statement
-- triggers (installed by the DDL and again at startup) that call these.

-- Sends one record change on `tabula_changes`. Postgres caps payloads at
-- 8,000 bytes, so anything bigger, or over 1,000 IDs, becomes "bulk".
CREATE FUNCTION tabula.send_record_change(tbl text, op text, ids text[]) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
  client text := nullif(current_setting('tabula.client', true), '');
  payload text;
BEGIN
  IF op <> 'bulk' AND cardinality(ids) <= 1000 THEN
    payload := json_build_object(
      'kind', 'record', 'table', tbl, 'op', op, 'ids', ids, 'client', client)::text;
  END IF;
  IF payload IS NULL OR octet_length(payload) > 7900 THEN
    payload := json_build_object(
      'kind', 'record', 'table', tbl, 'op', 'bulk', 'ids', ARRAY[]::text[], 'client', client)::text;
  END IF;
  PERFORM pg_notify('tabula_changes', payload);
END $$;

-- A user table's statement trigger. TG_ARGV[0] is the table's ID.
CREATE FUNCTION tabula.notify_records() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  ids text[];
BEGIN
  IF TG_OP = 'TRUNCATE' THEN
    PERFORM tabula.send_record_change(TG_ARGV[0], 'bulk', NULL);
    RETURN NULL;
  ELSIF TG_OP = 'DELETE' THEN
    SELECT array_agg(r._id) INTO ids FROM (SELECT _id FROM old_rows LIMIT 1001) r;
  ELSE
    SELECT array_agg(r._id) INTO ids FROM (SELECT _id FROM new_rows LIMIT 1001) r;
  END IF;
  IF ids IS NOT NULL THEN
    PERFORM tabula.send_record_change(TG_ARGV[0], lower(TG_OP), ids);
  END IF;
  RETURN NULL;
END $$;

-- A junction table's statement trigger: a change to links is an update to
-- the records they belong to. TG_ARGV[0] is the owning table's ID.
CREATE FUNCTION tabula.notify_links() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  ids text[];
BEGIN
  IF TG_OP = 'TRUNCATE' THEN
    PERFORM tabula.send_record_change(TG_ARGV[0], 'bulk', NULL);
    RETURN NULL;
  ELSIF TG_OP = 'INSERT' THEN
    SELECT array_agg(r.f) INTO ids FROM (SELECT DISTINCT _from FROM new_rows LIMIT 1001) r(f);
  ELSIF TG_OP = 'DELETE' THEN
    SELECT array_agg(r.f) INTO ids FROM (SELECT DISTINCT _from FROM old_rows LIMIT 1001) r(f);
  ELSE
    SELECT array_agg(r.f) INTO ids
    FROM (SELECT _from FROM old_rows UNION SELECT _from FROM new_rows LIMIT 1001) r(f);
  END IF;
  IF ids IS NOT NULL THEN
    PERFORM tabula.send_record_change(TG_ARGV[0], 'update', ids);
  END IF;
  RETURN NULL;
END $$;

-- Renumbering the manual order isn't an edit, so it leaves _updated_at alone.
CREATE OR REPLACE FUNCTION tabula.set_updated_at() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF current_setting('tabula.renumbering', true) IS DISTINCT FROM 'on' THEN
    NEW._updated_at := now();
  END IF;
  RETURN NEW;
END $$;
