# Proposal


## Why

`npm audit` reports nine published advisories (two high, seven moderate) in two packages the user Wiki's build uses, `css-what` 7.0.0 and `domutils`. Fixed versions exist, but Dependabot can't install them: `svgo`, which Astro depends on, still asks for the old major version. Its update runs have failed since 2026-12-15 and will keep failing.

The risk today is low. The packages run only while the site is built, on our own files, and nothing of them reaches a visitor. But a standing list of known advisories hides the next one that matters.

## What Changes

- The guide's `package.json` forces the fixed versions: `css-what` 8.1.0, `css-select` 7.0.0 and `domutils` 4.1.2.
- `npm audit` in `web/guide` reports no vulnerabilities, so the Dependabot alerts for the two packages should close.
- The built Wiki doesn't change, and neither do the plugin and the web app.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `user-guide`: a new requirement that the guide's dependencies carry no known advisory that has a fix.

## Impact

- `web/guide/package.json` and `package-lock.json`.
- Docs: `docs/internals/Site-and-User-Wiki-Tooling.md`. `THIRD-PARTY-NOTICES.md` is expected not to change: these packages aren't shipped.
