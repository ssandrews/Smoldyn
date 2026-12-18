# Optional Brownian-network preconditioner and thermal workers

Implemented and measured on 10 November 2026, following upstream integration
`5bee87f`. Both optimizations reuse the existing coupled solver, shared-node
mapping, filament work arrays and OpenMP worker schedule.

## Select the alternative

```text
# Global worker budget. 0 = existing automatic selection; 1 = serial.
filament_workers 0

start_filament_type actin
dynamics implicit_network
force_length -1
brownian_motion 1
implicit_preconditioner banded_isotropic
# Retain the other force, solver, growth and output settings of your model.
end_filament_type
```

`diagonal` remains the default; `banded` remains available unchanged. All mobile
coupled types must select the same preconditioner. Fixed types need not match.
Brownian workers are selected by the existing `filament_workers` budget; there
is no second pool or per-step thread creation. Small networks keep the original
serial path. The optional project model
`../Free_growth_fixed_brownian_60s_optimized.txt` enables this preconditioner with
automatic workers and a distinct output filename. The previous experiment is
preserved.

## Cheaper local stiffness

The full banded preconditioner uses directional stretching and bending gradient
outer products on consecutive triplets. In 3D its scalar half-bandwidth is 8.
The new alternative uses the positive, isotropic surrogate

```text
E_surrogate = 1/2 sum_j c_j |x_(j-1) - 2*x_j + x_(j+1)|^2
c_j = average_thickness * max(positive bending coefficients)
      / average_segment_length^2
```

Each Cartesian coordinate has an independent pentadiagonal block. Specialized
Cholesky and forward/back substitution use only three stored entries per scalar
variable, avoiding generic band loops, coordinate cross-coupling and repeated
orientation-gradient construction. The factor workspace changes from 35 to 17
doubles per stored filament node in 3D, including its RHS/diagonal/scaling arrays.
Existing allocations retain their high-water capacity if a larger mode was used
earlier.

The surrogate also includes isotropic positive axial springs for compliant tips
or elastic types, a local polar-junction bound, and the existing active-wall and
contact diagonal bounds. It is primarily intended for fixed-length, nearly
isotropic Brownian filaments. It can overestimate longitudinal bending and does
not reproduce the full anisotropic, torsional or inter-filament Hessian.

Shared-node drag and overlap weights are unchanged. The same constraint-aware
Schur correction, SHAKE projection, tangent derivative and rotational diagonal
remain in use. Factors are rebuilt at each Newton correction, including updated
contact/wall bounds. The actual Newton residual, cached/finite-difference force
operator, nonlinear line search, convergence tolerances, length tolerances,
force clamp and failure rollback remain active. This is a different
preconditioner, not a different physical force law or integration method.

## Deterministic Brownian workers

The native `gaussrandD()` uses global SFMT state, polar rejection and one saved
Gaussian. Calling it concurrently would introduce races and change trajectories.
The two-stage batch API in `libSteve/random2.c` therefore:

1. Consumes uniforms and rejection decisions in the original serial order,
   preserving an incoming saved Gaussian and any outgoing unpaired draw.
2. Converts disjoint accepted pairs with Box-Muller on workers.
3. Scales node forces and segment roll torques into private filament work arrays
   using the existing length-balanced mechanical schedule.

A barrier completes pair conversion before scatter. No worker touches global
RNG state. Noise is drawn once per mechanical interval and reused by Newton,
GMRES, line searches and residual trials. The allocation is shared, reused,
about four doubles per stored 3D node, not one copy per worker. Allocation or
integer-size failure falls back to the original serial path before any draws.
Workers-off builds retain the serial implementation.

`filSetThermalForces()` shares the native scaling formula between scalar and
batch paths. Translational/rotational mobility, immobile nodes, zero kT and the
Brownian switch retain their previous meanings. The end-of-run report includes
batch count, last thermal worker budget and allocated noise-buffer size.

## Measurements

Release MinGW/OpenMP build, 16 logical processors reported by the environment.
Two repeats, sequential, second order reversed; no concurrent simulation or
test job during these comparisons. Wall times exclude initialization and
scheduled dumps. The preserved pre-change executable is the baseline.

