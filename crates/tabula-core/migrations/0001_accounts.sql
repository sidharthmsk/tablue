CREATE SCHEMA IF NOT EXISTS tabula;

CREATE TABLE tabula.users (
  id            text PRIMARY KEY,
  email         text NOT NULL,
  name          text NOT NULL,
  password_hash text,
  role          text NOT NULL CHECK (role IN ('admin', 'member')),
  color         text NOT NULL,
  active        boolean NOT NULL DEFAULT true,
  created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX users_email_key ON tabula.users (lower(email));

CREATE TABLE tabula.sessions (
  token_hash   bytea PRIMARY KEY,
  user_id      text NOT NULL REFERENCES tabula.users(id) ON DELETE CASCADE,
  created_at   timestamptz NOT NULL DEFAULT now(),
  last_seen_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX sessions_user_id_idx ON tabula.sessions (user_id);

-- Invite links and password-reset links share one table: both are
-- single-use /invite/<token> links that expire after 7 days.
CREATE TABLE tabula.invites (
  token_hash bytea PRIMARY KEY,
  kind       text NOT NULL CHECK (kind IN ('invite', 'reset')),
  email      text NOT NULL,
  role       text CHECK (role IN ('admin', 'member')),
  user_id    text REFERENCES tabula.users(id) ON DELETE CASCADE,
  created_by text NOT NULL REFERENCES tabula.users(id),
  created_at timestamptz NOT NULL DEFAULT now(),
  expires_at timestamptz NOT NULL,
  used_at    timestamptz
);
