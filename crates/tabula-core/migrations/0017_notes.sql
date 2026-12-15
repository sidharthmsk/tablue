-- Notes views (#86): each record can have a rich-text body, kept as Markdown.
-- 0017, leaving 0015 to formula fields (#97) and 0016 to attachments (#85).
ALTER TABLE tabula.views DROP CONSTRAINT views_type_check;
ALTER TABLE tabula.views ADD CONSTRAINT views_type_check
  CHECK (type IN ('grid', 'kanban', 'form', 'gallery', 'calendar', 'todo', 'list', 'notes'));

-- One body per record. Kept when its record is deleted, so undoing the delete
-- brings the page back; dropped with the table.
CREATE TABLE tabula.record_bodies (
  table_id text NOT NULL REFERENCES tabula.tables(id) ON DELETE CASCADE,
  record_id text NOT NULL,
  body text NOT NULL,
  -- The body as plain text, for snippets.
  plain text NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by text REFERENCES tabula.users(id) ON DELETE SET NULL,
  PRIMARY KEY (table_id, record_id)
);
