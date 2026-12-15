-- The Home app (home app spec §1): one workspace app, with no project, that
-- may be granted tables from any project. Drafts with no project are
-- workspace drafts too.

ALTER TABLE tabula.apps ALTER COLUMN project_id DROP NOT NULL;
CREATE UNIQUE INDEX apps_one_home ON tabula.apps ((true)) WHERE project_id IS NULL;
ALTER TABLE tabula.app_drafts ALTER COLUMN project_id DROP NOT NULL;
