-- Todo and notes became app templates (#138): the view types and the notes body
-- store go away. Saved views keep their place as the nearest plain view.

UPDATE tabula.views SET type = 'list' WHERE type = 'todo';
UPDATE tabula.views SET type = 'grid' WHERE type = 'notes';

ALTER TABLE tabula.views DROP CONSTRAINT views_type_check;
ALTER TABLE tabula.views ADD CONSTRAINT views_type_check
  CHECK (type IN ('grid', 'kanban', 'form', 'gallery', 'calendar', 'list'));

DROP TABLE tabula.record_bodies;
