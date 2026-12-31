<p align="center">
  <img src="packaging/linux/dev.edfloreshz.naviwave.svg" width="128" alt="">
</p>

<h1 align="center">Naviwave</h1>

<p align="center">A <a href="https://www.navidrome.org">Navidrome</a>, Subsonic and <a href="https://jellyfin.org">Jellyfin</a> client for Linux and macOS, written in Rust with GPUI.</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/dark.webp">
    <img src="assets/screenshots/light.webp" alt="An album in Naviwave">
  </picture>
</p>

## Features

- Browse albums, artists, genres and playlists, with search and filtering
- Create and edit playlists, and mark favorites
- Queue, shuffle, repeat and lyrics
- Download music to listen later
- Choose streaming and download quality, and even out volume between songs
- Control playback with your desktop's media controls
- Switch between several servers
- Light and dark appearance, with a compact layout

## Install

Download the latest build from the [releases page](https://github.com/edfloreshz/naviwave/releases/latest). You also need a Navidrome, Subsonic or Jellyfin server to connect to.

### Flatpak

```sh
flatpak install --user Naviwave.flatpak
```

### AppImage

```sh
chmod +x Naviwave-*.AppImage
./Naviwave-*.AppImage
```

### macOS

Open the `.dmg` and drag Naviwave to Applications. The app is not notarized, so macOS blocks it the first time. Allow it under **System Settings → Privacy & Security → Open Anyway**.

On Linux, passwords are saved through the Secret Service, so you need a keyring such as GNOME Keyring or KWallet.

## Build from source

You need [Rust](https://rustup.rs) and, for the recipes below, [just](https://github.com/casey/just).

On Debian or Ubuntu, install the build dependencies first:

```sh
sudo apt install libasound2-dev libdbus-1-dev libfontconfig-dev libfreetype-dev \
    libwayland-dev libx11-xcb-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev
```

On macOS you need Xcode.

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

`just flatpak` needs `flatpak-builder` and the Flathub remote.

## License

Naviwave is licensed under the [GNU General Public License v3.0 only](LICENSE).
