export DEVELOPER_DIR := env("DEVELOPER_DIR", "/Applications/Xcode.app/Contents/Developer")

root := justfile_directory()
app := root / "target/Naviwave.app"
contents := app / "Contents"
flatpak_builder := env("FLATPAK_BUILDER", "flatpak-builder")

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
app:
    cargo build --release
    rm -rf "{{app}}"
    mkdir -p "{{contents}}/MacOS" "{{contents}}/Resources"
    cp target/release/Naviwave "{{contents}}/MacOS/"
    cp assets/Info.plist "{{contents}}/"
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

# Build target/appimage/Naviwave-<version>-<arch>.AppImage
[linux]
appimage:
    packaging/linux/appimage.sh

# Build target/flatpak/Naviwave.flatpak
[linux]
flatpak:
    python3 packaging/flatpak/cargo-sources.py Cargo.lock packaging/flatpak/cargo-sources.json
    {{flatpak_builder}} --user --force-clean --install-deps-from=flathub \
        --state-dir=target/flatpak/state --repo=target/flatpak/repo \
        target/flatpak/build packaging/flatpak/dev.edfloreshz.naviwave.yml
    flatpak build-bundle --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo \
        target/flatpak/repo target/flatpak/Naviwave.flatpak dev.edfloreshz.naviwave
