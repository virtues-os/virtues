#!/bin/sh
# Compile SoundGate.swift with its checks and run them. Foundation only.
set -e
cd "$(dirname "$0")/.."
out="${TMPDIR:-/tmp}/soundgate-tests"
swiftc -O -o "$out" Sources/SoundGate.swift SoundGateTests/main.swift
"$out"
