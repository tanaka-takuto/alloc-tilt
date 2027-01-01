#!/bin/bash
set -euo pipefail
zip=$1
version=$2
id=$3
url=$4
feed="$(dirname "$zip")/appcast.xml"
# Only accept a 32-byte Sparkle seed matching the key pinned in the bundle.
node <<'JS'
const {createPrivateKey, createPublicKey} = require("node:crypto");
const seed = Buffer.from(process.env.SPARKLE_PRIVATE_KEY || "", "base64");
if (seed.length !== 32) throw Error("Missing or invalid Sparkle seed");
const key = createPrivateKey({format:"der", type:"pkcs8", key:Buffer.concat([
  Buffer.from("302e020100300506032b657004220420","hex"), seed
])});
if (createPublicKey(key).export({format:"jwk"}).x !==
    Buffer.from(process.env.SPARKLE_PUBLIC_KEY || "", "base64").toString("base64url"))
  throw Error("Sparkle key mismatch");
JS
sign() {
    printf '%s\n' "$SPARKLE_PRIVATE_KEY" | "$SPARKLE_DIR/bin/sign_update" --ed-key-file - "$@"
}
signature=$(sign -p "$zip")
sign --verify "$zip" "$signature"
cat > "$feed" <<XML
<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
<channel>
<title>Alloc Tilt</title>
<sparkle:bundleIdentifier>$id</sparkle:bundleIdentifier>
<item>
<title>Alloc Tilt $version</title>
<sparkle:version>$version</sparkle:version>
<sparkle:minimumSystemVersion>15.0</sparkle:minimumSystemVersion>
<enclosure url="$url" length="$(stat -f%z "$zip")" type="application/octet-stream" sparkle:edSignature="$signature"/>
</item>
</channel>
</rss>
XML
sign "$feed"
sign --verify "$feed"
