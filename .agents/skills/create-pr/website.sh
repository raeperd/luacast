#!/bin/sh
# Usage: website.sh <out-dir>
# Writes <out-dir>/before.png, the production site that main deploys to, and <out-dir>/after.png,
# this checkout's build. Both are full pages, 1280 px wide.
set -eu
out=$(mkdir -p "$1" && cd "$1" && pwd)
cd "$(dirname "$0")/../../../website"
shot() {
  pnpm dlx playwright@1.65.2 screenshot --full-page --viewport-size=1280,800 "$1" "$2"
}
shot https://www.1search.app/ "$out/before.png"
pnpm build
python3 -m http.server 4399 --directory dist 2>/dev/null &
trap "kill $!" EXIT
until curl -s -o /dev/null http://localhost:4399/; do sleep 0.2; done
shot http://localhost:4399/ "$out/after.png"
