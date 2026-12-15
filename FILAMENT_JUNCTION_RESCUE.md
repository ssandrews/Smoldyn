# Optional last-resort junction detachment

Implemented 27 November 2026. This is an explicit **model intervention** for
exploratory runs: an overwhelmingly localized solver failure may release one
branch attachment. It is disabled by default. No filament or segment is deleted,
and no residual equation is ignored. Accepted timesteps must still satisfy the
original solver and constraint tolerances.

## Enable or disable

Inside each mobile `implicit_network` filament type:

```text
# Require at least 95% of total squared residual at one junction neighborhood.
# Set to 0 to disable; otherwise the allowed range is >0.5 through 1.
implicit_junction_detach_fraction 0.95
# Maximum tentative detachments per outer chemical timestep, not per substep.
# Default 1; allowed range 1 through 16.
implicit_junction_detach_limit 1
```

All implicit-network types must agree on these settings. Defaults are fraction 0
and limit 1. The option supports elastic or fixed-length segments, Brownian
motion, existing preconditioners/operators, and worker execution. It does not
apply to upstream's separate per-filament integrators.

The separate project-root input
`Free_growth_elastic_30s_branch12_cap_double_junction_rescue.txt` preserves the
original 30 s duration, seed, geometry, Brownian setting, elongation 0.15 um/s,
branching 12/(um s), and capping 0.72/s. Only detachment controls and output names
are added. It starts at time zero; the trajectory is not a restart checkpoint.

```powershell
Set-Location 'C:\Users\sunju\Desktop\model\Smoldyn_project'
.\build-filament-junction-rescue\smoldyn.exe .\Free_growth_elastic_30s_branch12_cap_double_junction_rescue.txt -t
```

## Decision and transaction

1. Exhaust ordinary Newton/GMRES recovery and configured subdivisions first.
   Consider detachment only for Newton backtracking, Newton iteration-limit or
   GMRES iteration-limit failures with valid residuals. Allocation errors,
   infeasible constraints/clamps and invalid initial geometry are not triggers.
2. Require maximum absolute residual **greater than 10 times solver tolerance**.
   A large fraction of an already small residual is insufficient.
3. Score rigid branch junctions. The neighborhood contains the shared attachment
   root, the daughter's adjacent far-node root, and daughter/mother reference
   segment roll variables in 3D. Sum squared residuals, counting shared
   translations once; divide by the full network squared residual. Require the
   daughter's far-node translations to contribute at least 5% of the network
   total, so a bad mother node does not incriminate every attached daughter.
   Choose the largest eligible share. End-to-end bends and networks with
   loop-closing spring junctions are excluded from this first implementation.
4. Save the junction's identities, birth azimuth and both native list positions.
   Restore the failed attempt before calling existing `filRemoveJunction()`.
   Both filaments remain, including all segments, cap states and other branches.
5. Rebuild movement unions, effective drag and member lists. Invalidate capsule
   neighbor pairs because the released junction's contact exemptions disappear.
   Constraint/preconditioner/operator setup uses the existing rebuild mechanisms.
   No additional spatial grid is introduced.
6. Retry the same leaf with the **existing Brownian forces/torques**. Node counts
   and filament offsets are unchanged, so waiting bridge increments remain valid.
   Chemistry is not repeated and noise is not redrawn.
7. Commit only after the entire outer interval and force clamp succeed. If it
   still fails, restore junction objects, list orders, birth azimuths and shared
   ownership together with the existing mechanical rollback. The intervention
   budget applies across subdivisions and mechanical substeps.

This is a localization heuristic, not proof that the selected junction caused
the original force error. Another interaction at the same nodes can also meet
the criterion. Detachment models numerically induced debranching and changes
connectivity, growth and load transmission. It does not implement a measured
Arp2/3 dissociation mechanism. Account for logged detachments when interpreting
branch counts or comparing conditions.

## Records and performance

Console messages and append-only records are written to
`<filament_failure_file>.detachments.log`. Without full failure snapshots, the
name is `filament_failure.detachments.log` in the model directory. Records contain
ATTEMPT then COMMIT or ROLLBACK, event ID, outer simulation time, failed leaf
timestep, daughter/end, mother/node, residual share and maximum residual.

An unsuccessful ATTEMPT write prevents detachment. ATTEMPT alone, for example
after a process kill, does not establish acceptance. Logs append across reruns;
preserve them with each run's outputs. With full failure snapshots enabled, the
original failure is captured before intervention. Such a snapshot may now
describe a recovered attempt; consult the event log and final run summary, which
counts committed and rolled-back detachments.

Normal steps perform no selection scan, topology rebuild or event I/O for this
feature. Enabling it retains a bounded scalar solver trace. Selection is linear
in nodes plus junctions and occurs only after exhausted recovery. Rollback
records are bounded to 16 junctions, independent of network size.

## Code locations

- `source/Smoldyn/smoldyn.h`: threshold and intervention budget.
- `source/Smoldyn/smolfilament.c`: defaults, parsing, parameter display.
- `source/Smoldyn/smolfilamentimplicit.c`: selection, same-noise retry, event
  records and transactional native junction restoration.
- `source/Smoldyn/smolfilamentsteric.c`: validation and outer-interval commit,
  reusing existing movement/contact structures.
- `source/Smoldyn/smolfilamentsteric.h`: internal helpers.
- `tests/test_filament_recovery.c`: selection and transaction oracles.

## Validation

Built `build-filament-junction-rescue` in Release mode with OpenMP and GCC 13.3.
All 19 CTest checks passed, covering upstream compatibility, growth, sterics,
constraints, force clamps, preconditioners, cached operators and Brownian workers.
The expanded recovery test passed again after its final additions, including:

- Default-off behavior, parser rejection, absolute-residual and localization guards.
- Real elastic and fixed-length failures recovering through one detachment while
  preserving filament count, segment count and force-free geometry.
- Newly exposed capsule contacts appearing after junction exemptions are removed.
- A two-junction case enforcing a budget of one (rollback) versus two (success).
- Failed rescue restoring pointer identities, both list orders, geometry and
  original azimuth, with ATTEMPT/ROLLBACK records.
- One/four-worker Brownian rescue matching an explicitly detached reference
  trajectory and exact subsequent RNG stream, without full failure snapshots.
- Existing subdivision, outer rollback and Brownian-bridge variance checks.

A 0.05 s / 500-step smoke run of the new input completed without failures or
detachments. Artifacts are under project-root `profiling/junction_rescue_2026_11_27/`.
This verifies integration; it does not establish that the old 11.4153 s failure
or a full 30 s production trajectory will now finish. No expensive run was replayed.
