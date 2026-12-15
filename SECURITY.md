# Security policy

## Reporting a vulnerability

Please report security issues privately, not in a public issue or pull
request.

<!-- TODO: pick a channel before publishing, e.g. GitHub private vulnerability
     reporting (Settings → Code security → Private vulnerability reporting)
     and/or a dedicated security@ address. -->

Use GitHub's **Report a vulnerability** button on the repository's Security
tab. Include what you found, how to reproduce it, and the version or commit.
You should hear back within a week.

## Supported versions

Tablue is pre-1.0. Fixes go into `main` and the latest release only.

## Running Tablue safely

- Serve it over HTTPS and set `PUBLIC_URL` to the `https://` address, which
  also turns on secure cookies.
- Set `TRUST_PROXY=1` only when Tablue sits behind a reverse proxy you
  control; otherwise clients could spoof their address.
- Keep `.env` out of version control and readable only by you (`chmod 600`).
- Keep Postgres, Meilisearch and any S3 bucket off the public internet. The
  self-host compose file only exposes the app.
- `MCP_ALLOW_DELETE` is off by default; leave it off unless your agents need it.
