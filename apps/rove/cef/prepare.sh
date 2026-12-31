#!/usr/bin/env bash
# Gets the source of CEF and Chromium, adds the changes of Rove and writes the build files.
# Usage: apps/rove/cef/prepare.sh <empty folder with 100 GB free>
set -euo pipefail
dir="${1:?usage: apps/rove/cef/prepare.sh <folder>}"
here="$(cd "$(dirname "$0")" && pwd)"
branch=8127
commit=89004482e7003e635a6178275ac8c294c1512103

cd "$dir"
curl -fsSL --retry 3 -o automate-git.py "https://raw.githubusercontent.com/chromiumembedded/cef/$commit/tools/automate/automate-git.py"
python3 automate-git.py --download-dir="$dir" --branch="$branch" --checkout="$commit" \
  --no-chromium-history --with-pgo-profiles --x64-build --no-debug-build --no-build --no-distrib

cd chromium/src/cef
git apply "$here/cef.patch"
export PATH="$dir/depot_tools:$PATH" DEPOT_TOOLS_UPDATE=0 GN_OUT_CONFIGS=Release_GN_x64 CEF_INSTALL_SYSROOT=amd64
export GN_DEFINES='is_official_build=true use_sysroot=true symbol_level=0 proprietary_codecs=true ffmpeg_branding=Chrome use_siso=false
  use_gtk=false cef_use_gtk=false use_cups=false use_kerberos=false enable_remoting=false treat_warnings_as_errors=false'
python3 tools/gclient_hook.py
