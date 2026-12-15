-- Multi-select fields: a text[] column of option names.
-- 0003_schema.sql holds the one other list of types; this rewrites it with
-- 'multiSelect' added, and stays in step with FieldType's names.
ALTER TABLE tabula.fields DROP CONSTRAINT fields_type_check;
ALTER TABLE tabula.fields ADD CONSTRAINT fields_type_check CHECK (type IN (
  'text', 'longText', 'number', 'currency', 'singleSelect', 'multiSelect', 'date',
  'checkbox', 'link', 'user', 'email', 'phone', 'url', 'attachment', 'dateTime'));
