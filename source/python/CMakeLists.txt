# python binding.

# find_package(Python3 REQUIRED COMPONENTS Interpreter Development.Module Development.Embed VERSION 3.8.15...3.12)

# recompile libsmoldyn for PYTHON.
add_library(_pysmoldyn STATIC ${SRC_FILES}
    $<TARGET_OBJECTS:Steve>
    $<TARGET_OBJECTS:nsv>)

# Enables PYTHON_CALLBACK extention.
target_compile_options(_pysmoldyn PRIVATE -DENABLE_PYTHON_CALLBACK)
# COMPILE_AS_PY_MODULE changes the behaviour of libSteve at a few places
# especially where scanf is used for user input.
target_compile_options(_pysmoldyn PRIVATE -DCOMPILE_AS_PY_MODULE)


target_include_directories(_pysmoldyn PRIVATE ${Python3_INCLUDE_DIRS} ${PYBIND11_SOURCE_DIR}/include)

# This is suggested by pybind11: reduces binary size and disables some warnings.
set_target_properties(_pysmoldyn PROPERTIES POSITION_INDEPENDENT_CODE ON)
target_link_libraries(_pysmoldyn PRIVATE ${DEP_LIBS})
target_link_libraries(_pysmoldyn PUBLIC ${PYTHON_LIBRARIES})

# A custom target to install dependencies. Useful on various CI
add_custom_target(install_deps
    COMMAND ${Python3_EXECUTABLE} -m pip install wheel numpy setuptools --user
    COMMENT "Installing Python modules for testing"
    WORKING_DIRECTORY ${CMAKE_BINARY_DIR}
    VERBATIM)

# FIXME: If it comes in your way, comment it out.
# FIXME: FOllowing runs on github actions and other CI (for Windows only).
# Its very hard to locate correct version of Python on every cloud based CI.
# So I let cmake install the dependencies at build time.
if(WINDOWS_BUILD)
    add_custom_command(TARGET _pysmoldyn PRE_BUILD
        COMMAND ${Python3_EXECUTABLE} -m pip install wheel numpy setuptools --user
        COMMENT "Installing build dependencies on Windows"
        WORKING_DIRECTORY ${CMAKE_BINARY_DIR}
        VERBATIM)
endif()

pybind11_add_module(_smoldyn MODULE
    CallbackFunc.cpp
    Command.cpp
    Simulation.cpp
    module.cpp)

target_compile_options(_smoldyn PRIVATE
    -DSMOLDYN_VERSION=${SMOLDYN_VERSION}
    -DENABLE_PYTHON_CALLBACK
    # https://pybind11.readthedocs.io/en/stable/faq.html#someclass-declared-with-greater-visibility-than-the-type-of-its-field-someclass-member-wattributes
    -fvisibility=hidden)

target_include_directories(_smoldyn PRIVATE
    ${PYTHON_INCLUDE_DIRS}
    ${CMAKE_SOURCE_DIR}/source/external/pybind11/include)

# If generator pattern is not used here, cmake produces module in Release/Debug folders
# which will break the wheels.
set_target_properties(_smoldyn PROPERTIES
    LIBRARY_OUTPUT_DIRECTORY $<1:${CMAKE_CURRENT_SOURCE_DIR}/smoldyn/>)

# ../examples/CMakeLists.txt file.
set(PY_SMOLDYN_OUTDIR ${CMAKE_BINARY_DIR}/py)
file(MAKE_DIRECTORY ${PY_SMOLDYN_OUTDIR})

add_custom_target(copy_python_tree ALL
    DEPENDS _smoldyn
    COMMAND ${CMAKE_COMMAND} -E copy_directory
        ${CMAKE_SOURCE_DIR}/source/python/smoldyn ${PY_SMOLDYN_OUTDIR}/smoldyn
    COMMENT "Copying python source tree to binary directory"
    VERBATIM)

target_link_libraries(_smoldyn PRIVATE _pysmoldyn)

# copy pyproject.toml.in to pyproject.toml, and setup.py, which makes the wheel's
# tag name the Python version and platform
configure_file(${CMAKE_CURRENT_SOURCE_DIR}/pyproject.toml.in
    ${PY_SMOLDYN_OUTDIR}/pyproject.toml)
configure_file(${CMAKE_CURRENT_SOURCE_DIR}/setup.py
    ${PY_SMOLDYN_OUTDIR}/setup.py COPYONLY)

