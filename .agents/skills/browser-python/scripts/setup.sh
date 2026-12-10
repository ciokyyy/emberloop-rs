#!/usr/bin/env bash
# Install the pinned pyagentbrowser once into the shared data root and print the path for sys.path.
set -euo pipefail
home="${EMBERLOOP_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/emberloop-rs}"
dir="$home/python/pyagentbrowser"
if [ ! -d "$dir/agentbrowser" ]; then
  python3 -m pip install --quiet --root-user-action=ignore --target "$dir" pyagentbrowser==0.43.0.2 >&2
fi
echo "$dir"
