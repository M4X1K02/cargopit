#!/bin/bash
# Cargopit Distrobox Installer
# For immutable Linux distributions (Bazzite, Silverblue, etc.)
# where native package managers are unavailable.
#
# Installs cargopit and dependencies inside an Arch Linux distrobox container,
# with wrapper scripts on the host for transparent access.

set -euo pipefail

SCRIPT_VERSION="1.0.0"
CONTAINER_NAME="cargopit"
LEGACY_CONTAINER_NAME="simracing"
LEGACY_INSTALL_DIR="${HOME}/.local/share/simracing"
DEFAULT_INSTALL_DIR="${CARGOPIT_INSTALL_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/cargopit}"
BIN_DIR="$HOME/.local/bin"
CONFIG_DIR="$HOME/.config/cargopit"
CONTAINER=""
INSTALL_DIR=""
CARGOPIT_GITHUB_REPO="M4X1K02/cargopit"
CARGOPIT_GIT_URL="https://github.com/${CARGOPIT_GITHUB_REPO}.git"

# Color output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m'

log_info() {
    echo -e "${BLUE}[INFO]${NC} $1"
}

log_success() {
    echo -e "${GREEN}[SUCCESS]${NC} $1"
}

log_warn() {
    echo -e "${YELLOW}[WARN]${NC} $1"
}

log_error() {
    echo -e "${RED}[ERROR]${NC} $1"
}

print_header() {
    echo ""
    echo "╔══════════════════════════════════════════════════════════════════╗"
    echo "║          Cargopit Distrobox Installer v${SCRIPT_VERSION}        ║"
    echo "╚══════════════════════════════════════════════════════════════════╝"
    echo ""
}

distrobox_container_exists() {
    local name="$1"
    distrobox list 2>/dev/null | grep -q "$name" \
        || distrobox list --root 2>/dev/null | grep -q "$name"
}

select_container() {
    if distrobox_container_exists "$CONTAINER_NAME"; then
        CONTAINER="$CONTAINER_NAME"
        return
    fi
    if distrobox_container_exists "$LEGACY_CONTAINER_NAME"; then
        CONTAINER="$LEGACY_CONTAINER_NAME"
        log_warn "Found legacy container '$LEGACY_CONTAINER_NAME'; continuing with it (new installs use '$CONTAINER_NAME')."
        return
    fi
    CONTAINER="$CONTAINER_NAME"
}

resolve_install_dir() {
    if [ -n "${CARGOPIT_INSTALL_DIR:-}" ]; then
        INSTALL_DIR="$CARGOPIT_INSTALL_DIR"
        return
    fi
    if [ "$CONTAINER" = "$LEGACY_CONTAINER_NAME" ] && [ -d "$LEGACY_INSTALL_DIR" ]; then
        INSTALL_DIR="$LEGACY_INSTALL_DIR"
        return
    fi
    INSTALL_DIR="$DEFAULT_INSTALL_DIR"
}

install_wrapper() {
    local script_name="$1"
    local container_cmd="$2"
    cat > "$BIN_DIR/$script_name" << EOF
#!/usr/bin/env bash
exec distrobox enter --root ${CONTAINER} -- ${container_cmd} "\$@"
EOF
    chmod +x "$BIN_DIR/$script_name"
}

# --- Main ---

print_header

# Check ~/.local/bin is in PATH
if [[ ":$PATH:" != *":$BIN_DIR:"* ]]; then
    log_error "$BIN_DIR is not in your PATH."
    log_info "Add this to your shell config:"
    echo "    export PATH=\"\$HOME/.local/bin:\$PATH\""
    exit 1
fi

# Check distrobox is available
if ! command -v distrobox &>/dev/null; then
    log_error "distrobox is not installed."
    log_info "Install distrobox first: https://distrobox.it/#installation"
    exit 1
fi

