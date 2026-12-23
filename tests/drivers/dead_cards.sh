#!/usr/bin/env bash
# Loads the AMD and NVIDIA modules with cards that do not work (dead_card.py).
# Each has to give up within a few seconds and say why. The modules come from
# scripts/build_drm_module.py and scripts/build_nvidia_module.sh.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failed=0
check() { # card, value of all registers, module, reason in the log
  python3 tests/drivers/dead_card.py --socket "$work/gpu" --card "$1" --value "$2" > "$work/card" 2>&1 &
  local card=$!
  while [ ! -S "$work/gpu" ] && kill -0 $card 2>/dev/null; do sleep .1; done
  python3 tests/drivers/module_boot.py --module "$3" --memory 4096 --shared-memory --timeout 25 --log "$work/log" \
    --device '{"driver":"vfio-user-pci","addr":"2.0","socket":{"type":"unix","path":"'"$work/gpu"'"}}' \
    --expect "$4[\\s\\S]*Module: started, result" > "$work/out" 2>&1
  local result=$?
  kill $card 2>/dev/null
  wait $card 2>/dev/null
  rm -f "$work/gpu"
  if [ $result = 0 ]; then echo "PASS $1 $2"; else
    echo "FAIL $1 $2"; tail -n 15 "$work/log"; failed=1
  fi
}
for card in 1002:73bf 1002:13c0; do
  check $card ffffffff build/amdgpu/amdgpu.mod "the card does not answer"
  check $card 0 build/amdgpu/amdgpu.mod "amdgpu_discovery_init failed"
done
for card in 10de:2684 10de:2b85; do
  check $card ffffffff build/nvidia/nvidia.mod "fallen off the bus"
  check $card 0 build/nvidia/nvidia.mod "is not supported"
done
exit $failed
