#!/bin/sh
# Builds golden/var/NAME/*.asm: the corpus compiled by the original under
# other option sets (one Wine session; only the Softune prefix's
# wineserver is stopped at the end).
#   tools/variants.sh [NAME...]      (default: every configuration below)
cd "$(dirname "$0")/.."
ROOT=$(pwd)
CONFIGS="
O0|-O 0
O1|-O 1
O3|-O 3
O4|-O 4
KSPEED|-K SPEED
KSIZE|-K SIZE
KEOPT|-K EOPT
KNOALIAS|-K NOALIAS
KNOUNROLL|-K NOUNROLL
KADDSP|-K ADDSP
KA2|-K A2
KFCONST|-K FCONST
KSCHAR|-K SCHAR
KSBIT|-K SBIT
KLIB|-K LIB
KNOVOLATILE|-K NOVOLATILE
small|-model SMALL
compact|-model COMPACT
large|-model LARGE
ramconst|-ramconst
xauto|-xauto 30
Jc|-J c
ilm|-ilm 3
regbank|-regbank 2
INFsrc|-INF SRCIN
INFline|-INF LINENO
ssb|-ssb
except|-except
cpu16|-cpu MB90704
cpu16F|-cpu MB90214
cpu16H|-cpu MB90705H
cpu16L|-cpu @16L
nog|-nog
"
L16=$(awk -F, '$2=="FMC16L"{print $1; exit}' "$HOME/opt/softune907/v30l10/lib/907/907.CSV")
echo "$CONFIGS" | while IFS='|' read name flags; do
  [ -n "$name" ] || continue
  if [ $# -gt 0 ]; then echo " $* " | grep -q " $name " || continue; fi
  flags=$(echo "$flags" | sed "s/@16L/$L16/")
  g="-g"; [ "$name" = nog ] && { g=""; flags=""; }
  cpu="-cpu MB90F549G"; case "$flags" in *-cpu*) cpu="";; esac
  d=golden/var/$name; rm -rf $d; mkdir -p $d
  echo "$cpu -model MEDIUM $g $flags" > $d/FLAGS
  for c in golden/work/*.c; do
    b=$(basename "$c" .c)
    (cd golden/work && "$ROOT/tools/softune.sh" fcc907s.exe $cpu -model MEDIUM $g $flags -s CONST=NCONST_$b -I include -S "$b.c" -o "../var/$name/$b.asm") >> $d/log.txt 2>&1 </dev/null
  done
  echo "$name: $(ls $d/*.asm 2>/dev/null | wc -l) files"
done
WINEPREFIX="$HOME/opt/softune907/prefix" wineserver -k