# Ensure dialout group exists and user is a member
log_info "Checking serial device access (dialout group)..."
if ! grep -q '^dialout:' /etc/group 2>/dev/null; then
    if grep -q '^dialout:' /usr/lib/group 2>/dev/null; then
        log_info "Adding dialout group to /etc/group (Fedora Atomic fix)..."
        grep -E '^dialout:' /usr/lib/group | sudo tee -a /etc/group >/dev/null
    else
        log_info "Creating dialout group..."
        sudo groupadd dialout
    fi
fi
if ! groups | grep -qw dialout; then
    log_info "Adding $USER to the dialout group for serial device access..."
    sudo usermod -aG dialout "$USER"
    log_warn "You will need to REBOOT after setup completes for serial access to work."
    echo ""
fi

# Prevent ModemManager from grabbing Moza serial devices
UDEV_RULE="/etc/udev/rules.d/99-moza-serial.rules"
if [ ! -f "$UDEV_RULE" ]; then
    if systemctl is-active --quiet ModemManager 2>/dev/null; then
        echo ""
        log_warn "ModemManager is running on your system."
        echo "  Moza wheel bases use USB serial devices that ModemManager may claim,"
        echo "  preventing cargopit from communicating with the wheel."
        echo ""
        echo "  A udev rule can tell ModemManager to ignore Moza devices (vendor 346e)."
        echo "  This only affects Moza USB devices — other modems will work normally."
        echo ""
        read -rp "Install udev rule to prevent ModemManager from grabbing Moza devices? [Y/n]: " mm_confirm
        if [[ "$mm_confirm" =~ ^[Nn]$ ]]; then
            echo ""
            log_info "Skipped udev rule. If cargopit can't talk to your wheel, run:"
            echo "  sudo tee $UDEV_RULE <<< 'ACTION==\"add|change\", SUBSYSTEM==\"usb\", ATTR{idVendor}==\"346e\", ENV{ID_MM_DEVICE_IGNORE}=\"1\"'"
            echo "  sudo udevadm control --reload-rules && sudo udevadm trigger"
            echo ""
        else
            log_info "Installing udev rule..."
            echo 'ACTION=="add|change", SUBSYSTEM=="usb", ATTR{idVendor}=="346e", ENV{ID_MM_DEVICE_IGNORE}="1"' | sudo tee "$UDEV_RULE" >/dev/null
            sudo udevadm control --reload-rules
            sudo udevadm trigger
            log_success "ModemManager udev rule installed"
        fi
    else
        # ModemManager not running — install the rule silently
        echo 'ACTION=="add|change", SUBSYSTEM=="usb", ATTR{idVendor}=="346e", ENV{ID_MM_DEVICE_IGNORE}="1"' | sudo tee "$UDEV_RULE" >/dev/null
        sudo udevadm control --reload-rules
        sudo udevadm trigger
    fi
fi

select_container
resolve_install_dir

# Create the Arch Linux distrobox container
if ! distrobox_container_exists "$CONTAINER"; then
    log_info "Creating Arch Linux container '$CONTAINER'..."
    distrobox create \
        --image docker.io/library/archlinux:latest \
        --name "$CONTAINER" \
        --root \
        --additional-flags "--privileged --security-opt seccomp=unconfined" \
        --pre-init-hooks "sed -i 's/^SigLevel.*/SigLevel = Never/' /etc/pacman.conf && pacman -Sy --noconfirm archlinux-keyring && pacman-key --init && pacman-key --populate archlinux && sed -i 's/^SigLevel.*/SigLevel = Required DatabaseOptional/' /etc/pacman.conf"
    log_success "Container '$CONTAINER' created"
else
    log_info "Container '$CONTAINER' already exists, skipping creation."
fi

