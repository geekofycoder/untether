#!/bin/sh
# Builds lib/phone.jar from Phone.java. Needs a JDK and the Android SDK (build-tools and one platform). Only for whoever changes Phone.java.
set -e
cd "$(dirname "$0")"
SDK="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
JAR="$SDK/platforms/android-35/android.jar"
D8="$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)/d8"
OUT="$(mktemp -d)"
javac -nowarn -Xlint:none -source 8 -target 8 -cp "$JAR" -d "$OUT" Phone.java 2>&1 | grep -v "warning" || true
"$D8" --release --min-api 30 --lib "$JAR" --output phone.jar $(find "$OUT" -name '*.class')
rm -r "$OUT"
ls -l phone.jar
