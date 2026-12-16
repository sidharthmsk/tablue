<p align="center">
  <img src="public/icon-192.png" alt="Tablue logo" width="96">
</p>

<h1 align="center">Tablue</h1>

<p align="center">Tables, views and small apps on your own Postgres.</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue?logo=apache&logoColor=white" alt="License: Apache 2.0"></a>
  <img src="https://img.shields.io/badge/PostgreSQL-18-4169E1?logo=postgresql&logoColor=white" alt="PostgreSQL 18">
  <img src="https://img.shields.io/badge/Rust-server-B7410E?logo=rust&logoColor=white" alt="Rust server">
  <img src="https://img.shields.io/badge/React-19-149ECA?logo=react&logoColor=white" alt="React 19">
  <img src="https://img.shields.io/badge/Docker-Compose-2496ED?logo=docker&logoColor=white" alt="Docker Compose">
</p>

Tablue is a lightweight, self-hosted table app for people who'd rather use
Notion than administer a database. Every Tablue table is a real Postgres table
that `psql` can read, and the whole thing ships as one Rust binary with a React
front end. No Redis, no queue, no cloud account.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/grid-dark.png">
  <img src="docs/screenshots/grid-light.png" alt="An Invoices table in the grid view, with client links, status tags and a total" width="100%">
</picture>

**Kanban and calendar views** of the same table:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/kanban-dark.png">
  <img src="docs/screenshots/kanban-light.png" alt="Projects on a kanban board, stacked by stage" width="49%">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/calendar-dark.png">
  <img src="docs/screenshots/calendar-light.png" alt="The same projects on a calendar by due date" width="49%">
</picture>

**Apps** run on your tables. This is the included Habits template:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/app-dark.png">
  <img src="docs/screenshots/app-light.png" alt="The Habits app showing one habit with its streak and a heatmap of the year" width="100%">
</picture>

**On a phone:**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/mobile-grid-dark.png">
  <img src="docs/screenshots/mobile-grid-light.png" alt="The Invoices grid on a phone" width="32%">
</picture>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/mobile-app-dark.png">
  <img src="docs/screenshots/mobile-app-light.png" alt="The Habits app on a phone" width="32%">
</picture>

## Features

- **Real Postgres tables.** Filter, sort, group and search run in SQL, and the
  grid loads only the visible rows, so tables of about a million rows stay fast.
- **Views:** grid, kanban, calendar, gallery, list and form, each with its own
  filters, sorting, grouping and hidden fields. Forms can be shared as links.
- **Field types:** text, long text, number, currency, single and multi select,
  date, date and time, checkbox, link to another table, user, email, phone, URL
  and attachments.
- **Apps.** Write a small React app against your tables. It runs sandboxed with
  only the access you grant it. Todo, habits and notes templates are included.
- **AI agents over MCP.** Claude Code, Cursor and other MCP clients can read and
  edit records at `/mcp` with scoped personal tokens.
- **Live updates** across open tabs and people.
- **Accounts:** invite links, admins and members, and optional single sign-on
  through any OpenID Connect provider.
- **Search** across records with Postgres `pg_trgm` or Meilisearch
  ([docs/search](docs/search/README.md)).
- **Attachments** on local disk or any S3-compatible bucket
  ([docs/storage](docs/storage/README.md)).
- **CSV import and export.**
- Works on phones and in Safari, including as a home-screen or Dock web app.

## Quick start (Docker)

You need Docker with the Compose plugin.

```sh
git clone https://github.com/sidharthmsk/tablue.git && cd tablue
cp .env.example .env
# Edit .env: set POSTGRES_PASSWORD to a long random string
# (openssl rand -base64 32) and PUBLIC_URL to the address you'll use.
docker compose -f docker-compose.selfhost.yml up -d
```

Open <http://localhost:8787>. The first visit asks you to create the admin
account; invite everyone else from **Settings → People**.

