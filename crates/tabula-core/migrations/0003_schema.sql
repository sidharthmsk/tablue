CREATE UNIQUE INDEX projects_name_key ON tabula.projects (lower(name));
CREATE UNIQUE INDEX tables_name_key ON tabula.tables (project_id, lower(name));

-- One row per field. `db_name` is the column in the user table, except for
-- links to many records, where it is the junction table in the same schema.
CREATE TABLE tabula.fields (
  id         text PRIMARY KEY,
  table_id   text NOT NULL REFERENCES tabula.tables(id) ON DELETE CASCADE,
  name       text NOT NULL,
  db_name    text NOT NULL,
  type       text NOT NULL CHECK (type IN ('text', 'longText', 'number', 'currency', 'singleSelect',
               'date', 'checkbox', 'link', 'user', 'email', 'phone', 'url')),
  options    jsonb NOT NULL DEFAULT '{}',
  is_primary boolean NOT NULL DEFAULT false,
  "order"    double precision NOT NULL,
  broken     boolean NOT NULL DEFAULT false,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX fields_table_id_idx ON tabula.fields (table_id);
CREATE UNIQUE INDEX fields_name_key ON tabula.fields (table_id, lower(name));
CREATE UNIQUE INDEX fields_db_name_key ON tabula.fields (table_id, db_name);
CREATE UNIQUE INDEX fields_one_primary ON tabula.fields (table_id) WHERE is_primary;

CREATE TABLE tabula.views (
  id         text PRIMARY KEY,
  table_id   text NOT NULL REFERENCES tabula.tables(id) ON DELETE CASCADE,
  name       text NOT NULL,
  type       text NOT NULL CHECK (type IN ('grid', 'kanban', 'form')),
  config     jsonb NOT NULL DEFAULT '{}',
  "order"    double precision NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX views_table_id_idx ON tabula.views (table_id);
CREATE UNIQUE INDEX views_name_key ON tabula.views (table_id, lower(name));

-- Every user table runs this BEFORE UPDATE, so psql edits move _updated_at too.
CREATE FUNCTION tabula.set_updated_at() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  NEW._updated_at := now();
  RETURN NEW;
END $$;

-- Type conversions: text → number, ignoring spaces, thousands separators and
-- common currency signs. NULL when it isn't a number.
CREATE FUNCTION tabula.to_numeric_or_null(v text) RETURNS numeric LANGUAGE plpgsql IMMUTABLE AS $$
BEGIN
  v := regexp_replace(v, '[[:space:],$€£₹¥]', '', 'g');
  IF v !~ '^[+-]?([0-9]+([.][0-9]*)?|[.][0-9]+)([eE][+-]?[0-9]+)?$' THEN
    RETURN NULL;
  END IF;
  RETURN v::numeric;
EXCEPTION WHEN others THEN
  RETURN NULL;
END $$;

-- Type conversions: text starting with an ISO date (YYYY-MM-DD) → date.
-- NULL for anything else, including impossible dates like 2024-02-30.
CREATE FUNCTION tabula.to_date_or_null(v text) RETURNS date LANGUAGE plpgsql STABLE AS $$
BEGIN
  v := btrim(v);
  IF v !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}' THEN
    RETURN NULL;
  END IF;
  RETURN left(v, 10)::date;
EXCEPTION WHEN others THEN
  RETURN NULL;
END $$;
