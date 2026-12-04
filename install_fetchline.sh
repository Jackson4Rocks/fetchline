#!/usr/bin/env bash
# fetchline installer - makes fetchline CLI available as "fetchline" command
# Works on Linux, macOS, and WSL
#
# Usage: bash install_fetchline.sh [--system|--user]
#
# Options:
#   --system   Install to /usr/local/bin (requires sudo)
#   --user     Install to ~/.local/bin (default, no sudo needed)
#   --path     Custom installation path
#   --help     Show this help message

set -euo pipefail

# Configuration
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BINARY_RELEASE="$SCRIPT_DIR/target/release/fetchline"
BINARY_DEBUG="$SCRIPT_DIR/target/debug/fetchline"

# Default to user install
INSTALL_MODE="user"
TARGET_PATH=""

# Parse arguments
while [[ $# -gt 0 ]]; do
    case "$1" in
        --system)
            INSTALL_MODE="system"
            shift
            ;;
        --user)
            INSTALL_MODE="user"
            shift
            ;;
        --path)
            TARGET_PATH="$2"
            shift 2
            ;;
        --help|-h)
            echo "fetchline installer"
            echo ""
            echo "Usage: bash install_fetchline.sh [--system|--user|--path /custom/path]"
            echo ""
            echo "Options:"
            echo "  --system    Install to /usr/local/bin (requires sudo, system-wide)"
            echo "  --user      Install to ~/.local/bin (default, no sudo needed)"
            echo "  --path      Install to custom path"
            echo "  --help      Show this help message"
            exit 0
            ;;
        *)
            echo "Unknown option: $1"
            echo "Use --help for usage information"
            exit 1
            ;;
    esac
done

# Determine the binary to use
if [[ "$INSTALL_MODE" == "system" ]]; then
    if [[ -x "$BINARY_RELEASE" ]]; then
        BIN_TO_INSTALL="$BINARY_RELEASE"
    elif [[ -x "$BINARY_DEBUG" ]]; then
        BIN_TO_INSTALL="$BINARY_DEBUG"
        echo "Warning: Release binary not found, using debug build"
    else
        echo "Error: No binary found. Build first with: cargo build --release"
        exit 1
    fi
    TARGET_PATH="/usr/local/bin/fetchline"
else
    # User install (default)
    TARGET_PATH="$HOME/.local/bin/fetchline"
    if [[ -x "$BINARY_RELEASE" ]]; then
        BIN_TO_INSTALL="$BINARY_RELEASE"
    elif [[ -x "$BINARY_DEBUG" ]]; then
        BIN_TO_INSTALL="$BINARY_DEBUG"
        echo "Warning: Release binary not found, using debug build"
    else
        echo "Error: No binary found. Build first with: cargo build --release"
        exit 1
    fi
fi

# Display information
echo "========================================="
echo "Fetchline CLI Installer"
echo "========================================="
echo ""
echo "Source binary:  $BIN_TO_INSTALL"
echo "Target path:    $TARGET_PATH"
echo ""

# Check if already installed
if [[ -x "$TARGET_PATH" ]]; then
    INSTALLED_VERSION="$("$TARGET_PATH" --version 2>&1 || echo "unknown")"
    echo "✓ fetchline is already installed at $TARGET_PATH"
    echo "   Version: $INSTALLED_VERSION"
    echo ""
    read -p "Do you want to reinstall anyway? (y/N): " -n 1 -r
    echo ""
    if [[ ! $REPLY =~ ^[Yy]$ ]]; then
        echo "Installation cancelled."
        exit 0
    fi
fi

# Create target directory if needed
if [[ "$INSTALL_MODE" == "system" ]]; then
    if [[ $EUID -ne 0 ]]; then
        echo "Error: --system install requires root privileges."
        echo "Run with: sudo bash install_fetchline.sh --system"
        exit 1
    fi
    echo "Installing system-wide to /usr/local/bin..."
    mkdir -p /usr/local/bin
else
    echo "Installing to user directory $HOME/.local/bin..."
    mkdir -p "$HOME/.local/bin"
fi

# Copy the binary
echo "Copying binary..."
cp "$BIN_TO_INSTALL" "$TARGET_PATH"

# Make executable
echo "Setting executable permissions..."
chmod +x "$TARGET_PATH"

# Verify installation
echo ""
echo "Verifying installation..."
if [[ -x "$TARGET_PATH" ]]; then
    VERSION="$("$TARGET_PATH" --version 2>&1 || echo "unknown")"
    echo ""
    echo "✓ Successfully installed fetchline!"
    echo "  Location: $TARGET_PATH"
    echo "  Version:  $VERSION"
    echo ""
    echo "You can now run 'fetchline' from any directory."
    echo ""
    echo "Example commands:"
    echo "  fetchline --help"
    echo "  fetchline list"
    echo "  fetchline add https://example.com/file.iso"
    echo ""
    
    # Optional: add to PATH if not already there
    if [[ ":$PATH:" != *":${TARGET_PATH%/*}:"* ]]; then
        echo "Note: ${TARGET_PATH%/*} is not in your PATH."
        echo "Add it by running:"
        if [[ -n "$BASH_VERSION" ]]; then
            echo "  echo 'export PATH=\"\$PATH:$HOME/.local/bin\"' >> ~/.bashrc"
        fi
        if [[ -n "$ZSH_VERSION" ]]; then
            echo "  echo 'export PATH=\"\$PATH:$HOME/.local/bin\"' >> ~/.zshrc"
        fi
    fi
    
    echo ""
    echo "========================================="
    echo "Installation complete!"
    echo "========================================="
else
    echo ""
    echo "✗ Installation failed - binary not found at $TARGET_PATH"
    exit 1
fi