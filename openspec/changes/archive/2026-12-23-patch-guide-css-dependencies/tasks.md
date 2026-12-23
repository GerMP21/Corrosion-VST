# Tasks


## 1. Implement

- [x] 1.1 Build the guide on the current tree and keep the output; add the overrides and run `npm install`; verify `npm audit` reports 0 vulnerabilities and `npm ci` works from the new lockfile
- [x] 1.2 Verify `npm test`, `npm run check -- --complete` and `npm run build` pass, and that the output equals 1.1's byte for byte
- [x] 1.3 Verify `web/scripts/build.sh` and `python3 scripts/third_party_notices.py --check` pass

## 2. Docs and close-out

- [x] 2.1 Document the overrides and when to remove them in `docs/internals/Site-and-User-Wiki-Tooling.md`; remove the backlog item; verify `internals_wiki`
- [x] 2.2 Update CLAUDE.md, commit and push to `dev`; verify CI's `guide` and `web` jobs pass. The alerts close once it reaches `main`: ask the maintainer to look, since these sessions can't read them
