#!/bin/sh
# Compiles every decomp source with the original V30L10 fcc907s and keeps
# the .asm (and preprocessed .i) in golden/ as the byte-for-byte reference.
set -e
cd "$(dirname "$0")/.."
: "${DECOMP:?set DECOMP to the C source tree (DECOMP/src/include, DECOMP/src/*/*.c)}"
: "${CFLAGS:=-g}"
rm -rf golden && mkdir -p golden/work
cp -r "$DECOMP/src/include" golden/work/include
for f in "$DECOMP"/src/*/*.c; do
  c=$(basename "$f"); b=${c%.c}
  cp "$f" golden/work/
  (cd golden/work &&
   ../../tools/softune.sh fcc907s.exe -cpu MB90F549G -model MEDIUM $CFLAGS -s CONST=NCONST_$b -I include -S "$c" &&
   ../../tools/softune.sh fcc907s.exe -cpu MB90F549G -model MEDIUM $CFLAGS -I include -P "$c") || echo "FAILED $c"
done
