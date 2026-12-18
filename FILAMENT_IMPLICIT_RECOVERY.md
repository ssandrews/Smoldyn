# Checked implicit-network recovery

Implemented 10 November 2026. This repairs numerical failure handling and
linearization in the existing coupled Newton-GMRES solver. It does not change
elongation, capping, branching, steric/wall potentials or the configured physical
acceptance tolerances. Native upstream integrators retain their own algorithms.

An independent, default-off [junction-detachment fallback](FILAMENT_JUNCTION_RESCUE.md)
can now intervene after ordinary recovery is exhausted. Unlike the numerical
repairs below, this explicitly changes network connectivity and logs each change.

## Controls and reruns

For a terminal snapshot of solver and filament state, see
[failure diagnostics](FILAMENT_FAILURE_DIAGNOSTICS.md).

Inside every mobile `implicit_network` filament type:

```text
implicit_recovery 1
implicit_max_bisections 4
```

These are the defaults. `implicit_recovery 0` selects the legacy inner solve,
fixed probe scale, elastic-trim fallback and no subdivision. With recovery on,
`implicit_max_bisections 0` permits linearization/inner-solve repairs but no
mechanical subdivision. Allowed depth is 0..8. All mobile coupled types must
agree on both choices; fixed types need not match.

After the cached and stricter inner solves have been tried, the final
finite-difference line search can take up to 20 halvings (minimum correction
factor 2⁻²⁰, formerly 2⁻¹¹). The first 12 trials and the acceptance rule are
unchanged. Additional force evaluations occur only when those trials fail.
This reduces the Newton correction, without reducing the simulation
timestep or changing the Brownian increment. The runtime summary counts
extended searches and how many accepted a smaller correction.

The original outer timestep and chemical rates are unchanged. For
`time_step 0.0001` and `steric_substeps 1`, depth 4 permits leaf mechanical steps
down to 0.00000625 s. At most 16 leaves / 31 tree attempts are possible per
requested mechanical interval. A Newton restart/inner retry within an attempt
does not add a chemical step.

Separate project inputs preserve old trajectories:

- `../Free_growth_hybrid_brownian_fixed_60s_repaired.txt`;
- `../Free_growth_hybrid_brownian_elastic_60s_repaired.txt`.

They retain the existing banded preconditioner, 16 seeds, 60 s duration,
Brownian motion and overlap elongation. Recovery controls are grouped at the
front and each writes a distinct `_repaired_frames.txt` output. The optional
`banded_isotropic` preconditioner is also compatible; it remains a separate
choice, rather than being substituted to obtain these recovery results.

## Stricter inner solves

Ordinary Newton uses the existing 5% relative preconditioned GMRES target.
If backtracking fails, the existing cached-to-reference fallback is tried first.
Reference corrections can then retry at 0.5% and 0.05%, restoring the accepted
Newton base and frozen length tangent each time. The Krylov ceiling is not
silently raised. Probe size also tightens during these exceptional retries.

If a phase still cannot converge, one bounded Newton restart uses the original
mechanical starting state and the SAME sampled noise, at stricter inner
accuracy. Normal accepted steps pay none of these extra solve costs. Projected
predictor failure still falls back to Newton under its existing rules; the
chosen method's acceptance criterion is not relaxed.

Terminal errors now identify backtracking, Newton limit, GMRES limit/breakdown,
Jacobian/preconditioner trouble or initial residual/clamp failure rather than
reporting every failure as an undifferentiated convergence error.

## Steric and wall linearization

The full cached operator already differentiates closest points, normals and
endpoint force weights. Elastic branch-neighborhood exclusions previously
disabled that operator because their contour trim bounds move with segment
length. The new `filStericTrimDerivative()` follows exactly the same eligibility
and min/max branches as the existing exclusion helper and differentiates the
active bounds:

```text
cut = (excluded_reach - preceding_contour_length) / segment_length
dcut = -(d_preceding_length + cut*d_segment_length) / segment_length
```

The closest-parameter derivative includes these moving bounds, followed by
distance/normal and original-endpoint interpolation-weight derivatives. The
radius/exclusion rule itself is unchanged. This retains analytic products for
elastic trimmed contacts instead of rejecting the whole network cache.

When residual finite differences are necessary, a separate reusable geometry
cache bounds the probe by predicted closest-point fraction changes and distance
to active-feature limits. It also checks rectangular-wall active-set margins.
The ordinary displacement scale remains 1e-9 um where safe; a coordinate-aware
roundoff floor prevents meaningless tiny probes. The actual failed elastic
contact's safe probe is about 2.07e-11 um.

Rectangular penalty derivatives retain their original normal stiffness and
radius offset. Loaded force-clamp height response retains the weighted coupled
derivative, including fixed supports; approach and travel-stop states retain
their existing frozen/active behavior. Full nonlinear residuals rebuild actual
contact/wall states for each trial. Unsupported curved/native interaction
blocks still use complete residual differences; useful capsule probe limits
are retained even if a curved wall has no analytic block.

Contact feature changes, trim-eligibility switches, coincident centerlines and
exact parallel gauges remain nonsmooth cases. Frozen feature derivatives are
local linearizations, not a claim that a global classical Hessian always
exists. Recovery is checked by the full nonlinear equation.

## Bounded subdivision with Brownian bridges

A requested interval of length h samples its thermal forces/torques once.
Newton, cached/reference changes, stricter solves and line searches reuse them.
If recovery fails, restore that attempt's coordinates, material frame, rolls
and force-clamp trial state before subdivision.

For parent force Fp, draw an independent bridge force B with the PARENT h's
thermal amplitude, and use:

```text
h_left = h_right = h/2
F_left  = Fp + B
F_right = Fp - B
(h/2)*F_left + (h/2)*F_right = h*Fp
```