| Workload | Original banded | New isotropic | Time saved |
|---|---:|---:|---:|
| Original seeds, 0.5 simulated s / 5,000 steps | 15.780 s | 11.715 s | 25.8% |
| Common 1,251-segment geometry, 100 steps, 1 worker | 3.586 s | 2.443 s | 31.9% |
| Same geometry, 2 workers | 3.459 s | 2.695 s | 22.1% |
| Same geometry, 4 workers | 3.165 s | 2.791 s | 11.8% |

Startup uses the actual fixed-length, Brownian, overlap-growth model, with its
chemistry enabled. Both versions end with 32 filaments / 248 segments. Smaller
than the worker threshold, this workload measures preconditioning without a
thermal-worker speedup. Newton/GMRES counts are 15,634/70,575 for banded and
16,048/68,662 for isotropic: cheaper application matters more than iteration
count alone.

The common geometry is from t=1.5001 s, with 140 filaments and 1,251 segments.
Chemistry is frozen, initial lengths are normalized identically, and junction
rest orientations are reconstructed by the existing profiler. All initial
coordinate hashes match. This is a computational replay, not an exact restart.
Final contacts remain 16 in both modes. Isotropic requires 1,896 GMRES products
versus 2,208 with banded.

Thermal preparation alone, 1,024 filaments of 32 segments, 100 batches per
sample, three samples:

| Workers | Mean thermal time | Speedup over scalar |
|---|---:|---:|
| 1 | 1.067 s | 1.00x |
| 2 | 0.605 s | 1.76x |
| 4 | 0.406 s | 2.63x |
| 8 | 0.314 s | 3.40x |

These speedups apply to thermal preparation alone. It is a small part of the
coupled solve. For the 1,251-segment replay, the cheaper preconditioner made one
worker faster than two or four; more workers are not automatically faster.
Automatic selection retains the existing conservative node-based grain rule.

## Numerical checks and limits

- 18 native tests pass in the worker build, including an independent dense
  surrogate inverse, constrained analytic motion, 2D/3D contacts, force-clamp
  compatibility, lifecycle changes and worker reproducibility.
- All 18 tests also pass in the build with OpenMP workers disabled.
- Batch sizes 0 through 257, odd/even incoming Gaussian cache states, and the
  next RNG samples match scalar draws bit for bit. Mixed Brownian-off/zero-kT
  types, heterogeneous/zero mobility, growing buffers and cache reuse are tested.
- Selecting the original banded method reproduces the preserved executable's
  final binary state exactly in both startup and replay, across 1/2/4 workers.
  The new isotropic method also reproduces its own state exactly across workers.
- At unchanged residual tolerance 1e-6, maximum node-position differences between
  preconditioners are 0.0120 nm after startup and 0.000369 nm after the replay.
  Different preconditioners need not produce bitwise-identical trajectories.
- These are short benchmarks, not a complete 60-second production validation,
  larger-timestep validation, Brownian equilibrium study or Narval benchmark.
  The method does not guarantee convergence for every later network geometry.

Raw inputs, executable hashes, snapshots, timings, full-precision state checks,
and scripts are in `../profiling/brownian_optimizer_2026_11_10/`.

## Source map

| File | Change |
|---|---|
| `source/Smoldyn/smolfilamentprecond.c` | Axis-separated surrogate and specialized factors/solves within existing workspace |
| `source/Smoldyn/smolfilament.c` | New option parser and shared scalar/batch thermal scaling helper |
| `source/Smoldyn/smolfilamentparallel.c` | Ordered batch preparation and worker conversion/scatter |
| `source/Smoldyn/smolfilamentimplicit.c` | Prepare thermal noise through the shared worker helper once per interval |
| `source/Smoldyn/smolfilamentsteric.c/.h` | Explicit-path hook, reused buffer ownership, validation and reporting |
| `source/libSteve/random2.c/.h` | Thread-independent two-stage Gaussian batch API; original scalar API retained |
| `tests/test_filament_brownian.c` | Stream/cache/worker oracles and isolated thermal benchmark |
| `tests/test_filament_preconditioner.c` | Independent dense inverse oracle and new parser validation |
| `tests/test_filament_constraint.c`, `tests/test_force_clamp.c` | Alternative exercised with existing physical and compatibility checks |
