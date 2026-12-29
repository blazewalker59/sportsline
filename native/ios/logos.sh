#!/bin/sh
# Puts the NFL's, NBA's, MLB's and NHL's logos where the live card's extension is built from (ios/Card/Logos.xcassets).
# They're the leagues' marks, so they aren't kept in this public repo: ios/logos.sha256 says which pictures a build has.
#   ios/logos.sh          fetch what's missing, and check them all
#   ios/logos.sh --pin    fetch them again and write down what they are now
set -eu
cd "$(dirname "$0")"
out=Card/Logos.xcassets
teams="
nfl ari atl bal buf car chi cin cle dal den det gb hou ind jax kc lv lac lar mia min ne no nyg nyj phi pit sf sea tb ten wsh
nba atl bos bkn cha chi cle dal den det gs hou ind lac lal mem mia mil min no ny okc orl phi phx por sac sa tor utah wsh
mlb ari ath atl bal bos chc chw cin cle col det hou kc laa lad mia mil min nym nyy phi pit sd sf sea stl tb tex tor wsh
nhl ana bos buf cgy car chi col cbj dal det edm fla la min mtl nsh nj nyi nyr ott phi pit sj sea stl tb tor utah van vgk wsh wpg"
if [ "${1:-}" = --pin ]; then rm -rf "$out"; fi
info='"info" : { "author" : "xcode", "version" : 1 }'
echo "$teams" | while read -r league all; do
  [ -n "$league" ] || continue
  mkdir -p "$out/$league"
  echo "{ $info }" > "$out/Contents.json"
  echo "{ $info, \"properties\" : { \"provides-namespace\" : true } }" > "$out/$league/Contents.json"
  for t in $all; do
    d="$out/$league/$t.imageset"
    mkdir -p "$d"
    echo "{ \"images\" : [ { \"filename\" : \"light.png\", \"idiom\" : \"universal\", \"scale\" : \"3x\" }, { \"appearances\" : [ { \"appearance\" : \"luminosity\", \"value\" : \"dark\" } ], \"filename\" : \"dark.png\", \"idiom\" : \"universal\", \"scale\" : \"3x\" } ], $info }" > "$d/Contents.json"
    for of in light:500 dark:500-dark; do
      f="$d/${of%%:*}.png"
      [ -s "$f" ] || curl -sf --retry 3 -o "$f" "https://a.espncdn.com/combiner/i?img=/i/teamlogos/$league/${of#*:}/$t.png&w=120&h=120" || { rm -f "$f"; echo "logos.sh: no $f" >&2; exit 1; }
    done
  done
done
[ "${1:-}" = --pin ] && find "$out" -name '*.png' | sort | xargs shasum -a 256 > logos.sha256
shasum -a 256 -c logos.sha256 --status || { echo "logos.sh: a logo isn't the one in logos.sha256; look at it, then --pin" >&2; exit 1; }
