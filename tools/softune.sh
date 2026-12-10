#!/bin/sh
# Runs an original Softune tool under Wine (reference oracle only).
#   tools/softune.sh FCC907S.EXE ARGS...
: "${SOFTUNE:=$HOME/opt/softune907}"
: "${SOFTUNE_TOOL:=$SOFTUNE/v30l10}"
export WINEPREFIX="$SOFTUNE/prefix" WINEDEBUG=-all
export FETOOL="Z:$(echo "$SOFTUNE_TOOL" | tr / '\\')"
want=$1; shift
tool=$(ls "$SOFTUNE_TOOL/BIN" | grep -i -x -F "$want" | head -1)
[ -n "$tool" ] || { echo "softune.sh: $want not in $SOFTUNE_TOOL/BIN" >&2; exit 2; }
exec wine "$SOFTUNE_TOOL/BIN/$tool" "$@"
