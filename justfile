export DEVELOPER_DIR := env("DEVELOPER_DIR", "/Applications/Xcode.app/Contents/Developer")

set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

root := justfile_directory()
app := root / "target/Naviwave.app"
contents := app / "Contents"

[private]
default:
    @just --list

# Run the development version
run:
    cargo run

# Check formatting and lints
check:
    cargo fmt --check
    cargo clippy --all-targets

# Build target/Naviwave.app
[macos]
app: && (bundle "target/release/Naviwave")
    cargo build --release --locked

# Build target/dmg/Naviwave-<version>-<arch>.dmg for universal, aarch64 or x86_64
[macos]
dmg arch="universal": (binary arch) (bundle ("target/dmg/" + arch + "/Naviwave"))
    rm -rf target/dmg/root target/dmg/Naviwave-*-{{arch}}.dmg
    mkdir -p target/dmg/root
    ditto "{{app}}" target/dmg/root/Naviwave.app
    ln -s /Applications target/dmg/root/Applications
    hdiutil create -volname Naviwave -srcfolder target/dmg/root -format ULFO \
        "target/dmg/Naviwave-$(cargo pkgid | sed 's/.*[#@]//')-{{arch}}.dmg"

[macos]
[private]
binary arch:
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{arch}}" in
        universal) targets=(aarch64-apple-darwin x86_64-apple-darwin) ;;
        aarch64|x86_64) targets=("{{arch}}-apple-darwin") ;;
        *) echo "unsupported architecture: {{arch}}" >&2; exit 1 ;;
    esac
    rustup target add "${targets[@]}"
    cargo build --release --locked "${targets[@]/#/--target=}"
    mkdir -p "target/dmg/{{arch}}"
    binaries=("${targets[@]/#/target/}")
    lipo -create -output "target/dmg/{{arch}}/Naviwave" "${binaries[@]/%//release/Naviwave}"

[macos]
[private]
bundle binary:
    rm -rf "{{app}}"
    mkdir -p "{{contents}}/MacOS" "{{contents}}/Resources"
    cp "{{binary}}" "{{contents}}/MacOS/"
    cp packaging/macos/Info.plist "{{contents}}/"
    version=$(cargo pkgid | sed 's/.*[#@]//') && \
        plutil -insert CFBundleShortVersionString -string "$version" "{{contents}}/Info.plist" && \
        plutil -insert CFBundleVersion -string "$version" "{{contents}}/Info.plist"
    xcrun actool "{{root}}/assets/Naviwave.icon" --compile "{{contents}}/Resources" \
        --app-icon Naviwave --platform macosx --minimum-deployment-target 12.0 \
        --output-partial-info-plist "{{root}}/target/icon.plist" >/dev/null
    codesign --force --sign - "{{app}}"

# Build the app and open it
[macos]
open: app
    open "{{app}}"

# Build target/installer/Naviwave-<version>-<arch>-setup.exe for x86_64 or aarch64
[windows]
installer arch=arch():
    powershell.exe -NoLogo -ExecutionPolicy Bypass -File packaging/windows/installer.ps1 {{arch}}

# Build target/appimage/Naviwave-<version>-<arch>.AppImage
[linux]
appimage:
    packaging/linux/appimage.sh

# Build target/flatpak/Naviwave.flatpak
[linux]
flatpak:
    python3 packaging/flatpak/cargo-sources.py Cargo.lock packaging/flatpak/cargo-sources.json
    flatpak-builder --user --force-clean --install-deps-from=flathub \
        --state-dir=target/flatpak/state --repo=target/flatpak/repo \
        target/flatpak/build packaging/flatpak/dev.edfloreshz.naviwave.yml
    flatpak build-bundle --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo \
        target/flatpak/repo target/flatpak/Naviwave.flatpak dev.edfloreshz.naviwave