Each child has the proper half-step Gaussian variance. Unconditionally the
child driving increments are independent; conditionally they sum to the already
sampled parent. The same construction applies to segment roll torque. Current
node mobilities/thickness factors remain fixed within the chemical interval,
as in the existing architecture. The driving increments are preserved; nonlinear
mechanical displacements need not equal one coarse backward-Euler step.

The right child's noise waits in a reused per-depth buffer while the left child
is advanced. Descendants split their own sampled increment; they never discard
and replace a rejected parent. Bridge draws use the existing worker sampler,
preserving worker-count reproducibility. Additional bridge draws will change
the later shared RNG stream, so a subdivided run does not retain the original
unsplit chemistry draw sequence forever.

Each child recomputes its start-gradient constraints and force/clamp
linearization. Chemistry is outside this recursion and runs only once.
Approach motion uses the child's dt; failed trials restore the prior panel
trial position and engagement state. Actual panels/oldpoints/boxes commit only
through the original outer surface transaction.

If the depth bound or resources are exhausted, the existing outer snapshot
restores ALL mechanical leaves, even if an earlier leaf succeeded. Chemistry
already applied is retained, as before. This remains a terminal failure, not
a restart checkpoint or a retry-until-success noise selection scheme.

## Organization and memory

- Existing filament work slot 1 holds the current attempt's geometry/material
  start; slot 2 retains the complete outer rollback snapshot.
- Only pending right-child thermal arrays need a depth stack. This buffer is
  allocated lazily on the first split, reused, and shared across workers.
  Current storage reserves four doubles per stored node per configured level
  plus one spare level; default depth 4 is about 160 bytes/node after a split.
- Clamp snapshots contain panel-owned trial state, not duplicated surface
  geometry or a second box index. Evaluation counters remain cumulative.
- No dense global Jacobian, new third-party dependency, independent spatial
  grid, per-worker full-force copy or per-timestep OS thread creation was added.

The recovery summary reports stricter inner attempts, Newton restarts, limited
probes, rejected mechanical attempts, bridge splits and maximum depth. Accepted
step counts describe mechanical leaf solves; with subdivision they need not
equal the number of chemical timesteps. A later terminal outer rollback can
invalidate previously solved leaves in that interval.

## Validation and measured cost

All 19 native CTest tests pass in both the worker-enabled and serial Release
builds, including the new recovery and operator regression cases.

Both supplied old failures were replayed with recovery DISABLED through the
original prefix and enabled exactly at the failing outer step. The legacy
0.5-second full-precision states/material frames/subsequent RNG probes first
matched the preserved pre-repair executable bit for bit.

| Case | Original failure | Recovery enabled at | Verified continuation | Result |
|---|---:|---:|---:|---|
| Fixed lengths | 2.1087 s | 2.1087 s | 2.2 s, 3,142 segments | Zero terminal failures; 8 geometry-limited probes |
| Elastic lengths | 2.1424 s | 2.1424 s | 2.2 s, 2,949 segments | Zero terminal failures; 3 geometry-limited probes |

Neither continuation required subdivision or stricter-inner retries: improved
contact derivatives/probe locality handled those events. This does not mean
the fallbacks were left untested. Dedicated regressions verify:

- actual nonlinear recovery requiring subdivision;
- actual Brownian adaptive mechanics preserving the original center-of-mass
  driving increment and bitwise-identical 1/4-worker trajectories/next draws;
- correct bridge child variances, zero cross-covariance and conserved parent
  translation/roll increments in 2D/3D with heterogeneous mobility;
- bounded impossible-constraint failure, full geometry rollback, restored dt,
  growth chemistry applied once and exact expected RNG consumption;
- elastic moving-trim derivatives against independent centered differences;
- the actual near-parallel failure geometry, analytic derivatives against
  small-probe differences, and wall active-set probe bounds;
- existing contacts, constrained/hybrid growth, fixed anchors, surface/clamp
  transactions, projected-method and upstream compatibility checks.

Normal-path timing, same Release/OpenMP build family, two sequential repeats
in reversed order, first 0.5 simulated seconds / 5,000 steps, excluding startup
and scheduled dumps:

| Case | Preserved pre-repair executable | Repaired executable |
|---|---:|---:|
| Fixed-length Brownian | 16.021 s | 16.023 s |
| Elastic Brownian | 9.357 s | 9.333 s |

There is no measurable normal-path slowdown in these small samples; differences
are within timing variation. Recovery work is intentionally additional work
when needed. No speedup or completion guarantee is inferred for a full 60-second
production run. Tests do not establish equilibrium or timestep accuracy for
every geometry, and no Linux/Narval run was performed.

Raw logs, source backup, exact-prefix replays, timings and inputs are under
`../profiling/implicit_recovery_2026_11_10/`.

## Changed files

| File | Purpose |
|---|---|
| `smoldyn.h`, `smolfilament.c` | Recovery controls, defaults, parser and initial report |
| `smolfilamentimplicit.c` | Tight inner fallback, local probes, bounded bridge recursion and diagnostics |
| `smolfilamentsteric.c/.h` | Same exclusion geometry differentiated; control validation and internal interfaces |
| `smolfilamentoperator.c` | Elastic trim/weight derivatives, contact feature and wall probe limits |
| `tests/test_filament_recovery.c` | Stochastic, actual adaptive-motion, rollback and parser oracles |
| `tests/test_filament_operator.c` | Moving elastic trim, actual near-parallel case and wall probe regression |
| `tools/profile_filaments.c` | Controlled recovery switch at a chosen original step and machine-readable counters |
| `CMakeLists.txt` | Register the native recovery test |
