# A throwaway certificate in a throwaway keychain. $HOME is the test's own folder, so
# `list-keychains -s` writes there and not in the user's settings.
set -eu
case "$HOME" in /tmp/e18b1-*) ;; *) echo "not a test folder: $HOME"; exit 1 ;; esac
mkdir -p "$HOME/Library/Preferences" "$HOME/Library/Keychains"
cd "$HOME"
cat > cert.cnf <<C
[req]
distinguished_name = d
x509_extensions = e
prompt = no
[d]
CN = Apple Development: Test Person (TESTTEAM01)
[e]
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
C
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 2 -config cert.cnf -keyout key.pem -out cert.pem
/usr/bin/openssl x509 -in cert.pem -outform der -out cert.der
/usr/bin/openssl pkcs12 -export -inkey key.pem -in cert.pem -out id.p12 -passout pass:x
k="$HOME/test.keychain-db"
security create-keychain -p x "$k"
security unlock-keychain -p x "$k"
security import id.p12 -k "$k" -P x -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple: -s -k x "$k"
security list-keychains -s "$k"
rm key.pem id.p12
