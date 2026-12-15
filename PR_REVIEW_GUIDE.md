# Review guide: exploratory filament mechanics

Read [BRANCH_VS_UPSTREAM.md](BRANCH_VS_UPSTREAM.md) first for the pinned code
revisions, current-upstream overlap and per-feature recommendations. This file
explains the implementation for a reviewer who has not followed the project.

## Problem and intended use

The project models growing branched-actin networks and their response to a
loaded lid. During development, geometrically blocked growth, contact-free
packing and junction/thermal instabilities motivated several alternative
models and numerical methods. The branch keeps those choices explicit so
their consequences can be compared.

The handoff is an exploratory reference for selective adoption. Successful
integration tests establish particular numerical invariants, not that every
long growth experiment converges or reproduces Bieling et al. (2016).

## Code organization

| File | Responsibility and owner |
| --- | --- |
| [smoldyn.h](source/Smoldyn/smoldyn.h), [smoldynfuncs.h](source/Smoldyn/smoldynfuncs.h) | Native simulation/type structures plus extension options and helper declarations |
| [smolfilament.c](source/Smoldyn/smolfilament.c) | Input/defaults, native topology/chemistry/forces, model selection and dispatch hooks |
| [smolboxes.c](source/Smoldyn/smolboxes.c) | Original box allocation/indexing, native filament payload and halo query helpers |
| [smolfilamentsteric.c](source/Smoldyn/smolfilamentsteric.c) / [.h](source/Smoldyn/smolfilamentsteric.h) | Contact pairs, shared-node movement workspace, topology cache, thermal preparation and coupled-step scheduling |
| [smolfilamentimplicit.c](source/Smoldyn/smolfilamentimplicit.c) | Network residual, Newton-GMRES, retries, diagnostics and optional detachment transactions |
| [smolfilamentprecond.c](source/Smoldyn/smolfilamentprecond.c) | Reusable local diagonal/banded/isotropic solve approximations |
| [smolfilamentoperator.c](source/Smoldyn/smolfilamentoperator.c) | Cached local force derivatives and geometry-aware numerical probes |
| [smolfilamentconstraint.c](source/Smoldyn/smolfilamentconstraint.c) | Mobility-weighted shared-node fixed-length projections and optional azimuth bound |
| [smolfilamentparallel.c](source/Smoldyn/smolfilamentparallel.c) | Eligible end-state/length-bank preparation with ordered topology mutations |
| [smolfilamentgrowth.c](source/Smoldyn/smolfilamentgrowth.c) | Optional continuous-rest-length mechanochemical model |
| [smolsurface.c](source/Smoldyn/smolsurface.c) | Optional clamp state attached to existing rectangular panels; existing parser/runtime command paths |
| [smolsim.cpp](source/Smoldyn/smolsim.cpp), [smolcmd.c](source/Smoldyn/smolcmd.c) | Global configuration, runtime commands and terminal progress/output hooks |
| [smolprofile.c](source/Smoldyn/smolprofile.c) / [.h](source/Smoldyn/smolprofile.h), [tools](tools) | Optional nested phase timers and benchmark frontends |
| [random2.c](source/libSteve/random2.c) / [.h](source/libSteve/random2.h) | Thermal sampling helpers and clearing cached Gaussian draws on reseed |
| [Geometry.c](source/libSteve/Geometry.c) / [.h](source/libSteve/Geometry.h) | Segment geometry helper used by contact calculations |
| [CMakeLists.txt](CMakeLists.txt) | Optional OpenMP/profile/test builds; additional modules linked into existing targets |

The `filamentstericstruct` name is historical: it also owns shared movement and
implicit workspaces when capsule sterics are disabled. It is a cache/workspace
under the existing filament superstructure, not a second authoritative network.

## One outer timestep, intuitively

1. Native end-state transitions run before length changes: a tip capped now
   does not also elongate in that step. End velocities accumulate into native
   length banks, whole-segment growth/shrinkage updates topology, and branch
   creation follows the existing chemistry dispatch.
2. A pending-insertion list makes new segments visible to later collision
   queries before the ordinary box lists are refreshed.
3. Coupled mechanics rebuilds shared-node membership only when topology needs
   it. Rigid tree junctions share a translational root; attached drags add and
   root mobility is inverse total drag. Loop-closing junctions retain native
   positional springs rather than silently merging every loop into one root.
4. Mechanics uses `h = dt / max(steric_substeps)`. This subdivides mechanics
   even without sterics; chemistry remains at the outer `dt`.
5. At a trial state, native geometry/ordinary forces and selected contact/wall
   forces are evaluated. The implicit solver accepts a converged state or
   performs bounded recovery. Noise is retained through line searches; bridge
   subdivision preserves the parent stochastic increment.
6. An active clamp must also satisfy its load/bounds rules. Failure restores
   the outer interval's mechanical state. Previously applied chemistry is
   retained, so a terminal failure dump is not an accepted full-step restart.
7. Existing output commands emit observations at their configured intervals.
   The terminal progress display is throttled; it is not a print on every step.

