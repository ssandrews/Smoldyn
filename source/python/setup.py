"""Marks the smoldyn wheel as a binary distribution.

All the package information is in pyproject.toml. This file exists only because
setuptools can't be told in pyproject.toml that a package contains a prebuilt
compiled module (_smoldyn, built by CMake and included as package data). Without
it, wheels get the tag py3-none-any, which claims they work with any Python on
any computer, so pip installs them where the compiled module can't load. With
it, wheels get tags like cp312-cp312-win_amd64.
"""

from setuptools import setup
from setuptools.dist import Distribution


class BinaryDistribution(Distribution):
    def has_ext_modules(self):
        return True


setup(distclass=BinaryDistribution)
