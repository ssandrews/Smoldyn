#!/bin/bash

set -ex

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Place to store wheels.
WHEELHOUSE=${1-$HOME/wheelhouse}
echo "Path to store wheels : $WHEELHOUSE"
rm -rf "$WHEELHOUSE" && mkdir -p "$WHEELHOUSE"

PYDIR310=/opt/python/cp310-cp310/

# Each wheel works with only the Python version it was built for, so build one for
# every supported version.
for PYVER in 310 311 312 313 314; do
	PYDIR=/opt/python/cp$PYVER-cp$PYVER/
	PYTHON=$PYDIR/bin/python
	if [ ! -x "$PYTHON" ]; then
		echo "Python $PYVER not found at $PYDIR"
		exit 1
	fi

	# CMake builds the compiled module in the source tree, so remove the one for the
	# previous Python version, which would otherwise go into this wheel too.
	rm -f "$SCRIPT_DIR"/../source/python/smoldyn/_smoldyn*

	# dependencies
	$PYTHON -m pip install auditwheel pytest setuptools
	rm -rf _build_wheel_linux
	mkdir _build_wheel_linux
	(
		cd _build_wheel_linux
		PYLIB=$(ls -d $PYDIR/lib/python3.*)
		PYINDIR=$(ls -d $PYDIR/include/python3.*)
		cmake ../../ \
			-DOPTION_PYTHON=ON \
			-DOPTION_EXAMPLES=ON \
			-DCMAKE_INSTALL_PREFIX=/usr \
			-DPython3_EXECUTABLE="$PYTHON" \
			-DPython3_INCLUDE_DIR="$PYINDIR" \
			-DPython3_LIBRARY="$PYLIB"
		make -j$(nproc)
		make wheel
		export PYTHONPATH="$(pwd)/py"
		$PYTHON -m smoldyn "$SCRIPT_DIR/../examples/S4_molecules/mollist.txt"

		$PYTHON -m auditwheel show *.whl
		$PYTHON -m auditwheel repair *.whl -w "$WHEELHOUSE"

		# install and test it
		$PYTHON -m pip install *.whl
		$PYTHON -c 'import smoldyn; print(dir(smoldyn))'
		$PYTHON -c 'import smoldyn; print(smoldyn.__version__ )'

		# remove it
		rm -rf *.whl
	)
done

PYTHON="${PYDIR310}/bin/python"
$PYTHON -m pip install twine

ls -lh $WHEELHOUSE/*.whl

# If successful, upload using twine.
if [ -n "$PYPI_PASSWORD" ]; then
	$PYTHON -m twine upload "$WHEELHOUSE/smoldyn*.whl" \
		--user __token__ \
		--password "$PYPI_PASSWORD" \
		--skip-existing
else
	echo "PYPI password is not set. Not uploading...."
fi