## Why `BoxGrid` exists

The original box superstructure owns the cells, dimensions, panel lists,
molecule lists and native filament segment/end lists. `BoxGrid` is a borrowed
coordinate/query view of that same storage. It centralizes conversions from
positions or bounding ranges to existing cells. `BoxGridCell` provides access
to one of those cells; it does not own a second cell.

The physical segment centerline is registered in every native box it crosses.
A capsule query widens its search by radius and neighbor skin. A segment can
therefore occur in several queried cells, so stamps/deduplication avoid testing
the same candidate repeatedly. Occupied-box bookkeeping avoids clearing every
empty cell in a tall chamber.

The contact module additionally owns a reusable **pair list** and reference
positions. Topology edits and sufficiently large displacement invalidate it.
A valid pair list survives ordinary list refreshes. Pair caching is separate
from owning a spatial grid. Expected-density initialization can choose an
initial resolution; no density-driven resizing during a run was added.

## Capsule force and contact exclusions

For closest centerline distance `d`, combined radius `R`, penetration
`delta = max(R-d, 0)`, and pair penalty `k`, the contact model uses the harmonic
overlap energy `E = k*delta^2/2`. Equal/opposite forces act along the separation
normal and are distributed to segment endpoints using closest-point weights.
Shared-node force gathering then sums all incident contributions.

The force is soft and finite for a finite penetration. It permits overlap and
does not guarantee noncrossing topology. Adjacent/connected material needs a
small junction exclusion so a branch does not repel its own attachment.
The exemption is local; the distant mother/daughter segments still collide.
See [sterics](FILAMENT_STERICS.md) for degeneracies and mixing conventions.

Native `filament_interaction` and this capsule model are separate choices.
Enabling both can double-count physical repulsion. Rectangular project
`confine_surface` walls use continuous supporting-plane penalties; they are
not finite collision patches merely because their drawn panels are finite.

## What the implicit solver changes

For translations it solves

```text
R(u) = u - h M F(x_old + u) - thermal_increment = 0
```

Material rotations add scaled angular unknowns/residuals. Newton corrects the
nonlinear network state; restarted GMRES computes each correction. The
reference Jacobian product probes the residual. The cached option applies
local force derivatives and falls back to the complete reference residual for
unsupported geometry/interactions.

The banded preconditioner reuses compatible analytic stretching/bending
formulas as local positive approximations. Shared-root ownership/drag and
overlapping filament blocks adapt them to the network. This approximation is
not a replacement force law; the actual residual determines acceptance.
`banded_isotropic` is a cheaper optional bending surrogate, not a universally
better preconditioner. See [implicit](FILAMENT_IMPLICIT.md),
[preconditioning](FILAMENT_PRECONDITIONER.md),
[operator](FILAMENT_FORCE_OPERATOR.md), and
[Brownian optimization](FILAMENT_BROWNIAN_OPTIMIZATION.md).

Fixed length is selected with the native negative `force_length` convention.
The network projection respects shared roots and mobility. Forest elimination
accelerates suitable constraint graphs; a general iterative path remains for
other cases. Removing stretching stiffness also introduces projection work,
so it need not make a run faster. See [constraints](FILAMENT_CONSTRAINTS.md)
and the experimental [projected predictor](FILAMENT_PROJECTED.md).

## Recovery versus changing the model

- Stricter inner solves, smaller accepted Newton corrections, geometry-aware
  probes and bounded Brownian-bridge subdivisions aim to solve the same step
  equation more reliably. See [recovery](FILAMENT_IMPLICIT_RECOVERY.md).
- Periodic/softened azimuth springs change the junction response. An optional
  fixed-length azimuth bound changes admissible configurations.
- Residual-triggered junction detachment changes topology. After ordinary
  recovery fails, it can tentatively release a dominant junction, retry with
  existing noise, and commit only if the outer interval succeeds. It preserves
  filaments and residual tolerances. It is disabled by default and has no
  calibrated biochemical off-rate. See [junction rescue](FILAMENT_JUNCTION_RESCUE.md).

The [failure file](FILAMENT_FAILURE_DIAGNOSTICS.md) stores nearby geometry,
forces, residuals, contact/junction state, line searches and recovery history.
Consult final status and detachment COMMIT/ROLLBACK logs: a captured failure
attempt can subsequently be rescued.

## Growth and load are explicit physical choices

`elongation_model overlap` accumulates prescribed contour growth, inserts a
whole segment even into occupied wall/filament space, and lets the next
mechanical phase resolve forces. It bypasses native barbed-end load feedback.
It has no finite chemical-work budget or specified stall force, so it should
not be presented as a Brownian-ratchet growth law. Branch births retain their
own checks. See [growth choices](FILAMENT_GROWTH.md) and the
[permission audit](docs/handoff/ELONGATION_PERMISSION.md).

`elongation_model mechanochemical` is a separate continuous terminal rest-length
model with work bounds/refinement. It has compatibility restrictions, including
plus-end growth and avoiding a second force-sensitive kinetic law.

