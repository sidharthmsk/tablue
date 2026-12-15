# Setting up search

The search box on Home can search table and view names only, or everything:
records, field names and select options. Searching everything is off until an
admin turns it on, and you pick where the index lives:

| Backend | What it searches | What you need |
| --- | --- | --- |
| **Off** (default) | Table and view names, in the browser | Nothing |
| **Built-in** | Names, records, fields and options | The `pg_trgm` extension in your Postgres |
| **Meilisearch** | Names, records, fields and options | A Meilisearch server you run |

Built-in is the easy choice. It needs no extra service and handles typos
("umbrela" finds "Umbrella Corp"). Pick Meilisearch if you already run it, or
if you want its ranking.

Turn it on in **Settings → Search** (admins only). The index builds in the
background, and Settings shows progress and how many records are indexed.

## Built-in (Postgres)

Built-in search keeps one document per record in `tabula.search_docs` and
puts a trigram index on it. Tabula runs this the first time you choose
Built-in:

```sql
CREATE EXTENSION IF NOT EXISTS pg_trgm;
```

`pg_trgm` ships with Postgres's standard extensions (contrib). The
`postgres:18` image in `docker-compose.yml` has it, and so do most managed
services, including RDS, Cloud SQL, Supabase and Neon.

If Save fails with "Built-in search needs the pg_trgm extension", either:

- the extension isn't installed: on Debian or Ubuntu that's the
  `postgresql-contrib` package, or
- Tabula's role can't create extensions: have a superuser run the statement
  above once in Tabula's database, then save again.

The index takes about as much space as the text in your tables.

## Meilisearch

### 1. Run Meilisearch

With the compose file in this repo:

```sh
export MEILI_MASTER_KEY="$(openssl rand -base64 32)"   # keep this somewhere safe
docker compose --profile search up -d meilisearch
```

This listens on `http://localhost:7700`. From the `server` container in the
same compose file, the URL is `http://meilisearch:7700`.

Any other Meilisearch v1 server works too, including Meilisearch Cloud.

### 2. Make an API key for Tabula

You can paste the master key into Tabula, but a key limited to Tabula's index
is safer:

```sh
curl -X POST http://localhost:7700/keys \
  -H "Authorization: Bearer $MEILI_MASTER_KEY" \
  -H 'Content-Type: application/json' \
  -d '{
    "description": "Tabula",
    "actions": ["indexes.create", "indexes.get", "settings.update",
                "documents.add", "documents.delete", "search", "stats.get"],
    "indexes": ["tabula"],
    "expiresAt": null
  }'
```

Copy the `key` from the response. If you use an index name other than
`tabula`, put that name in `indexes`.

### 3. Connect Tabula

In **Settings → Search**, choose **Meilisearch** and fill in:

- **URL**: for example `http://localhost:7700`
- **API key**: the key from step 2
- **Index**: `tabula`, or another name if several Tabula installs share one
  Meilisearch server

Tabula checks the server and key before it saves. The key is stored in
`tabula.settings` and never sent back to the browser.

#### Or set it in the environment

Set these on the server instead, and Settings shows the connection
read-only. The key then stays out of the database.

| Variable | |
| --- | --- |
| `MEILI_URL` | Turns this on, for example `http://meilisearch:7700` |
| `MEILI_KEY` | The key from step 2. Falls back to `MEILI_MASTER_KEY`, so a server sharing Meilisearch's env file needs nothing more |
| `MEILI_INDEX` | Defaults to `tabula` |

You still choose **Meilisearch** in Settings to turn it on. If you change
`MEILI_INDEX` or point `MEILI_URL` at another server, click **Rebuild index**
after the restart.

## How the index stays current

- Every write to a user table, from Tabula or from psql, sends a change
  notification. The indexer reindexes the changed records about 200 ms
  later, so a burst of changes becomes one batch.
- When a record is renamed, records that show it through a link field are
  reindexed too.
- Field changes (add, delete, convert) reindex the table. Changes to views
  don't.
- After a restart or a lost connection, the indexer catches up from
  `tabula.search_tables`, which records how far each table was indexed. Only
  records whose `_updated_at` is newer get reindexed.
- When several server processes share a database, only one indexes, under a
  Postgres advisory lock.
- In the browser, the search box waits 120 ms after typing, cancels requests
  that are out of date, and caches results until the next live change.

## Maintenance

- **Rebuild index** in Settings throws the index away and builds it again.
  Use it after a big psql import, or if results look wrong.
- Changing the backend or the Meilisearch index starts a fresh index.
  Switching away from Built-in empties `tabula.search_docs`.
- Things only a rebuild picks up:
  - With Meilisearch, records deleted from psql while Tabula was stopped. Built-in cleans these up on its own.
  - Renamed people, in user fields.

## Troubleshooting

| Problem | What to check |
| --- | --- |
| "Can't reach Meilisearch at that URL" | The URL is reachable from the Tabula server, not just from your browser. Inside Docker, `localhost` means the container itself. |
| "Meilisearch rejected the API key" | The key has the seven actions above, and `indexes` includes your index name. |
| Settings shows "Indexing failed" | The message says why. Tabula retries every 30 seconds and catches up once the backend is back. |
| A new record doesn't show up | Wait a second for the index to update. If it still doesn't show, use Rebuild index and check the server log for `search indexing failed`. |

## Document text and view search

Attachment fields contribute their files' extracted text to the search index as hidden text. Results show the document title and visible fields. When a match comes from file text, the grid also shows a short `in file text` excerpt with the query highlighted.

When Meilisearch is the workspace backend, a table view's search box asks Meilisearch for up to 1,000 matching record IDs in that table. Tablue then applies the view's saved filter, sort, count, and paging in Postgres. Built-in search uses the same hidden text through `tabula.search_docs`. Apps keep SQL search over their granted fields, so an app cannot probe ungranted values or file text through the index.

Meilisearch indexes at most the first 2,000 characters of each field and matches tokens and prefixes, not arbitrary substrings. Long notes and mid-word fragments that SQL `ILIKE` finds may not match.

If Meilisearch is unreachable, the view falls back to SQL title and file-name matches and shows `File-text search unavailable — matching titles and file names only.` Turning workspace search off keeps the existing SQL `ILIKE` search.
