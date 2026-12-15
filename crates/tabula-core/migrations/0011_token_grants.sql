-- Scoped MCP access (#58). A token is either for the whole workspace, at its
-- `scope` (read, or write with delete behind MCP_ALLOW_DELETE), as before; or
-- `restricted`, when only its grants give access. A grant names a project or
-- a table and a level: none (deny), read, write or delete (write and delete).
-- A table's grant overrides its project's, except that a deny always wins.
ALTER TABLE tabula.api_tokens ADD COLUMN restricted boolean NOT NULL DEFAULT false;

CREATE TABLE tabula.api_token_grants (
  token_id   text NOT NULL REFERENCES tabula.api_tokens(id) ON DELETE CASCADE,
  project_id text REFERENCES tabula.projects(id) ON DELETE CASCADE,
  table_id   text REFERENCES tabula.tables(id) ON DELETE CASCADE,
  level      text NOT NULL CHECK (level IN ('none', 'read', 'write', 'delete')),
  CHECK ((project_id IS NULL) <> (table_id IS NULL))
);
CREATE UNIQUE INDEX api_token_grants_project_key ON tabula.api_token_grants (token_id, project_id) WHERE project_id IS NOT NULL;
CREATE UNIQUE INDEX api_token_grants_table_key ON tabula.api_token_grants (token_id, table_id) WHERE table_id IS NOT NULL;

-- Recent MCP tool calls per token, for the access page. Only the tool, the
-- table and the outcome; never arguments or values. The newest 100 are kept.
CREATE TABLE tabula.api_token_calls (
  id       bigserial PRIMARY KEY,
  token_id text NOT NULL REFERENCES tabula.api_tokens(id) ON DELETE CASCADE,
  tool     text NOT NULL,
  table_id text,
  outcome  text NOT NULL CHECK (outcome IN ('ok', 'denied', 'error')),
  at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX api_token_calls_token_idx ON tabula.api_token_calls (token_id, id DESC);
