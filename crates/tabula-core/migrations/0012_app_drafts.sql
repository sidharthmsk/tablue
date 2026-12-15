-- Preview drafts (apps spec §2): unsaved code run read-only in New app and
-- Edit app. Deleted a day after they're made.
CREATE TABLE tabula.app_drafts (
  id         text PRIMARY KEY,
  project_id text NOT NULL REFERENCES tabula.projects(id) ON DELETE CASCADE,
  -- Resolved grants, as in app_grants; a draft session reads them all as read-only.
  access     jsonb NOT NULL,
  source     text NOT NULL,
  lang       text NOT NULL CHECK (lang IN ('ts', 'tsx', 'js')),
  js         text NOT NULL,
  created_by text REFERENCES tabula.users(id) ON DELETE CASCADE,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX app_drafts_created_at_idx ON tabula.app_drafts (created_at);

ALTER TABLE tabula.app_sessions ALTER COLUMN app_id DROP NOT NULL;
ALTER TABLE tabula.app_sessions
  ADD COLUMN draft_id text REFERENCES tabula.app_drafts(id) ON DELETE CASCADE;
ALTER TABLE tabula.app_sessions
  ADD CONSTRAINT app_sessions_one_target CHECK ((app_id IS NULL) <> (draft_id IS NULL));
CREATE INDEX app_sessions_draft_id_idx ON tabula.app_sessions (draft_id);
