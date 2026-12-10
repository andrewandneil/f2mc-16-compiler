#!/bin/sh
# Compile a C snippet (file or stdin) with the original compiler and print
# the code with debug directives removed.
#   echo 'int x; void f(void){x=1;}' | tools/probe.sh [extra fcc options]
d=$(mktemp -d /tmp/claude-1000/s/073742451766/scratchpad/probe.XXXX)
cat > $d/p.c
here=$(cd "$(dirname "$0")" && pwd)
( cd $d && "$here/softune.sh" fcc907s.exe -cpu MB90F549G -model MEDIUM -g "$@" -S p.c >$d/log 2>&1 )
grep -v '^\s*\._' $d/p.asm 2>/dev/null || cat $d/log
[ -n "$KEEP" ] && echo "$d" || rm -rf $d
