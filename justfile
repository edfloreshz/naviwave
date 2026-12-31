export DEVELOPER_DIR := env("DEVELOPER_DIR", "/Applications/Xcode.app/Contents/Developer")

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
open: app
    open "{{app}}"
