# Implicit filament failure diagnostics

Add this top-level statement outside `start_filament_type`:

```text
filament_failure_file elastic_failure.txt
```

The file is appended to in the model directory when `implicit_network`
terminates on a mechanical attempt. Use a different name for each experiment
or parallel job. The default is disabled; `filament_failure_file off` also
disables it. Successful runs do not open or create the file.

With optional [junction-detachment recovery](FILAMENT_JUNCTION_RESCUE.md), a
snapshot may describe a failed attempt that was subsequently rescued. The separate
`.detachments.log` records ATTEMPT and COMMIT/ROLLBACK; consult it and the final
simulation status before treating a snapshot as terminal.

The output is a versioned text file. Each complete report begins with
`SMOLDYN_FILAMENT_FAILURE 1` and ends with
`END_SMOLDYN_FILAMENT_FAILURE`. It contains:

- `FAILURE`, `ATTEMPT`: time, actual mechanical timestep, tolerance, cause,
  and a ring of the last 32 mechanical attempts, including accepted bridge
  leaves and rejected attempts.
- `HOT`, `GMRES`, `STALLED`, `TRIAL`: worst nodes by squared residual,
  the final linear solve's *preconditioned* error estimate and target,
  failed linearizations, and the final line search's actual residuals.
  `GMRES_DIRECTION_RECHECK` independently applies the same numerical
  operator to the assembled correction (elastic cases). It checks whether
  the small internal GMRES estimate also holds for the combined direction.
- `FILAMENT`, `START`, `UP`: filament identifiers, end states, pending
  growth, outer step and failed leaf start geometry, and stored frame data.
- `VECTOR`, `LAST_TRIAL_VECTOR`: proposal, residual and correction in full
  solver precision. Translational components are grouped by node, followed
  by the scaled roll components in 3D.
- `STATE`, `NODE`, `SEGMENT`, `JUNCTION`, `CAPSULE`, `CLAMP`: rejected
  trial and Newton base, when valid. These include shared root mapping,
  forces, frozen thermal forces/torques, orientation, polar angle and signed
  azimuth error, trimmed capsule distances, normals and plate state.
  Capsule rows include all active contacts and nearby candidate contacts.
- `PROBE`, `SLOPE`: three independent residual evaluations along the failed
  correction, with maximum probe displacements of roughly
  10⁻⁴, 10⁻⁵ and 10⁻⁶ of a standard segment length. For
  `merit = 0.5 * dot(R,R)`, a **positive** measured slope means the
  correction increases the actual merit at that scale. The ideal Newton
  slope is `-dot(R,R)`. The relative defect compares the measured residual
  derivative with `-R` before preconditioning. On elastic runs the output
  splits the slope by force component; the remainder includes capsule forces
  and floating-point error. On fixed-length runs the derivative includes
  geometric projection and the force split is omitted.

The additional force probes run only when the attempt has already been
rejected and recovery is exhausted. They use the existing Brownian increment.
If reevaluating the base does not reproduce its residual, the report marks
that difference and skips the slope attribution. The normal run retains
bounded scalar history with the option enabled and writes no per-step files.
One report scales with network size; it is not a continuous trajectory or a
restart checkpoint. Keep the normal `printFilaments` output if you need the
history leading up to the captured interval. External process kills, timeouts,
and crashes outside the implicit solver cannot invoke this failure handler.

For a quick summary:

```powershell
Select-String -Path .\elastic_failure.txt -Pattern '^(FAILURE|HOT|GMRES|TRIAL|PROBE|SLOPE) '
python .\Smoldyn\tools\inspect_filament_failure.py .\elastic_failure.txt
```