The ideal clamp attaches controller state to an existing rectangular panel. It
chooses panel position to balance the selected filament reaction against a
total imposed load, with travel bounds and optional approach before engagement.
It introduces no plate inertia. A native positive-mobility surface cannot also
be moved by this controller. Force units follow the actual model; stress needs
an explicit area denominator. See [clamp documentation](FILAMENT_FORCE_CLAMP.md).

## Worker ownership and performance limits

The existing OpenMP budget schedules independent geometry/ordinary-force work,
pair evaluation, shared-root gathers and eligible vector work. Each pair has
private output; ordered accumulation avoids concurrent writes to a shared
node. Native transitions and topology births retain their serial random/mutation
order. Eligible chemistry preparation can be parallel; generic competing or
force-sensitive chemistry falls back to the serial path. Brownian random draws
retain their order while preparation/assignment can use workers.

Small networks use fewer workers. Serial pair reduction, Krylov reductions,
memory traffic, load imbalance and changing topology limit scaling. Four
workers are a requested budget, not a claim of fourfold speedup. Published
historical benchmarks are revision/model-specific. See
[workers](FILAMENT_WORKERS.md) and [profiling](FILAMENT_PROFILING.md).

## Validation and packaging

On 15 December 2026 the existing `build-filament-junction-rescue` Windows
Release/OpenMP build passed **19/19 CTest cases**. The
[captured log](docs/handoff/ctest-local.txt) identifies the cases and timings.
This reruns installed test binaries; it is not a fresh clean-checkout build or
a performance comparison. No production simulation was rerun for this document.

At the start of this review, these supporting files existed locally but were
not tracked by Git:

```text
FILAMENT_BROWNIAN_OPTIMIZATION.md
FILAMENT_FAILURE_DIAGNOSTICS.md
FILAMENT_IMPLICIT_RECOVERY.md
FILAMENT_JUNCTION_RESCUE.md
tests/test_filament_brownian.c
tests/test_filament_recovery.c
```

The last two are already referenced by CMake's optional test block. Include
them in the handoff commit before claiming the published branch can rebuild
that suite. The four notes are needed for the links above. See the explicit
[publishing file list and checklist](docs/handoff/PUBLISHING_CHECKLIST.md).

For a subsequent clean validation, configure a new build directory with
`OPTION_USE_OPENGL=OFF`, `OPTION_PYTHON=OFF`, `OPTION_EXAMPLES=OFF`,
`OPTION_FILAMENT_WORKERS=ON`, `OPTION_FILAMENT_STERIC_TESTS=ON`, Release mode
and an appropriate C/C++ toolchain. Build, then run CTest with output on failure.
The profile executable additionally needs `OPTION_FILAMENT_PROFILE=ON`.

Regression coverage includes exhaustive contact/query comparisons; native
junction/loop compatibility; spring/force products; shared constraints;
Brownian increments/RNG ordering; clamp balance; and rollback/detachment
transactions. Passing these does not establish accuracy at arbitrary timestep,
production-length stability, Linux/Narval portability, or experimental calibration.

## What is outside this engine PR

The surrounding project contains:

- `Smoldyn/final_runs/`: frozen campaign configs, launchers, outputs and recovery tools.
- `free_growth_test.py`, `compression_test.py`, viewer conversion tools: experiment analysis/visualization.
- `presentaion/`: five documented comparison groups, including historical limitations.
- `final presentation/extended_2026-12-11/`: dated final-run report, metrics, plots and slides.
- `Smoldyn/final_runs/resume_8/`: standalone engine/ABI-specific full checkpoint runner, beyond ordinary FIL dumps.
- `handoff/junjie-sims/`: organized data archive and file/checksum catalog.

These project-level or untracked assets are not automatically included in
`e321796` or the engine PR. Code belongs in the actin-sims repository; data
belongs under the lab Drive `junjie-sims` folder. The local archive's upload
status must be verified separately.

Final configurations use elastic segments, Brownian motion, prescribed overlap
growth, capsule sterics, softened periodic azimuth, banded/cached network solves
and optional numerical detachment. They request four workers, 0.147 micrometres/s
elongation and 0.45/s capping; branching varies across cases. The first estimated
post-reboot continuation is approximate. The December 11 report's loaded
velocities did not pass its stabilization screen. Snapshot geometric mean
filament length and footprint-normalized contour density are not automatically
the same observables as flux-derived length or calibrated volume density in
Bieling's assay. These facts limit scientific claims independently of code tests.

## Suggested review order

1. Agree on which overlapping physical model to retain: native versus capsule
   contacts; native surface mobility versus ideal clamp; native versus overlap
   or mechanochemical growth.
2. Review shared box/topology ownership and the network residual before its
   optimizations. Then review cached products, preconditioning and workers.
3. Review each model-changing regularization/detachment option independently.
4. Include missing test sources, run a clean build, then compare short native
   and coupled examples at pinned revisions before long production benchmarks.
5. Sync the lab review base in a separately reviewed operation. Its old master
   otherwise mixes Steve's inherited commits into our PR. Merge shared history;
   do not rebase/force-push this published exploratory branch.
