-- Todo boards and list views. 0010, leaving 0009 to the apps branch.
ALTER TABLE tabula.views DROP CONSTRAINT views_type_check;
ALTER TABLE tabula.views ADD CONSTRAINT views_type_check
  CHECK (type IN ('grid', 'kanban', 'form', 'gallery', 'calendar', 'todo', 'list'));
