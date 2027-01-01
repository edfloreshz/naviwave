<p align="center">
  <img src="packaging/linux/dev.edfloreshz.naviwave.svg" width="128" alt="">
</p>

<h1 align="center">Naviwave</h1>

<p align="center">A <a href="https://www.navidrome.org">Navidrome</a>, Subsonic and <a href="https://jellyfin.org">Jellyfin</a> client for Linux and macOS, written in Rust with GPUI.</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/dark.png">
    <img src="assets/screenshots/light.png" alt="An album in Naviwave">
  </picture>
</p>

## Features

- Connect to Navidrome, Subsonic and Jellyfin servers, and switch between them
- Browse albums, artists, songs and genres, with instant search, filtering and sorting
- Create and edit playlists, mark favorites, and drag music onto playlists or the queue
- Shuffle, repeat and reorder the queue, and look back at what you've played
- Keep similar music playing with Autoplay when the queue ends
- Follow along with synced lyrics
- Download albums, playlists and songs to play them offline
- Choose streaming and download quality, and even out volume with ReplayGain
- Control playback with your desktop's media controls
- Light and dark appearance, with colors taken from the artwork
- Resizable sidebar, player, queue and lyrics

## Install

Download the latest build from the [releases page](https://github.com/edfloreshz/naviwave/releases/latest). You also need a Navidrome, Subsonic or Jellyfin server to connect to.

### Linux

The Flatpak and AppImage are available for x86_64 and aarch64. Run `uname -m` to see which one you need. Passwords are saved through the Secret Service, so you need a keyring such as GNOME Keyring or KWallet.

To install the Flatpak:

```sh
flatpak install --user Naviwave-$(uname -m).flatpak
```

To run the AppImage:

```sh
chmod +x Naviwave-*-$(uname -m).AppImage
./Naviwave-*-$(uname -m).AppImage
```

### macOS

The app needs macOS 12 or later, and runs on Apple silicon and Intel.

To install it with [Homebrew](https://brew.sh):

```sh
brew install --cask edfloreshz/tap/naviwave
```

Or open the `.dmg` and drag Naviwave to Applications. The universal one runs on any Mac. There are also smaller ones for Apple silicon (`aarch64`) and Intel (`x86_64`).

The app is not notarized, so macOS blocks it the first time. Allow it under **System Settings → Privacy & Security → Open Anyway**.

### Windows

The app needs Windows 10 version 1809 or later. Run `Naviwave-*-x86_64-setup.exe` on most PCs, or `Naviwave-*-aarch64-setup.exe` on Windows on ARM. The installer is not signed, so SmartScreen may block it the first time. Choose **More info → Run anyway**.

## Build from source

You need [Rust](https://rustup.rs) and, for the recipes below, [just](https://github.com/casey/just).

On Debian or Ubuntu, install the build dependencies first:

```sh
sudo apt install libasound2-dev libdbus-1-dev libfontconfig-dev libfreetype-dev \
    libwayland-dev libx11-xcb-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev
```

On macOS you need Xcode.

On Windows you need the Visual Studio Build Tools with the C++ workload, including its Clang tools on ARM, and [Inno Setup](https://jrsoftware.org/isinfo.php) for the installer.

```sh
just run
just check
```

| Recipe          | Platform | Output                                  |
| --------------- | -------- | --------------------------------------- |
| `just appimage` | Linux    | `target/appimage/`                      |
| `just flatpak`  | Linux    | `target/flatpak/Naviwave.flatpak`       |
| `just app`      | macOS    | `target/Naviwave.app`                   |
| `just dmg`      | macOS    | `target/dmg/`, for Apple silicon and Intel |
| `just installer` | Windows | `target/installer/`                    |

`just flatpak` needs `flatpak-builder` and the Flathub remote.

## License

Naviwave is an independent app, not affiliated with or endorsed by the Navidrome or Jellyfin projects.

It is licensed under the [GNU General Public License v3.0 only](LICENSE).
