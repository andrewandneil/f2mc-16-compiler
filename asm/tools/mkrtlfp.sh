#!/bin/sh
# Regenerates asm/lib/rtlfpc.asm from asm/lib/rtlfpc.c with our fcc907.
set -e
R=$(cd "$(dirname "$0")/../.." && pwd)
cd "$R/asm/lib"
"$R/target/release/fcc907" -cpu MB90F549G -model MEDIUM -O 1 -S rtlfpc.c -o rtlfpc.asm
