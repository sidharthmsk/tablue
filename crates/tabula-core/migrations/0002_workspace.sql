CREATE TABLE tabula.projects (
  id         text PRIMARY KEY,
  name       text NOT NULL,
  db_schema  text NOT NULL UNIQUE,
  color      text NOT NULL,
  "order"    double precision NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE tabula.tables (
  id         text PRIMARY KEY,
  project_id text NOT NULL REFERENCES tabula.projects(id) ON DELETE CASCADE,
  name       text NOT NULL,
  db_name    text NOT NULL,
  "order"    double precision NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (project_id, db_name)
);

CREATE TABLE tabula.favorites (
  user_id    text NOT NULL REFERENCES tabula.users(id) ON DELETE CASCADE,
  target_id  text NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, target_id)
);
