# Validation lanes / 验证分层

This is a scheduling change, not a statement that historical regressions passed.

| Invocation | Source / Python | Windows compile-only | Six full library shards, host docs, character tests, native and Windows regression | Official numbered release |
| --- | --- | --- | --- | --- |
| PR opened, synchronize, reopened | yes | yes, after source/Python | NOT_RUN | no |
| Main push | yes | yes, after source/Python | NOT_RUN | no |
| PR description edited, marked ready | no new workflow | no new workflow | no new workflow | no |
| Manual validation_scope=development | yes | yes | NOT_RUN | no |
| Manual validation_scope=regression (default) | yes | NOT_RUN | yes, existing assertions/exports | no |
| Manual official_release=true on main | yes | NOT_RUN | yes, existing real gates | only if those gates and the numbered binary's tests actually pass |

The old expensive checks keep their names and existing definitions. A skipped job is NOT_RUN,
never a test pass. Development compilation is not native gameplay acceptance. No repository branch
protection or ruleset is changed here; if a repository later enables required checks it must use its
ordinary protected-branch flow and must not use skip directives to evade those requirements.

Full regression and official validation are explicit manual dispatches. The numbered build still
requires all existing source, Python, full-library and native audit gates in the current run.
The Windows bins and numbered build staging remain ordered as before. The existing public/private
delivery controls and build allocation are unchanged. The workflow does not publicly publish assets
or grant material distribution rights by doing a validation. Do not enable archive_windows_game
for internal-only deliveries.

## Reuse policy — fail closed

A previous run may be used as evidence for the *same* verification only when all of these facts can
be demonstrated: the trusted run/attempt and relevant jobs actually finished successfully, full
checkout SHA/tree (including actual merge checkout and compared base for changed-source checks),
workflow and scope, full test inventory and conditions, exact toolchain/runner/dependency versions
and actual input hashes all match. Missing proof, an unsuccessful/cancelled/skipped test, incomplete
exports, changed source, different runner image or unpinned input is a rejection, not a cached green.
A quick run, stale PR head, build artifact or a release preview is not proof of full regression.

Cross-run automatic reuse/attestation is intentionally **not implemented** in this scheduling-only
change: the existing floating runner images, stable Rust and external resource/dependency chain do
not yet provide a complete immutable conditions attestation. The official gate still executes the
real suite rather than synthesizing success from a prior badge. Within one full run, the existing
six exact-name coverage receipts are retained; only real successful results can satisfy its aggregate.
If immutable condition receipts are implemented in a later authorized change, they must be verified
against the new checkout and actual inputs before any job is skipped.

## Safe transition for a live old regression

One scheduling-only commit carrying a documented [skip ci] marker may be used to avoid replacing an
already running old PR workflow where no required check applies. This marker is NOT_RUN for that
new commit. Confirm the old workflow run is still active and no new heavy run was scheduled after
the head update; do not change the ready state if this cannot be verified. PR ready/edit events are
not part of the new trigger list. A normal merge commit can schedule only the main development lane.
The old run's own head SHA and failures stay recorded; its results do not validate the new head.
No manual cancellation, re-run, bypass or administrator override is part of this transition.
