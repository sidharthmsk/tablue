# Contributing to Tablue

Thanks for helping. Bug reports, ideas and pull requests are all welcome.

## Before you start

- **Bugs:** open an issue with steps to reproduce, your browser and how you
  run Tablue. Remove passwords, tokens and personal data from logs.
- **Features:** open an issue first for anything bigger than a small fix, so
  we can agree on the shape before you spend time on it. Tablue tries hard to
  stay small and calm: one primary action per screen, toolbars that show only
  what is active, empty states that explain, and everything reachable from the
  keyboard. Some good ideas won't fit.
- **Security issues:** don't open a public issue. See [SECURITY.md](SECURITY.md).

## Setting up

See [Development in the README](README.md#development). In short: Rust
(stable), Node.js 24+, Docker and `cargo-watch`, then `npm install` and
`make dev`.

## Making a change

1. Branch from `main`.
2. Keep the change focused. Unrelated clean-ups go in their own pull request.
3. Add tests where they pay off: core logic that can't be checked through the
   UI, like the query compiler, DDL and naming, type conversions, auth and
   permissions, or ordering math. UI rendering and simple glue code don't need
   tests; check them by running the app.
4. If you change a Rust type that's exported to TypeScript, run
   `npm run gen:types` and commit `shared/generated`.
5. Run the checks CI runs:

   ```sh
   cargo fmt --all --check
   cargo test --workspace      # needs `make db`
   npm run typecheck
   npm test
   npm run build
   ```

## Browsers

Tablue must work in Safari (WebKit), including as a Safari web app on the
Dock or Home Screen, not just in Chrome. For UI changes, especially menus,
popovers, dialogs, focus, keyboard and drag, try them in WebKit too:

```sh
npx playwright-core install webkit
```

and drive it with `webkit.launch()`. One trap to know: Safari doesn't focus a
button when it's pressed, so a press can blur to nothing (`relatedTarget` is
`null`). Don't close or act on blur alone, or every menu item's click gets
swallowed in Safari.

## Pull requests

- Describe what changed and why, and link the issue (`Fixes #123`).
- Say how you checked it. Add screenshots or a short recording for visible
  changes.
- Write commit messages in plain English: what changed and why, not just
  "fix".

## Licensing of contributions

Tablue is licensed under the [Apache License 2.0](LICENSE). Contributions you
submit are made under the same license, as its section 5 describes. There is
no separate agreement to sign.
