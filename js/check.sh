#!/bin/sh
# deno check of the package and its tests, which need no build.
set -eu
cd "$(dirname "$0")"
deno check
