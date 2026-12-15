-- Projects, tables and views take only a 3×3 glyph icon:
-- {"kind":"glyph","bits":"111110100"}. Null shows the default glyph.
-- The API checks the bits (src/icon.rs). Apps keep emoji and named icons.
ALTER TABLE tabula.projects ADD COLUMN icon jsonb CHECK (icon IS NULL OR icon->>'kind' = 'glyph');
ALTER TABLE tabula.views ADD COLUMN icon jsonb CHECK (icon IS NULL OR icon->>'kind' = 'glyph');
-- Existing table emoji and named icons give way to the default table glyph
-- (100/110/111). One-way: the old emoji aren't kept.
UPDATE tabula.tables SET icon = NULL WHERE icon IS NOT NULL AND icon->>'kind' <> 'glyph';
ALTER TABLE tabula.tables DROP CONSTRAINT tables_icon_check,
  ADD CONSTRAINT tables_icon_check CHECK (icon IS NULL OR icon->>'kind' = 'glyph');
