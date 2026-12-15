# App templates

A template is a pre-configured table plus an app that reads it. **Create from
template** in a project's menu installs one: the tables, their fields and
choices, and an app already holding write access on them. Both halves are
ordinary afterwards — add fields, edit the code, delete either one.

The three shipped templates are `todo.tsx`, `notes.tsx` and `habits.tsx`; the
server compiles them in, so editing a file here changes what a new install
creates, not what already exists.

A template file is an ordinary app: one file, `export default function
mount(root, tabula)`, no network, no imports beyond React, the tiptap editor and `@tabula/ui`.
It must not contain table or field IDs — it finds its tables through
`tabula.tables` and its fields by name, falling back by type — because install
creates them fresh with new IDs, and a second install lands on `Tasks 2`.

To try one by hand, paste the file into **New app** and grant it the table it
expects.
