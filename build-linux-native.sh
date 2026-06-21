#!/bin/bash
# Simple build script for Linux

echo "Building for Linux..."
echo

cargo build --release

echo
echo "Copying to dist..."
mkdir -p dist
cp -f target/release/git dist/
cp -f target/release/git-wrapper dist/
cp -f target/release/git-clone dist/
chmod +x dist/git dist/git-wrapper dist/git-clone

echo
echo "Build complete!"
ls -lh dist/
echo
