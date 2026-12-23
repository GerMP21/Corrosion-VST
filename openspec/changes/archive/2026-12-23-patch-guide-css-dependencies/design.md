# Design


## Context

- The chain is `astro` 7.4.12 → `svgo` 4.1.0 → `css-select` 6.0.0 → `css-what` 7.0.0 and `domutils`. The newest `svgo` is 4.1.0, so updating Astro (7.5.3 is out) doesn't help. `npm audit fix --force` would go *back* to Astro 5.
- Dependabot's log: "Security update not possible for css-what … astro@7.4.12 requires css-what@^7.0.0 via a transitive dependency on css-select@6.0.0".
- Tried 2026-12-23 in a scratch copy with npm `overrides`: `npm audit` finds 0 vulnerabilities, `npm run check -- --complete` passes, the site builds its 150 pages, and the output is byte for byte the same as without them.
- The new major versions are ESM-only and need Node 20.19; the guide requires 22.23.

## Goals / Non-Goals

**Goals:** no known, fixable advisory in the guide's dependencies.

**Non-Goals:** updating Astro or Starlight; `npm audit` as a CI gate (a new advisory would turn unrelated work red); the web app's crates.

## Decisions

1. **npm `overrides`, scoped where possible:** `css-what` and `css-select` under `svgo`, `domutils` for the tree, with exact versions like the rest of the file. A fork or dropping Astro's SVG support would be far more work for the same result.
2. **Say when to remove them.** JSON has no comments, so `docs/internals/Site-and-User-Wiki-Tooling.md` says why they exist and that they go once `svgo` depends on `css-what` 8.

## Risks / Trade-offs

- [`svgo` runs with a major version it wasn't tested with] → the guide doesn't turn on Astro's SVG optimisation, and the output is identical. If it is turned on later, compare the SVGs.
- [A forgotten override holds back a future update] → decision 2, and every Astro update starts by trying without them.

## Measurements

2026-12-23. `npm audit`: 8 vulnerable packages before (6 moderate, 2 high; it counts the packages that depend on them too), 0 after, also from a clean `npm ci`. The two builds of the Wiki (150 pages, 869 files) are identical (`diff -r`). `npm test` 27/27; the guide check and the notices check pass; the notices don't change.

*Found:* this machine's npm drops the lockfile's `libc` fields when it rewrites it. The six were put back, so the lockfile's diff is the four packages' families only.
