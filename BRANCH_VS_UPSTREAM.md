# Filament branch versus Steve's upstream

This branch is an exploratory implementation for branched-actin growth and
compression experiments. It preserves ideas, configuration choices and tests
for Steve Andrews and Matt Akamatsu to review. The intended review destination
is the **MatsulabUW fork**. This document does not request a wholesale merge
into `ssandrews/Smoldyn`.

## Exact comparison scope

Reviewed on 15 December 2026:

| Reference | Commit | Meaning |
| --- | --- | --- |
| Exploratory code | [`e321796f9a2d39ead0b17f2c4475559ad88cb37f`](https://github.com/jsun76/Smoldyn_project_Junjie/commit/e321796f9a2d39ead0b17f2c4475559ad88cb37f) | Branch `junjie/filament-sterics`; documentation added after this commit |
| Last upstream revision merged into this branch | [`3e754d505fdeaf26e65bfe6fbe2a5ee9f4c5275d`](https://github.com/ssandrews/Smoldyn/commit/3e754d505fdeaf26e65bfe6fbe2a5ee9f4c5275d) | Local `upstream/master` still points here |
| Current upstream verified through GitHub | [`7895fe1e03b68d1b9bb5be35d2a7b1e6dd668f34`](https://github.com/ssandrews/Smoldyn/commit/7895fe1e03b68d1b9bb5be35d2a7b1e6dd668f34) | Upstream `master`, 38 commits beyond the merged revision |
| Lab fork's current `master` | [`3fb789fc78350ba94dc4ae1abe9d46c216a81ec8`](https://github.com/MatsulabUW/Smoldyn/commit/3fb789fc78350ba94dc4ae1abe9d46c216a81ec8) | Older base; an unfiltered PR includes upstream work as well as our extensions |

The current-upstream assessment below uses the merged upstream source and the
GitHub comparison from that revision to the verified upstream head. The
[saved review evidence](docs/handoff/upstream_review.json) records those 38
commits, changed paths and the upstream filament patch. It is a source review,
not a build or runtime validation of upstream head. No new upstream merge was
performed while preparing this documentation.

Useful fixed comparisons:

- [Exploratory changes against the merged upstream revision](https://github.com/jsun76/Smoldyn_project_Junjie/compare/3e754d505fdeaf26e65bfe6fbe2a5ee9f4c5275d...e321796f9a2d39ead0b17f2c4475559ad88cb37f).
- [Steve's subsequent upstream changes](https://github.com/ssandrews/Smoldyn/compare/3e754d505fdeaf26e65bfe6fbe2a5ee9f4c5275d...7895fe1e03b68d1b9bb5be35d2a7b1e6dd668f34).
- [November integration and compatibility decisions](UPSTREAM_INTEGRATION_2026-11-10.md).

## Capability inventory

The status vocabulary is **absent**, **overlaps Steve's X**, or **superseded**.
An absent status describes this particular implementation/option, not a claim
that upstream lacks the entire physical capability. Experiment references use
local file/group names because the proposed historical E01-E14 index has not
yet been fully audited.

| Capability | Keywords / entry points | Main files | Tests / evidence | Status upstream at verified head | Experiments using it | Recommendation |
| --- | --- | --- | --- | --- | --- | --- |
| Soft capsule excluded volume with cached neighbors | `steric_radius`, `steric_stiffness`, `steric_skin`, `steric_growth_check` | [smolfilamentsteric.c](source/Smoldyn/smolfilamentsteric.c), [smolboxes.c](source/Smoldyn/smolboxes.c) | [test_filament_steric.c](tests/test_filament_steric.c): exhaustive search oracle, queries, force/contact checks | overlaps Steve's `filament_interaction ... softwall` | Steric/no-steric history; all final campaign cases | needs discussion: compare force, radius and junction-exemption conventions before choosing one |
| One shared spatial partition; anticipated-density setup | `filament_box_density`, `segmentinbox`, borrowed `BoxGrid` view | [smolboxes.c](source/Smoldyn/smolboxes.c), [smoldyn.h](source/Smoldyn/smoldyn.h) | Native box oracle and `shared_grids` / `unified_boxes` in steric tests | overlaps Steve's native `filseg` / `filend` box lists | Coupled growth and final campaign | Steve should take the idea: occupied-box clearing / cache reuse where profiling justifies it; retain one owner of spatial storage |
| Coupled nonlinear network integrator | `dynamics implicit_network` | [smolfilamentimplicit.c](source/Smoldyn/smolfilamentimplicit.c), [smolfilamentsteric.c](source/Smoldyn/smolfilamentsteric.c) | Steric, upstream-junction, clamp and constraint tests | overlaps Steve's native `Implicit`, which is a per-filament linearized method | Fixed/elastic comparisons and final campaign | needs discussion: network coupling is the distinctive feature; do not describe implicit integration itself as new to Smoldyn |
| Shared-node-aware preconditioners | `implicit_preconditioner diagonal`, `banded`, `banded_isotropic` | [smolfilamentprecond.c](source/Smoldyn/smolfilamentprecond.c) | [test_filament_preconditioner.c](tests/test_filament_preconditioner.c), cached/isotropic CTest variants | overlaps Steve's analytic local stiffness and new direct band solve; these network preconditioner options are absent | Solver comparisons; final campaign uses `banded` | needs discussion: compare coupled blocks with the updated native band solver |
| Cached force-Jacobian products | `implicit_jacobian cached` / `finite_difference` | [smolfilamentoperator.c](source/Smoldyn/smolfilamentoperator.c) | [test_filament_operator.c](tests/test_filament_operator.c): products versus reference probes | overlaps Steve's analytic `filComputeDerivForceMat`; network cached product implementation is absent | Solver tests and final campaign | Steve should take the idea where reusable network products reduce force recomputation |
| Shared-network inextensibility and optional projected predictor | `force_length < 0`, `constraint_*`, `implicit_method projected` | [smolfilamentconstraint.c](source/Smoldyn/smolfilamentconstraint.c), implicit module | [test_filament_constraint.c](tests/test_filament_constraint.c), projected/fixed clamp variants | overlaps Steve's negative-force constraints; shared-root forest solver and this predictor are absent | Fixed/elastic comparison; disabled in elastic final campaign | needs discussion: different physical model; no general speedup established |
| Parallel mechanical work and eligible chemistry preparation | `filament_workers`, `OPTION_FILAMENT_WORKERS` | [smolfilamentparallel.c](source/Smoldyn/smolfilamentparallel.c), steric/implicit modules, [CMakeLists.txt](CMakeLists.txt) | Worker/RNG checks in steric tests; [test_filament_brownian.c](tests/test_filament_brownian.c) | absent for this optional network worker implementation | Worker studies; final campaign requests four workers per run | Steve should take the idea with explicit ownership and serial stochastic ordering |
| Brownian switch and deterministic worker preparation | `brownian_motion` | [smolfilament.c](source/Smoldyn/smolfilament.c), steric module, [random2.c](source/libSteve/random2.c) | Brownian-worker checks and Gaussian reseed oracle | overlaps Steve's existing thermal dynamics; switch/worker preparation is the extension | Brownian comparisons; enabled in final campaign | needs discussion: preserve the noise law and document changes to RNG ordering when noise is disabled |
| Nonlinear recovery with Brownian-bridge subdivision | `implicit_recovery`, `implicit_max_bisections` | implicit/steric modules | [test_filament_recovery.c](tests/test_filament_recovery.c); rollback and bridge oracles | overlaps Steve's newer `Implicit` thermal-kick subdivision and Brownian bridge | Repaired Brownian runs and final campaign | needs discussion: our retry is nonlinear network recovery; upstream now independently addresses large thermal kicks |
| Junction azimuth regularization / bounded fixed-length azimuth | `branch_azimuth_spring`, `branch_azimuth_soften_angle`, `branch_azimuth_limit` | filament, steric header, operator and constraint modules | Junction pole, operator and fixed-length constraint tests | overlaps Steve's bounded azimuth-force denominator; periodic/softened and constraint choices are absent | Periodic/softened histories; fixed-angle tests; final campaign uses softened periodic spring | needs discussion: these choices alter junction mechanics and require validation |
| Last-resort release of a dominant failing junction | `implicit_junction_detach_fraction`, `implicit_junction_detach_limit` | implicit/steric modules, native `filRemoveJunction` | Recovery selection and COMMIT/ROLLBACK checks | absent for this residual-triggered intervention | Double-capping rescue and enabled final campaign | needs discussion: changes connectivity; not a measured Arp2/3 off-rate |
| Prescribed elongation into occupied space | `elongation_model overlap` | filament/growth/parallel dispatch | Steric `growth_switch`; native force-feedback bridge test | overlaps Steve's native barbed-end force-sensitive growth, but this bypass option is absent | Overlap-growth histories and final campaign | needs discussion: useful controlled model, with unrestricted growth work and possible crossing |
| Historical 'elongation permission fix' | `filAddOneRandomSegment(..., constraints=0)` and the overlap call-site | [elongation audit](docs/handoff/ELONGATION_PERMISSION.md) | Minimal native config and low-level check described in audit | superseded: merged upstream already handles `constraints=0`; no surviving helper-level bug fix is established | Historical growth debugging; current overlap mode remains a distinct choice | drop ours as a claimed unique bug fix; retain explicit growth-mode tests |
| Alternative mechanochemical elongation | `elongation_model mechanochemical`, `elongation_step`, `elongation_energy`, `elongation_stiffness` | [smolfilamentgrowth.c](source/Smoldyn/smolfilamentgrowth.c) | [test_filament_growth.c](tests/test_filament_growth.c) | overlaps Steve's native force-sensitive `barbed` state; continuous rest-length/work-budget implementation is absent | Mechanochemical / compliant-tip trials; not selected by final campaign | needs discussion: alternate growth law, not interchangeable with native kinetics |
| Ideal constant-load panel clamp | `force_clamp ... [approach SPEED]`, existing runtime `set` | [smolsurface.c](source/Smoldyn/smolsurface.c), implicit/steric coupling | [test_force_clamp.c](tests/test_force_clamp.c), clamp CTest variants | overlaps Steve's `applysurfaceforce` and surface mobility; algebraic force-balance controller is absent | Force-clamp comparisons and final compression cases | needs discussion: ideal clamp versus finite-mobility surface dynamics |
| Failure snapshots, phase profiling and progress | `filament_failure_file`, `OPTION_FILAMENT_PROFILE`, terminal progress | implicit module, [smolprofile.c](source/Smoldyn/smolprofile.c), [smolsim.cpp](source/Smoldyn/smolsim.cpp), [tools](tools) | Recovery tests, profiling notes and production logs | absent for these diagnostics; overlaps upstream reporting/GUI at a broader level | Numerical investigations and all final terminal runs | Steve should take the idea: failure-state retention and low-frequency progress reporting |

## What the current upstream already added

The November merge already brought in native two-ended states/length banks,
junction objects, loops, shared box segment lists, surface binding/motion,
barbed-end kinetics, analytic stiffness, persistence-length and mobility work.
These are Steve's contributions, not extensions invented by this branch.

Since that merge, upstream additionally contains:

- [`444ffb13`](https://github.com/ssandrews/Smoldyn/commit/444ffb13): native `Implicit` now checks segment-vector and relative-roll moves, subdivides large thermal kicks using a Brownian bridge, and uses a direct band solve with BiCGSTAB fallback. This materially changes the solver comparison we previously made.
- `barbedEnd2D_2` and `actinBox3D` lid-growth examples; subsequent viscosity adjustment in `actinBox3D`.
- Library state/output/filament accessors, corrected run-in-pieces command scheduling, and a Rust GUI with filament rendering.
- Manual/example updates and later string-size/CI repairs.

The commit/path evidence is in [upstream_review.json](docs/handoff/upstream_review.json).
No speed or long-run stability comparison against that current upstream has
been performed for this handoff. Older timing tables must retain their original
revision, model and measurement window.

## Compatibility and model boundaries

1. **Native structures own identity and topology.** We use native segment/node,
   junction, end-state and length-bank structures. Derived shared-root, neighbor,
   constraint and solver arrays are invalidated/rebuilt after topology changes.
2. **One box system.** `BoxGrid` borrows `sim->boxs`; it does not allocate a
   second lattice. Native `boxstruct.filseg/nfilseg/maxfilseg` stores centerline
   membership. Radius/skin halos belong to searches; cached pairs belong to
   contact workspaces. See the [review guide](PR_REVIEW_GUIDE.md).
3. **Optional physical models remain explicit.** Native contacts and capsule
   contacts can add together if both are enabled. Likewise, native moving
   surfaces and an ideal clamp must not independently move the same panel.
4. **Solver changes are separated from physical changes.** A preconditioner
   changes a solve approximation; inextensibility, azimuth regularization,
   overlap growth and junction detachment change the model.
5. **Native integration remains available.** `implicit_network` is an added
   dispatch choice. No equivalence of 3-D material-frame trajectories or of
   steady-state statistics is asserted between it and native `Implicit`.

## Validation, packaging and experiment provenance

The current installed Windows Release/OpenMP build was checked for this
handoff; see [validation and scope](PR_REVIEW_GUIDE.md#validation-and-packaging)
and [the CTest log](docs/handoff/ctest-local.txt). This is distinct from a fresh
checkout build, current-upstream testing, or a calibrated actin validation.

Two test sources referenced by CMake and four companion technical notes were
found locally but untracked at the start of this documentation task. The review
guide lists them explicitly. They need to accompany the documentation commit;
otherwise a checkout of the published code cannot reproduce that test build.

Final inputs, outputs, analysis scripts, Simularium conversion and the standalone
full-checkpoint runner live outside the tracked engine change set. Their local
handoff locations and scientific caveats are listed in the review guide. In
particular, `savesim` / FIL coordinate dumps must not be described as complete
filament checkpoints. The standalone runner is engine/ABI-specific.

This Markdown records the code available for review; it does not certify that
a PR has been opened or that the branch has been pushed to the lab fork.
