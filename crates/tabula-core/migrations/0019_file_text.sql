-- Text used by workspace search. Existing files stay skipped; new uploads
-- explicitly start pending. Text is capped before it reaches this column.
ALTER TABLE tabula.files
  ADD COLUMN text text,
  ADD COLUMN text_state text NOT NULL DEFAULT 'skipped'
    CHECK (text_state IN ('pending', 'done', 'failed', 'skipped')),
  ADD COLUMN text_claimed_at timestamptz;

CREATE INDEX files_text_pending ON tabula.files (created_at)
  WHERE text_state = 'pending';
