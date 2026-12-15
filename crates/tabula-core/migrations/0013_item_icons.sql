-- An optional emoji or built-in icon for tables and apps, shown next to the
-- name. {"kind":"emoji","value":"💰"} or {"kind":"icon","name":"star"};
-- null shows the default icon. The API checks the values (src/icon.rs).
ALTER TABLE tabula.tables ADD COLUMN icon jsonb
  CHECK (icon IS NULL OR icon->>'kind' IN ('emoji', 'icon'));
ALTER TABLE tabula.apps ADD COLUMN icon jsonb
  CHECK (icon IS NULL OR icon->>'kind' IN ('emoji', 'icon'));
