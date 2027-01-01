#!/bin/bash
set -euo pipefail
tmp=$(mktemp -d "$PWD/target/update.XXXXXXXX")
id="test.alloc-tilt.$(uuidgen)"
clang -fobjc-arc -F"$SPARKLE_DIR" -framework Cocoa -framework Sparkle \
    -Wl,-rpath,@executable_path/../Frameworks tests/update.m -o "$tmp/test"
node -e '
const fs = require("node:fs");
require("node:http").createServer((req,res)=>{

  if (!["/appcast.xml","/update.zip"].includes(req.url)) return res.writeHead(404).end();
  res.end(fs.readFileSync(process.argv[1]+req.url));
}).listen(0,"127.0.0.1",function(){fs.writeFileSync(process.argv[1]+"/port",String(this.address().port))})' "$tmp" &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
for i in {1..50}; do [[ ! -f "$tmp/port" ]] || break; sleep 0.1; done
base="http://127.0.0.1:$(cat "$tmp/port")"
read -r SPARKLE_PUBLIC_KEY SPARKLE_PRIVATE_KEY < <(node -e '
const key=require("node:crypto").generateKeyPairSync("ed25519").privateKey.export({format:"jwk"});
console.log(...[key.x,key.d].map(v=>Buffer.from(v,"base64url").toString("base64")))')
export SPARKLE_PUBLIC_KEY
mkdir "$tmp"/{old,new}
for v in old new; do
    version=1.0.0
    if [[ $v == new ]]; then version=1.1.0; fi
    script/release/bundle.sh "$tmp/$v/Test.app" "$tmp/test" "$version" "$id" "$base/appcast.xml"
done
ditto -c -k --keepParent "$tmp/new/Test.app" "$tmp/update.zip"
SPARKLE_PRIVATE_KEY="$SPARKLE_PRIVATE_KEY" script/release/sign.sh "$tmp/update.zip" 1.1.0 "$id" "$base/update.zip"
verify() {
    printf '%s\n' "$SPARKLE_PRIVATE_KEY" | "$SPARKLE_DIR/bin/sign_update" --ed-key-file - --verify "$@"
}
cp "$tmp/update.zip" "$tmp/bad.zip"
printf x | dd of="$tmp/bad.zip" conv=notrunc bs=1 count=1 2>/dev/null
sig=$(sed -n 's/.*sparkle:edSignature="\([^"]*\)".*/\1/p' "$tmp/appcast.xml")
if verify "$tmp/bad.zip" "$sig"; then exit 1; fi
sed 's/1\.1\.0/9.9.9/g' "$tmp/appcast.xml" > "$tmp/bad.xml"
if verify "$tmp/bad.xml"; then exit 1; fi
echo "Rejected modified archive and feed"
if [[ ${1:-} == --launch ]]; then
    host="$tmp/old/Test.app/Contents/MacOS/alloc-tilt"
    FIXTURE=draft "$host"
    FIXTURE=later "$host"
    mv "$tmp/update.zip" "$tmp/good.zip"
    mv "$tmp/bad.zip" "$tmp/update.zip"
    FIXTURE=corrupt "$host"
    test ! -f "$tmp/old/relaunched"
    test "$(plutil -extract CFBundleVersion raw "$tmp/old/Test.app/Contents/Info.plist")" = 1.0.0
    codesign --verify --deep --strict "$tmp/old/Test.app"
    mv "$tmp/good.zip" "$tmp/update.zip"
    "$host"
    for i in {1..100}; do [[ ! -f "$tmp/old/relaunched" ]] || break; sleep 0.1; done
    test -f "$tmp/old/relaunched"
    codesign --verify --deep --strict "$tmp/old/Test.app"
    echo "Updated and relaunched 1.1.0"
fi