This pulls `ghcr.io/sidharthmsk/tablue:latest`, built from `main` for amd64 and
arm64. Set `TABLUE_IMAGE` in `.env` to pin another tag. To build the image from
your checkout instead, add `--build`; compiling the Rust server takes a few
minutes.

### Running it for real

- Put a reverse proxy with TLS in front (Caddy, nginx, Traefik), set
  `PUBLIC_URL` to its `https://` address and `TRUST_PROXY=1`. An `https://`
  `PUBLIC_URL` also turns on secure cookies.
- Back up the `pgdata` and `files` volumes together, or run `pg_dump` and copy
  the files volume. The database holds file metadata and the volume holds the
  bytes.
- To upgrade, run `docker compose -f docker-compose.selfhost.yml pull` and then
  the same `up -d`. Database migrations run automatically on start.

## Configuration

Everything is set with environment variables. [`.env.example`](.env.example)
lists them all with comments. The main ones:

| Variable | Default | What it does |
| --- | --- | --- |
| `DATABASE_URL` | (required) | Postgres connection string. The compose file builds it from `POSTGRES_PASSWORD`. |
| `PUBLIC_URL` | (unset) | The address people use. Needed for invite links and OIDC. |
| `BIND_ADDR` / `PORT` | `0.0.0.0` / `8787` | Where the server listens. |
| `TRUST_PROXY` | off | `1` behind a reverse proxy, to read the client address from `X-Forwarded-For`. |
| `OIDC_ISSUER`, `OIDC_CLIENT_ID`, `OIDC_CLIENT_SECRET` | (unset) | Single sign-on. The callback is `PUBLIC_URL/api/auth/oidc/callback`. |
| `OIDC_NAME`, `OIDC_ONLY` | `single sign-on`, off | The sign-in button's label; `1` turns password sign-in off. |
| `MEILI_URL`, `MEILI_KEY`, `MEILI_INDEX` | (unset) | Meilisearch. See [docs/search](docs/search/README.md). |
| `FILES_DIR`, `FILES_MAX_MB`, `S3_*` | `data/files`, `50` | Attachment storage. See [docs/storage](docs/storage/README.md). |
| `MCP_ALLOW_DELETE` | off | `1` lets MCP agents delete rows. |
| `RUST_LOG` | `info` | Log level. |

## Development

You need Rust (stable), Node.js 24+, Docker (for Postgres) and
[`cargo-watch`](https://crates.io/crates/cargo-watch).

```sh
npm install
make dev
```

`make dev` starts Postgres on port 5433, the API on <http://localhost:8787>
(restarting on Rust changes) and the web app on <http://localhost:5173>. Use
the web app's address.

| Command | What it does |
| --- | --- |
| `cargo test --workspace` | Rust tests. They need the dev Postgres (`make db`). |
| `npm test` | Front-end unit tests (Vitest). |
| `npm run typecheck` | TypeScript. |
| `npm run gen:types` | Regenerates `shared/generated` from the Rust types. |
| `npm run build` | Production build of the web app and the app runtime. |

### Layout

| Path | What's there |
| --- | --- |
| `crates/tabula-core` | The server: API, query compiler, DDL, auth, apps, MCP, search, files. Migrations in `migrations/`. |
| `crates/tabula-server` | The binary: reads the environment and starts the core. |
| `src/` | The React web app. |
| `shared/` | TypeScript shared by the web app and apps; `generated/` comes from Rust via ts-rs. |
| `templates/` | App templates compiled into the server. |
| `docs/` | Setup guides for search and file storage. |

The code still uses the project's working name, **tabula**, for crates,
the npm package and the database schema.

## Contributing

Bug reports, ideas and pull requests are welcome. See
[CONTRIBUTING.md](CONTRIBUTING.md), and please report security issues
privately as described in [SECURITY.md](SECURITY.md).

## License

Tablue is licensed under the [Apache License 2.0](LICENSE).

Copyright 2026 the Tablue authors.
