-- Gallery and calendar views, and public form links.

ALTER TABLE tabula.views DROP CONSTRAINT views_type_check;
ALTER TABLE tabula.views ADD CONSTRAINT views_type_check
  CHECK (type IN ('grid', 'kanban', 'form', 'gallery', 'calendar'));

-- One link per form view. The token is kept in plain text so the link stays
-- copyable; it only lets people submit, and regenerating it revokes the old one.
CREATE TABLE tabula.form_links (
  view_id    text PRIMARY KEY REFERENCES tabula.views(id) ON DELETE CASCADE,
  token      text NOT NULL UNIQUE,
  created_by text REFERENCES tabula.users(id) ON DELETE SET NULL,
  created_at timestamptz NOT NULL DEFAULT now()
);
