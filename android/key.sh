#!/bin/bash
# makes the key the phone app in releases gets signed with. once, ever: phones only take an update that has the same key as
# the one before. usage: key.sh [where to keep it]
set -e
umask 077
f="${1:-$HOME/unmeta-android-key.p12}"
if [ ! -e "$f" ]; then
    t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
    openssl req -x509 -newkey rsa:4096 -nodes -keyout "$t/key" -out "$t/cert" -days 18250 -subj "/CN=unmeta" 2>/dev/null
    # the file is the secret. a password that's kept right next to it wouldn't add anything, but the tools want one
    openssl pkcs12 -export -inkey "$t/key" -in "$t/cert" -name key -passout pass:unmeta -out "$t/p12"
    mv "$t/p12" "$f"
fi
echo "the key is in $f"
echo "keep a copy somewhere safe and never share it. without it nobody who has the app can update"
echo
if command -v pbcopy >/dev/null; then base64 <"$f" | tr -d '\n' | pbcopy; echo "it's also copied. paste it as a new secret called ANDROID_KEY in here:"
else echo "run  base64 -w0 $f  and paste what it says as a new secret called ANDROID_KEY in here:"; fi
echo "https://github.com/vqol/unmeta/settings/secrets/actions/new"
