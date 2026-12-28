#!/usr/bin/env bash
# Packs an unsigned FastpilotRunner-Runner.app as one IPA with a SHA-256, and fails when the app is
# not what the no-Xcode path (E18) can sign: arm64 for iPhone, the test bundle inside, no profile
# and no real signature. FastpilotHost.app stays out: the runner never opens it.
#   ios-runner/pack-ipa.sh <Runner.app> <out dir>
set -euo pipefail
app="${1:?usage: pack-ipa.sh <Runner.app> <out dir>}"
out="${2:?usage: pack-ipa.sh <Runner.app> <out dir>}"
fail() { echo "pack-ipa: $*" >&2; exit 1; }

plist="$app/Info.plist"
exe="$app/$(plutil -extract CFBundleExecutable raw "$plist")"
[[ "$(plutil -extract CFBundleSupportedPlatforms.0 raw "$plist")" == iPhoneOS ]] || fail "not an iPhone build"
lipo "$exe" -verify_arch arm64 || fail "no arm64 in $exe"
[[ -f "$app/PlugIns/FastpilotRunner.xctest/FastpilotRunner" ]] || fail "no test bundle inside"
[[ ! -e "$app/embedded.mobileprovision" ]] || fail "has a provisioning profile"
# Xcode's runner template can keep Apple's own signature; a developer or distribution certificate can not
# be there. Read once into a variable: `codesign | grep -q` fails under pipefail when grep quits early.
sig=$(codesign -dvv "$app" 2>&1 || true)
grep -E '^(Identifier|Authority|TeamIdentifier|Signature)=|not signed' <<<"$sig" | sed 's/^/signature: /' || true
if grep -qE '^Authority=(Apple|iPhone) (Development|Developer|Distribution)' <<<"$sig"; then
  fail "is signed by a developer team"
fi

mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/Payload"
ditto "$app" "$work/Payload/$(basename "$app")"
ipa="$out/FastpilotRunner-unsigned.ipa"
rm -f "$ipa"
(cd "$work" && zip -qry -X "$work/r.ipa" Payload)
mv "$work/r.ipa" "$ipa"
(cd "$out" && shasum -a 256 "$(basename "$ipa")" | tee "$(basename "$ipa").sha256")
echo "size $(stat -f %z "$ipa") bytes"
echo "bundle $(plutil -extract CFBundleIdentifier raw "$plist"), minimum iOS $(plutil -extract MinimumOSVersion raw "$plist"), built with SDK $(plutil -extract DTSDKName raw "$plist")"
find "$app" \( -name '*.framework' -o -name '*.dylib' -o -name '*.xctest' \) -prune -print | sed "s|$app/|inside |"
