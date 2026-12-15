# Running the app for e2e checks and screenshots

A throwaway stack on the dev machine: Postgres in Docker, the API as a cargo
binary, the web app through vite, seeded over HTTP, shot with playwright-core
driving the installed Chrome.

## 1. Database

```sh
docker compose down -v          # a clean volume; skip if the data can stay
docker compose up -d db
# wait for health
docker inspect -f '{{.State.Health.Status}}' $(docker compose ps -q db)   # → healthy
```

The db publishes on 127.0.0.1:5433. If the API was already running against a
volume you just removed, restart it — migrations run at startup, so the server
won't recreate the schema on a live pool.

## 2. API

```sh
PORT=8788 DATABASE_URL=postgres://tabula:tabula@127.0.0.1:5433/tabula \
  PUBLIC_URL=http://localhost:8788 cargo run -p tabula-server
```

`PORT` defaults to 8787; use 8788 (or anything free) when another session
holds the default. `curl -s localhost:8788/api/setup` answers 200 when it's up.

## 3. Web

`vite.config.ts` hardcodes port 5173 and proxy target 8787. When both are
free: `npm run dev:web`. When they're taken by another session, run vite with a
throwaway config kept outside the repo (only `port` and the proxy targets
differ):

```js
// /tmp/shots/vite.config.mjs — not part of the repo
import { createRequire } from 'node:module';
const require = createRequire('<worktree>/package.json');
const { defineConfig } = require('vite');
const react = require('@vitejs/plugin-react');
export default defineConfig({
  plugins: [react()],
  server: { port: 5174, proxy: {
    '/api': 'http://localhost:8788', '/mcp': 'http://localhost:8788',
    '/app-frame': 'http://localhost:8788', '/app-runtime': 'http://localhost:8788',
  } },
});
```

Run it as `npx vite --config /tmp/shots/vite.config.mjs` from the worktree.
The `createRequire` indirection is needed because a config outside the repo
can't resolve the worktree's `node_modules` on its own.

## 4. Seed over HTTP

Against `http://localhost:8788/api`, saving the session cookie for the shots:

1. `POST /setup` `{ "name": "...", "email": "...", "password": "..." }` →
   the response sets `tabula_session`.
2. `POST /projects` `{ "name": "Sales" }` (and a few more; ids in the reply).
3. `POST /projects/{id}/tables` `{ "name": "Invoices" }` — reply is a
   `TableSchema`; the table id is under `table.id`. Starter rows (3 records)
   come with it.
4. `POST /tables/{id}/fields` `{ "name": "Client", "type": "text" }`, then
   `{ "name": "Amount", "type": "currency" }`.

## 5. Shots

playwright-core (in the repo's `node_modules`) with
`executablePath: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'`,
viewport 1440×900, `deviceScaleFactor: 2` (3 for zoom crops). Cookie
`tabula_session` for the API; `localStorage` set through `addInitScript`
before the app boots:

- `tabula.theme` — `light` or `dark`
- `tabula.sidebar.collapsed` — `0` or `1`

For animation frames: click the toggle, then `waitForTimeout(n)` before the
screenshot; sample n = 60/120/180 ms around the ~200 ms transition. For
measurements instead of pixels, `getBoundingClientRect().width` on
`.tb-sidebar` sampled on a `setTimeout` ladder inside one `page.evaluate`.

Video: `newContext({ recordVideo: { dir } })` needs
`npx playwright install ffmpeg` once; convert the webm with the system ffmpeg.

## 6. Teardown

Stop the API and vite, then `docker compose down -v`. Leave any server that
belongs to another worktree alone — check `lsof -nP -i :PORT` and the process
cwd before killing anything on a default port.
