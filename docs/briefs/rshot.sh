#!/bin/bash
# rshot.sh name args...: one picture of the realism branch (or of $KV) on software Vulkan
timeout 550 xvfb-run -a -s "-screen 0 1600x900x24" ${KV:-/home/user/wt/real/target/debug/kepler-view} --frames ${FRAMES:-14} --speed 0 --shot /tmp/claude-0/s/423989444645/scratchpad/$1.png "${@:2}" 2>&1 | grep -E "ERROR|panic|WARN.*(asset|image|shader)" | cut -c1-400
true