# Install packages inside the container
log_info "Installing packages inside container (this may take a few minutes)..."
distrobox enter --root "$CONTAINER" -- env \
    CARGOPIT_GIT_URL="$CARGOPIT_GIT_URL" \
    CARGOPIT_INSTALL_DIR="$INSTALL_DIR" \
    bash -c '
    set -euo pipefail

    # Enable the multilib repo for 32-bit runtime support — Proton bridge
    # apps (e.g. acbridge.exe) are 32-bit wine processes and fail with a
    # bare "No such file or directory" (not a permissions/PATH error) when
    # /lib/ld-linux.so.2, the 32-bit dynamic linker, is missing. A fresh
    # Arch container image does not ship multilib enabled by default, and
    # (confirmed on a real install) not even the commented-out [multilib]
    # stanza is present to uncomment — it has to be appended outright.
    # Idempotent so re-running this script is still safe.
    if ! grep -q "^\[multilib\]" /etc/pacman.conf; then
        echo "Enabling multilib repository (needed for 32-bit wine/Proton bridge support)..."
        cat >> /etc/pacman.conf << "PACMANCONF_EOF"

[multilib]
Include = /etc/pacman.d/mirrorlist
PACMANCONF_EOF
    fi

    # Install build dependencies
    echo "Installing build dependencies..."
    # wine + lib32-glibc pull in the well-tested 32-bit dependency chain
    # the Proton-bundled wine build each game uses needs to actually
    # execute (this Arch wine package is not run directly — each game
    # launches its own Proton version bridge via BridgeScripts.txt-style
    # commands — installing the package is just the simplest reliable way
    # to get every lib32-* dependency it needs without hand-picking each
    # one).
    sudo pacman -Syu --needed --noconfirm base-devel git cmake rust clang mingw-w64-gcc wine lib32-glibc hidapi lua54 libpulse pkgconf libserialport procps-ng

    # Install yay (AUR helper) if not present
    if ! command -v yay &>/dev/null; then
        echo "Installing yay AUR helper..."
        TMPDIR=$(mktemp -d)
        git clone https://aur.archlinux.org/yay-bin.git "$TMPDIR/yay-bin"
        cd "$TMPDIR/yay-bin"
        makepkg -si --noconfirm
        cd /
        rm -rf "$TMPDIR"
    fi

    # simapi and simd from AUR; cargopit has no AUR package yet
    echo "Installing AUR packages..."
    yay -S --needed --noconfirm simapi-git
    yay -S --needed --noconfirm simd-git

    # Build simshmbridge (not on AUR)
    if [ -z "${CARGOPIT_INSTALL_DIR:-}" ]; then
        echo "CARGOPIT_INSTALL_DIR is not set" >&2
        exit 1
    fi
    INSTALL_DIR="$CARGOPIT_INSTALL_DIR"
    mkdir -p "$INSTALL_DIR"

    if [ -z "${CARGOPIT_GIT_URL:-}" ]; then
        echo "CARGOPIT_GIT_URL is not set" >&2
        exit 1
    fi
    CARGOPIT_SRC="$INSTALL_DIR/cargopit"
    echo "Building cargopit from source..."
    if [ ! -d "$CARGOPIT_SRC/.git" ]; then
        git clone --recurse-submodules "$CARGOPIT_GIT_URL" "$CARGOPIT_SRC"
    else
        git -C "$CARGOPIT_SRC" pull --ff-only || true
        git -C "$CARGOPIT_SRC" submodule update --init --recursive
    fi
    cmake -S "$CARGOPIT_SRC" -B "$CARGOPIT_SRC/build" -DCMAKE_BUILD_TYPE=Release
    cmake --build "$CARGOPIT_SRC/build" -j"$(nproc)"
    if [ ! -x "$CARGOPIT_SRC/build/cargopit" ]; then
        echo "cargopit binary was not produced" >&2
        exit 1
    fi
    sudo install -Dm644 "$CARGOPIT_SRC/tools/distro/debian/dpkg/copyright" /usr/local/share/licenses/cargopit/copyright
    sudo install -Dm755 "$CARGOPIT_SRC/build/cargopit" /usr/local/bin/cargopit
    if [ -x "$CARGOPIT_SRC/build/cargopit-tui" ]; then
        sudo install -Dm755 "$CARGOPIT_SRC/build/cargopit-tui" /usr/local/bin/cargopit-tui
    else
        echo "cargopit-tui binary was not produced (install rust/cargo)" >&2
        exit 1
    fi

    cd "$INSTALL_DIR"
    if [ ! -d "simshmbridge" ]; then
        echo "Cloning simshmbridge..."
        git clone --recurse-submodules "https://github.com/Spacefreak18/simshmbridge.git"
    else
        echo "simshmbridge already cloned, pulling latest..."
        cd simshmbridge && git pull && git submodule update --init --recursive && cd ..
    fi
    echo "Building simshmbridge..."
    cd "$INSTALL_DIR/simshmbridge"
    git submodule update --init --recursive
    make clean 2>/dev/null || true
    make -j$(nproc)

    echo ""
    echo "All components built successfully inside container."
