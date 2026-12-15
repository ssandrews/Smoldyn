# Exploratory branched-actin mechanics and simulation handoff

This branch adds optional finite-volume filament contacts and coupled network
mechanics for branched-actin growth/compression experiments. It retains native
Smoldyn topology, end-state and box ownership, and keeps physical/numerical
alternatives explicit for review by Matt Akamatsu and Steve Andrews.

The proposed destination is **MatsulabUW/Smoldyn**, as an exploratory reference.
The intent is to preserve tested ideas and implementation details for selective
adoption. No PR to `ssandrews/Smoldyn` is proposed.

## Start here

- [Branch versus current upstream](https://github.com/jsun76/Smoldyn_project_Junjie/blob/junjie/filament-sterics/BRANCH_VS_UPSTREAM.md): feature inventory,
  keywords, files, tests, upstream overlaps and recommendations.
- [Implementation/review guide](https://github.com/jsun76/Smoldyn_project_Junjie/blob/junjie/filament-sterics/PR_REVIEW_GUIDE.md): ownership, timestep flow,
  shared boxes, network solve, workers, model choices and scientific limits.
- [November integration report](https://github.com/jsun76/Smoldyn_project_Junjie/blob/junjie/filament-sterics/UPSTREAM_INTEGRATION_2026-11-10.md): native
  compatibility decisions at the upstream revision actually merged.

## Main extensions

- Capsule soft repulsion and cached candidate pairs using native box storage.
- Shared-node nonlinear `implicit_network` integration, optional local banded
  preconditioners, cached force products and inextensibility.
- Optional workers and deterministic thermal preparation.
- Bounded nonlinear recovery, Brownian bridging, failure-state diagnostics,
  and a separate default-off residual-triggered junction-release intervention.
- Explicit overlap/mechanochemical growth alternatives and an ideal force
  clamp attached to native rectangular panels.
- Optional phase profiling, regression fixtures and terminal progress.

## Upstream attribution and review base

The implementation snapshot is `e321796`; its last merged upstream is
`3e754d5`. Upstream master was verified at `7895fe1` on 15 December 2026,
38 commits later. Upstream already supplies filament contacts, surface
mobility, native implicit integration and force-sensitive barbed growth.
Its newer thermal-kick subdivision and direct band solve overlap several
motivations for our solver work. The comparison document separates these
contributions and does not claim our branch contains those latest commits.

The lab fork's master was verified at `3fb789f`; a PR against that base also
contains inherited upstream changes. Review the pinned comparisons in
BRANCH_VS_UPSTREAM.md and discuss syncing the fork before merge decisions.

## Validation and limitations

The existing Windows Release/OpenMP build passed **19/19 CTest cases** during
handoff preparation; [log](https://github.com/jsun76/Smoldyn_project_Junjie/blob/junjie/filament-sterics/docs/handoff/ctest-local.txt). This is a rerun of
installed test binaries, not a clean-checkout build or a current-upstream
benchmark. Two CMake-referenced test files and four technical notes were
untracked at review start and must accompany the handoff commit, as listed in
PR_REVIEW_GUIDE.md.

Soft overlap forces permit penetration; prescribed overlap elongation has no
chemical-work/stall law; fixed-length and junction regularization change the
model; residual-triggered detachment is numerical debranching, not a calibrated
biochemical off-rate. Production failures, incomplete trajectories and the
approximate first post-reboot continuation remain part of the evidence.
Passing numerical tests does not establish reproduction of Bieling (2016).

## Scope

Experiment data, notebooks/analysis, movies and the standalone full-checkpoint
runner are separate handoff assets. This engine PR does not automatically
include the surrounding project or certify a completed Drive upload.

Before publishing, use this text as the PR body and update validation/base
details if another build, merge or code change occurs. The full branch links
resolve after the corresponding documentation commit is pushed.
