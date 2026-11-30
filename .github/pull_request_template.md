## Scope and evidence

- Work item / requirement and affected caller:
- Owner module, touched contracts, migration/ADR (or why not needed):
- Before/after behavior, failure cases and rollback:
- Commands, actual receipts and source SHA (unavailable is not pass):
- New abstraction/dependency rationale and simpler alternative considered:
- Source-bound rubric v1 assessment path/hash, 33 indicators and hard caps (docs/ARCHITECTURE_RUBRIC.md):
- Baseline comparison, no new debt, independent reviewer and external checks:

## Mandatory engineering review (reviewer verifies; author checklist alone is not approval)

- [ ] KISS: simplest correct implementation; no unnecessary layers.
- [ ] YAGNI: concrete current requirement and caller; no speculative scaffolding.
- [ ] Rule of Three: shared semantics or justified common safety invariant; no premature abstraction.
- [ ] SoC: domain/application/adapter/composition boundaries remain explicit.
- [ ] SRP: module has cohesive reasons to change; transaction ownership preserved.
- [ ] High Cohesion / Low Coupling: narrow dependency and visibility; no unrelated responsibilities.
- [ ] Composition: explicit minimal capabilities; no fat or forwarding-only abstractions.
- [ ] DIP: inward dependencies; IO/OS/vendor details at adapters or documented bounded exception.
- [ ] CQS: query is not a business mutation or authority mint; explicit startup effects disclosed.
- [ ] Fail Fast: invalid input, authority, capacity and capability denied before effect; unknown retained.
- [ ] POLA: names, defaults, exit codes, side effects and compatibility match the contract.

## Merge requirements

- [ ] Independent reviewer has inspected actual diff, tests and any rule/guard/ADR changes; every unchecked item is a blocker or explicitly scoped existing debt.
- [ ] Required architecture/core/supply-chain checks pass on the merge candidate; native/security/performance gates pass when affected and at release.
- [ ] Historical migrations and evidence retained; temporary task artifacts removed; no weakening of gates.
- [ ] No unresolved new invariant violation, false success or undocumented behavior change.

Do not approve or merge based solely on this template. Required checks and review must be enforced by repository rules outside the branch being reviewed.