'

# Install wrapper scripts to ~/.local/bin
log_info "Installing wrapper scripts..."
mkdir -p "$BIN_DIR"

install_wrapper start-simd 'simd'
install_wrapper start-cargopit 'cargopit play'
install_wrapper test-cargopit 'cargopit test -vv'
install_wrapper cargopit-tui 'cargopit-tui'

log_success "Wrapper scripts installed"

# Setup cargopit config
mkdir -p "$CONFIG_DIR"
if [ ! -f "$CONFIG_DIR/cargopit.config" ]; then
    log_info "Creating cargopit config template..."
    cat > "$CONFIG_DIR/cargopit.config" << 'EOF'
configs = (
    {
        sim = "default";
        car = "default";
        devices = (
        {
            device       = "Serial";
            type         = "Wheel";
            subtype      = "MozaNew";
            devpath      = "/dev/serial/by-id/CHANGE_ME_TO_YOUR_MOZA_BASE";
            baud         = 115200;
        });
    }
);
EOF
    log_success "Config created at $CONFIG_DIR/cargopit.config"
else
    log_info "Config already exists, skipping"
fi

# Done
echo ""
echo "╔══════════════════════════════════════════════════════════════════╗"
echo "║                  Installation Complete!                          ║"
echo "╚══════════════════════════════════════════════════════════════════╝"
echo ""
log_success "Cargopit (distrobox) installed!"
echo ""
echo "  Installed:"
echo "    AUR packages:  simapi-git, simd-git (in '$CONTAINER' container)"
echo "    Cargopit:      built from source in the container"
echo "    Bridge:        $INSTALL_DIR/simshmbridge/"
echo "    Config:        $CONFIG_DIR/cargopit.config"
    echo "    Commands:      start-cargopit, test-cargopit, cargopit-tui (simd starts with cargopit)"
echo ""
echo "  Next steps:"
echo "    1. Set your device path in $CONFIG_DIR/cargopit.config"
echo "       (replace CHANGE_ME_TO_YOUR_MOZA_BASE with your device from /dev/serial/by-id/)"
echo "    2. Test with: test-cargopit"
echo "    3. Set Steam launch options for titles that need a shared-memory bridge:"
echo "       In Steam > Game Properties > Launch Options, add:"
echo "         SIMD_BRIDGE_EXE=<bridge_path> %command%"
echo "       For example, for Assetto Corsa:"
echo "         SIMD_BRIDGE_EXE=$INSTALL_DIR/simshmbridge/assets/acbridge.exe %command%"
echo "       Then start the game and run start-cargopit (simd starts with it)."
echo ""
echo "  For tools that automate steps 1 and 3 (Moza auto-detection, Steam launch"
echo "  option configuration, unified game launcher), visit:"
echo "    https://github.com/cescofry/simracing-utilties"
echo ""
