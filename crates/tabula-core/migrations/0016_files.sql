-- File attachments (#85). Bytes live in FILES_DIR or an S3 bucket under
-- `key`; an attachment field's column holds a jsonb array of file ids.
CREATE TABLE tabula.files (
  id           text PRIMARY KEY,
  key          text NOT NULL UNIQUE,
  name         text NOT NULL,
  size         bigint NOT NULL CHECK (size >= 0),
  content_type text NOT NULL,
  created_by   text REFERENCES tabula.users (id) ON DELETE SET NULL,
  created_at   timestamptz NOT NULL DEFAULT now()
);

-- 'formula' is listed so this works before or after 0015_formula_fields.
ALTER TABLE tabula.fields DROP CONSTRAINT fields_type_check;
ALTER TABLE tabula.fields ADD CONSTRAINT fields_type_check CHECK (type IN (
  'text', 'longText', 'number', 'currency', 'singleSelect', 'date', 'checkbox',
  'link', 'user', 'email', 'phone', 'url', 'formula', 'attachment'));
