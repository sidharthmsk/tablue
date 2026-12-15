-- Personal access tokens for the MCP server. Only the SHA-256 is stored;
-- `hint` is the last 4 characters, so people can tell tokens apart.
CREATE TABLE tabula.api_tokens (
  id           text PRIMARY KEY,
  user_id      text NOT NULL REFERENCES tabula.users(id) ON DELETE CASCADE,
  name         text NOT NULL,
  token_hash   bytea NOT NULL UNIQUE,
  hint         text NOT NULL,
  scope        text NOT NULL CHECK (scope IN ('read', 'write')),
  created_at   timestamptz NOT NULL DEFAULT now(),
  last_used_at timestamptz
);
CREATE INDEX api_tokens_user_id_idx ON tabula.api_tokens (user_id);
