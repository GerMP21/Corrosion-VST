## ADDED Requirements

### Requirement: The guide's dependencies have no known fixable advisory
When a published advisory affects a package in the guide's dependency tree and a fixed version works with the guide's build, the guide SHALL use the fixed version, forcing it with an override when the package that asks for it hasn't updated. Each override SHALL be documented with its reason and the condition for removing it.

#### Scenario: Audit
- **WHEN** `npm audit` runs in `web/guide` after `npm ci`
- **THEN** it reports no advisory for `css-what`, `css-select` or `domutils`

#### Scenario: The site is unchanged
- **WHEN** the guide is built with and without the overrides
- **THEN** the two outputs are identical
