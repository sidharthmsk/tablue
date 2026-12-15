-- Workspace settings, one JSON value per key. `search` holds the search
-- backend; see search/settings.rs.
CREATE TABLE tabula.settings (
  key        text PRIMARY KEY,
  value      jsonb NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now()
);

-- The built-in search index: one row per record, rebuilt by the indexer
-- from change notifications. `cells` is each field's value as text, by
-- field ID; `body` is the title and cells, lowercased, for matching. The
-- trigram index on `body` is created when built-in search is turned on,
-- because it needs pg_trgm.
CREATE TABLE tabula.search_docs (
  table_id  text NOT NULL REFERENCES tabula.tables(id) ON DELETE CASCADE,
  record_id text NOT NULL,
  title     text NOT NULL,
  cells     jsonb NOT NULL,
  body      text NOT NULL,
  PRIMARY KEY (table_id, record_id)
);

-- Which tables the current backend has indexed, and up to which
-- `_updated_at`, so a restart only catches up on what changed.
CREATE TABLE tabula.search_tables (
  table_id   text PRIMARY KEY REFERENCES tabula.tables(id) ON DELETE CASCADE,
  backend    text NOT NULL,
  synced_to  timestamptz
);