add_custom_target(wheel ALL
    DEPENDS _smoldyn
    COMMAND ${Python3_EXECUTABLE} -m pip wheel . -w ${CMAKE_BINARY_DIR}
    WORKING_DIRECTORY ${PY_SMOLDYN_OUTDIR}
    COMMENT "Generating wheel in ${CMAKE_BINARY_DIR} with ARCHFLAGS='${ARCHFLAGS}'"
    VERBATIM)

# This target is used by install script (useful in packaging).
add_custom_target(pyinstall
    COMMAND ${Python3_EXECUTABLE} -m pip install --prefix ${CMAKE_INSTALL_PREFIX}
    WORKING_DIRECTORY ${PY_SMOLDYN_OUTDIR}
    COMMENT "RUNNING: pip install --prefix ${CMAKE_INSTALL_PREFIX}"
    VERBATIM)

add_custom_target(pyinstall_venv
    DEPENDS _smoldyn
    COMMAND ${Python3_EXECUTABLE} -m pip install
    WORKING_DIRECTORY ${PY_SMOLDYN_OUTDIR}
    COMMENT "RUNNING: python3 -m pip install"
    VERBATIM)

add_custom_target(pyuninstall
    COMMAND ${Python3_EXECUTABLE} -m pip uninstall smoldyn
    COMMENT "RUNNING: `pip uninstall smoldyn`"
    VERBATIM)

add_custom_target(pydevel
    DEPENDS _smoldyn
    COMMAND ${Python3_EXECUTABLE} -m pip install -e
    WORKING_DIRECTORY ${PY_SMOLDYN_OUTDIR}
    COMMENT "RUNNING: python3 -m pip install -e"
    VERBATIM)

# Run static type checking using mypy and flake8.
# Uses uv to install and run tools
add_custom_target(lint
    COMMAND uvx flake8 ${CMAKE_SOURCE_DIR}/source/python/smoldyn/biosimulators/ --ignore=E501,W503,E203
    COMMAND uvx mypy --strict ${CMAKE_SOURCE_DIR}/source/python/smoldyn/*.py
    WORKING_DIRECTORY ${CMAKE_BINARY_DIR})

# Run static type checking using mypy and flake8.
# Uses uv to install and run tools
add_custom_target(fmt
    COMMAND uvx ruff format ${CMAKE_SOURCE_DIR}/source/python
    WORKING_DIRECTORY ${CMAKE_BINARY_DIR})

# Auto-fix Python formatting and auto-fixable lint issues across the wrapper
# and tests. Runs ruff via uv (no global install needed). --exit-zero on the
# check pass so remaining (non-auto-fixable) issues don't fail the target —
# the goal is to apply every fix ruff can, not to gate on a clean codebase.
add_custom_target(fix
    COMMAND uvx ruff format
        ${CMAKE_SOURCE_DIR}/source/python
        ${CMAKE_SOURCE_DIR}/tests
    COMMAND uvx ruff check --fix --exit-zero
        ${CMAKE_SOURCE_DIR}/source/python
        ${CMAKE_SOURCE_DIR}/tests
    WORKING_DIRECTORY ${CMAKE_BINARY_DIR})

#
# Install target
#
configure_file(${CMAKE_CURRENT_SOURCE_DIR}/../../scripts/install_wheel.py.in
    ${CMAKE_BINARY_DIR}/install_wheel.py)

install(CODE "execute_process(
    COMMAND ${Python3_EXECUTABLE} install_wheel.py
    WORKING_DIRECTORY ${CMAKE_BINARY_DIR}
    )")

###  python tests ###
enable_testing()

# NOTE: We do not use pytest because pytest doesn't handle global variables very
# well.
file(GLOB TEST_SCRIPTS "${CMAKE_SOURCE_DIR}/tests/test_*.py")
list(LENGTH TEST_SCRIPTS TOTAL_TESTS)
message(STATUS "[TEST] Found ${TOTAL_TESTS} test scripts")

foreach(_pyscript ${TEST_SCRIPTS})
    # message(STATUS " [TEST] Adding test ${_pyscript}")
    get_filename_component(_test_name ${_pyscript} NAME_WE)
    get_filename_component(_test_dir ${_pyscript} DIRECTORY)
    add_test(NAME ${_test_name} COMMAND
        ${Python3_EXECUTABLE} ${_pyscript}
        WORKING_DIRECTORY ${_test_dir})
    set_tests_properties(${_test_name} PROPERTIES
        ENVIRONMENT "PYTHONPATH=${PY_SMOLDYN_OUTDIR};SMOLDYN_NO_PROMPT=1")
endforeach()
