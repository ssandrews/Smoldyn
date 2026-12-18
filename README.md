[![Test status](https://github.com/ssandrews/Smoldyn/actions/workflows/linux.yml/badge.svg)](https://github.com/ssandrews/Smoldyn/actions/workflows/linux.yml)
[![Linux build status](https://github.com/ssandrews/Smoldyn/actions/workflows/wheels_linux.yml/badge.svg)](https://github.com/ssandrews/Smoldyn/actions/workflows/wheels_linux.yml)
[![OS X build status](https://github.com/ssandrews/Smoldyn/actions/workflows/osx.yml/badge.svg)](https://github.com/ssandrews/Smoldyn/actions/workflows/osx.yml)
[![Windows build status](https://github.com/ssandrews/Smoldyn/actions/workflows/windows.yml/badge.svg)](https://github.com/ssandrews/Smoldyn/actions/workflows/windows.yml)
[![PyPI version](https://badge.fury.io/py/smoldyn.svg)](https://badge.fury.io/py/smoldyn)
[![BioSimulators](https://img.shields.io/badge/BioSimulators-registered-brightgreen)](https://biosimulators.org/simulators/smoldyn)
[![runBioSimulations](https://img.shields.io/badge/runBioSimulations-simulate-brightgreen)](https://run.biosimulations.org/run)
[![Documentation status](https://readthedocs.org/projects/smoldyn/badge/?version=latest)](https://smoldyn.readthedocs.io/en/latest/?badge=latest)

# Smoldyn

Smoldyn is a particle-based biochemical simulator for modeling molecular
diffusion, surface interactions, and chemical reactions.

More information about Smoldyn is available at http://www.smoldyn.org. 
Please visit this website to learn about Smoldyn, download the latest
release, etc.

## Installing Smoldyn
The Smoldyn Python package can be installed by executing the following command.
```sh
python3 -m pip install smoldyn
```

You can also use the Python package to run models written in txt file.

```sh
python -m smoldyn model.txt
```

Compiled binaries for Mac OS and Windows are also available at
http://www.smoldyn.org/download.html.

## Executing Smoldyn simulations online
Smoldyn simulations can be executed online through
[runBioSimulations](https://run.biosimulations.org/run). This requires
Smoldyn simulations to be driven by a [SED-ML file](https://sed-ml.org) 
and packaged into a [COMBINE archive](http://combinearchive.org/).
runBioSimulations provides tools for created SED-ML files and COMBINE
archives.

## Using Smoldyn with SED-ML and COMBINE archives
Smoldyn provides a BioSimulators-compliant interface for executing Smoldyn
simulations through SED-ML and COMBINE archives. More information about
using Smoldyn with SED-ML and COMBINE archives is available
[here](Using-Smoldyn-with-SED-ML-COMBINE-BioSimulators.md).

## Documentation about simulation algorithms
Information about the simulation algorithms employed by Smoldyn
is available at [BioSimulators](https://biosimulators.org/simulators/smoldyn).

### Filament excluded volume

This branch supports optional capsule contact forces for filament segments.
See [configuration and implementation details](FILAMENT_STERICS.md) and
[numerical checks and timing measurements](FILAMENT_STERICS_VALIDATION.md).
An example is in `examples/S13_filaments/sterics/capsule_contact.txt`.

## Smoldyn source code
This is the official source code repository for Smoldyn. (Formerly this
repository was called `Smoldyn-official`.) This repository is run by 
Smoldyn's main author, Steve Andrews. The purpose of this repository is
enable developers to collaborate on the code for Smoldyn.

## Contributing to Smoldyn
New contributions to the code are welcome. To maximize the impact of
contributions to Smoldyn, please contact the main author to discuss
potential additions. Steve can be reached at steven.s.andrews@gmail.com.

For this exploratory branch's optional filament extensions and current upstream compatibility, see [the integration report](UPSTREAM_INTEGRATION_2026-11-10.md).

### Exploratory filament handoff

Start with [branch versus current upstream](BRANCH_VS_UPSTREAM.md) for the
capability inventory, exact comparison commits and upstream overlaps. The
[review guide](PR_REVIEW_GUIDE.md) explains code ownership, timestep flow,
validation and model limitations. [PR_DESCRIPTION.md](PR_DESCRIPTION.md) is a
draft body for review inside the MatsulabUW fork. These documents distinguish
the exploratory engine changes from separately archived experiment data and
standalone restart tools.
