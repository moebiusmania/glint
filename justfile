run:
    cargo run

test:
    cargo test

live:
    cargo test -- --ignored

# Accepts `just install ~/.local` and `just install PREFIX=~/.local`.
# Builds as you (never as root), then copies; only the copy uses sudo, and
# only when PREFIX isn't writable. Run it without sudo.
# Install the binary, desktop entry and icon under PREFIX.
install PREFIX="/usr/local":
    #!/usr/bin/env bash
    set -euo pipefail
    prefix="{{PREFIX}}"
    prefix="${prefix#PREFIX=}"
    prefix="${prefix/#\~/$HOME}"
    if [ "$(id -u)" -eq 0 ]; then
        echo "just install: run it as your user, not as root; it uses sudo for the copy if needed" >&2
        exit 1
    fi
    cargo build --release --locked
    mkdir -p "$prefix" 2>/dev/null || true
    sudo=""
    [ -w "$prefix" ] || sudo="sudo"
    $sudo install -Dm755 target/release/glint "$prefix/bin/glint"
    $sudo install -Dm644 data/glint.desktop "$prefix/share/applications/glint.desktop"
    $sudo install -Dm644 assets/glint.svg "$prefix/share/icons/hicolor/scalable/apps/glint.svg"
    if command -v gtk-update-icon-cache >/dev/null; then
        $sudo gtk-update-icon-cache -q -t -f "$prefix/share/icons/hicolor" || true
    fi

# Remove what `just install PREFIX` put there.
uninstall PREFIX="/usr/local":
    #!/usr/bin/env bash
    set -euo pipefail
    prefix="{{PREFIX}}"
    prefix="${prefix#PREFIX=}"
    prefix="${prefix/#\~/$HOME}"
    sudo=""
    [ -w "$prefix" ] || sudo="sudo"
    $sudo rm -f "$prefix/bin/glint" \
        "$prefix/share/applications/glint.desktop" \
        "$prefix/share/icons/hicolor/scalable/apps/glint.svg"
    if command -v gtk-update-icon-cache >/dev/null; then
        $sudo gtk-update-icon-cache -q -t -f "$prefix/share/icons/hicolor" || true
    fi
