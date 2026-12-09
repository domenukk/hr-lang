#!/bin/sh
set -eu
exec python3 -B "$(dirname "$0")/test_megadrive_roms.py" "$@"
