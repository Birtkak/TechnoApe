# Sourced by playtest.sh and deploy.sh: a build has DLSS (crates/client/src/dlss.rs) where its three SDKs are in ~/Tools,
# and none elsewhere. What to put there: docs/playing.md. `cargo ... "${DLSS[@]}"`, then `dlss_beside <the exe's folder>`.
DLSS=()
if [[ -d ~/Tools/dlss-sdk/lib && -d ~/Tools/vulkan-sdk/Include && -f ~/Tools/llvm/bin/libclang.dll ]]; then
  export DLSS_SDK="$(cygpath -m ~/Tools/dlss-sdk)" VULKAN_SDK="$(cygpath -m ~/Tools/vulkan-sdk)" LIBCLANG_PATH="$(cygpath -m ~/Tools/llvm/bin)"
  DLSS=(--features client/dlss)
fi

# NVIDIA's library beside the exe, with its licence and the notices its programming guide (9.5, 9.6) wants shipped.
dlss_beside() {
  [[ ${#DLSS[@]} -gt 0 ]] || return 0
  cp "$DLSS_SDK/lib/Windows_x86_64/rel/nvngx_dlss.dll" "$1/"
  { cat "$DLSS_SDK/LICENSE.txt"; echo; pdftotext -enc UTF-8 -layout "$DLSS_SDK/doc/DLSS_Programming_Guide_Release.pdf" - | awk '/^ *9\.5 Notices *$/ { on = 1 } /^ *9\.7 Linux/ { on = 0 } on'; } >"$1/NVIDIA-DLSS-LICENSE.txt"
  grep -q "9.6.8 Vulkan-Headers" "$1/NVIDIA-DLSS-LICENSE.txt" || { echo "NVIDIA's notices were not found in its guide" >&2; return 1; }
}
