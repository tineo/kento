#!/bin/sh
# Instala Poppler en un equipo de GitHub.
set -eu

if [ "$RUNNER_OS" = macOS ]; then
    brew install poppler
else
    sudo apt-get update -q
    sudo apt-get install -y -q poppler-utils
fi
