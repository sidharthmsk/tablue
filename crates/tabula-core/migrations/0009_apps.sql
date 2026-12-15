-- Apps (apps spec §1). Grants list fields explicitly; versions are never
-- edited, and restoring one copies it into a new version.
CREATE TABLE tabula.apps (
  id              text PRIMARY KEY,
  project_id      text NOT NULL REFERENCES tabula.projects(id) ON DELETE CASCADE,
  name            text NOT NULL,
  description     text NOT NULL DEFAULT '',
  current_version integer NOT NULL,
  "order"         double precision NOT NULL,
  created_by      text REFERENCES tabula.users(id) ON DELETE SET NULL,
  created_at      timestamptz NOT NULL DEFAULT now(),
  updated_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX apps_project_id_idx ON tabula.apps (project_id);

CREATE TABLE tabula.app_grants (
  app_id   text NOT NULL REFERENCES tabula.apps(id) ON DELETE CASCADE,
  table_id text NOT NULL REFERENCES tabula.tables(id) ON DELETE CASCADE,
  level    text NOT NULL CHECK (level IN ('read', 'write')),
  fields   text[] NOT NULL,
  PRIMARY KEY (app_id, table_id)
);
CREATE INDEX app_grants_table_id_idx ON tabula.app_grants (table_id);

CREATE TABLE tabula.app_versions (
  app_id        text NOT NULL REFERENCES tabula.apps(id) ON DELETE CASCADE,
  version       integer NOT NULL,
  source        text NOT NULL,
  lang          text NOT NULL CHECK (lang IN ('ts', 'tsx', 'js')),
  js            text NOT NULL,
  report        jsonb NOT NULL,
  via           text NOT NULL DEFAULT 'ui' CHECK (via IN ('ui', 'mcp')),
  -- The MCP token's name at the time, so history survives revoking it.
  token_name    text,
  created_by    text REFERENCES tabula.users(id) ON DELETE SET NULL,
  created_at    timestamptz NOT NULL DEFAULT now(),
  restored_from integer,
  PRIMARY KEY (app_id, version)
);

-- Minted when an app opens; only the SHA-256 is stored, as for sessions.
CREATE TABLE tabula.app_sessions (
  token_hash bytea PRIMARY KEY,
  user_id    text NOT NULL REFERENCES tabula.users(id) ON DELETE CASCADE,
  app_id     text NOT NULL REFERENCES tabula.apps(id) ON DELETE CASCADE,
  expires_at timestamptz NOT NULL
);
CREATE INDEX app_sessions_app_id_idx ON tabula.app_sessions (app_id);
