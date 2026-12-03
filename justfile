run:
    cargo run

test:
    cargo test

live:
    cargo test -- --ignored

# Install the binary, desktop entry and icon under PREFIX.
# Accepts `just install ~/.local` and `just install PREFIX=~/.local`.
install PREFIX="/usr/local":
    #!/usr/bin/env bash
    set -euo pipefail
    prefix="{{PREFIX}}"
    prefix="${prefix#PREFIX=}"
    prefix="${prefix/#\~/$HOME}"
    cargo install --locked --path . --root "$prefix"
    install -Dm644 data/glint.desktop "$prefix/share/applications/glint.desktop"
    install -Dm644 assets/glint.svg "$prefix/share/icons/hicolor/scalable/apps/glint.svg"
