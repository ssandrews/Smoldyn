#!/bin/bash

set -e
set -x

brew install libtiff || echo "Failed to install libtiff"
brew install cmake || echo "Failed to install cmake"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

#export PATH=/usr/local/bin:$PATH

WHEELHOUSE=$HOME/wheelhouse
rm -rf $WHEELHOUSE && mkdir -p $WHEELHOUSE

# Always prefer brew version.
PYTHON=$(which python)

if [ ! -f $PYTHON ]; then
	echo "Not found $PYTHON"
	exit 1
fi

$PYTHON -m pip install pip setuptools --upgrade
$PYTHON -m pip install wheel --upgrade
$PYTHON -m pip install numpy --upgrade
$PYTHON -m pip install delocate --upgrade
$PYTHON -m pip install twine --upgrade
$PYTHON -m pip install pytest --upgrade
$PYTHON -m pip install matplotlib --upgrade --pre
$PYTHON -m pip install flaky --upgrade
$PYTHON -m pip install uv --upgrade

# The compiled module is built only for this computer's architecture, but some
# Pythons (such as the universal2 builds that setup-python installs) would tag the
# wheel for both arm64 and x86_64, which delocate-wheel rejects. So name the
# architecture explicitly. delocate-wheel then sets the macOS version in the tag
# from the binaries in the wheel.
ARCH=$(uname -m)
export _PYTHON_HOST_PLATFORM="macosx-11.0-$ARCH"
export ARCHFLAGS="-arch $ARCH"
PLATFORM=$_PYTHON_HOST_PLATFORM

(
	mkdir -p _build_wheel && cd _build_wheel
	echo "Building wheel for $PLATFORM"
	ls -ltr
	cmake ../.. \
		-DOPTION_PYTHON=ON \
		-DOPTION_EXAMPLES=ON \
		-DPython3_EXECUTABLE=$PYTHON
	make -j4
	make wheel
	ctest --output-on-failure
	delocate-wheel -w $WHEELHOUSE -v *.whl
	ls -lth $WHEELHOUSE/smoldyn*.whl

	## NOTE: I am contantly getting  the following error in venv.
	## $ python -c 'import smoldyn; print(smoldyn.__version__ )'
	## Fatal Python error: PyMUTEX_LOCK(gil->mutex) failed

	## create a virtualenv and test this.
	##VENV=$(pwd)/venv
	##rm -rf $VENV
	(
		# $PYTHON -m venv $VENV
		# source $VENV/bin/activate
		# which python
		# now use venv pyhton.
		$PYTHON --version

		# Use the latest wheel. There could be more than one whl files in WHEELHOUSE
		WHEELFILE=$(ls -t "$WHEELHOUSE"/smoldyn*.whl | head -n 1)
		if [ -f "${WHEELFILE}" ]; then
			$PYTHON -m pip install "$WHEELFILE"
			$PYTHON -c 'import smoldyn; print(smoldyn.__version__ )'
			$PYTHON -m pip uninstall -y smoldyn
		else
			echo "Strage! No wheel is found."
		fi
	)

)

if [ -n "$PYPI_PASSWORD" ]; then
	echo "Did you test the wheels?"
	$PYTHON -m twine upload \
		-u __token__ -p $PYPI_PASSWORD \
		--skip-existing \
		$WHEELHOUSE/smoldyn*.whl
fi
