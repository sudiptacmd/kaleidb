# Installing Kaleidb

This guide covers every install route, first-run warnings, checksum verification, updates and troubleshooting. For a short version, see the [README](../README.md#install).

Kaleidb 0.1.0 is a pre-release. Its installers are not code-signed or notarized yet, so Windows and macOS show a one-time warning. The builds are produced by GitHub Actions from the tagged source, and the checksums are listed in each release's notes.

Download page: <https://github.com/sudiptacmd/kaleidb/releases>

## Choose your installer

| System | File pattern | Notes |
|---|---|---|
| Windows x64 | `Kaleidb_<version>_x64-setup.exe` | NSIS installer. Installs per user. Scoop uses the same file. |
| macOS, Apple Silicon | `Kaleidb_<version>_aarch64.dmg` | For M-series Macs. |
| macOS, Intel | `Kaleidb_<version>_x64.dmg` | For Intel Macs. |
| Linux, any distribution | `Kaleidb_*.AppImage` | Make it executable, then run it. |
| Debian, Ubuntu and derivatives | `Kaleidb_*.deb` | Install with `apt`, which resolves dependencies. |
| Fedora, RHEL and derivatives | `Kaleidb-*.rpm` | Install with `dnf`. |

Check the release page for the exact file names. The release notes list the Windows, macOS and Linux files that are published for each version.

Minimum macOS version is 11.0 (Big Sur).

## Windows

**Installer**

1. Download the `-setup.exe` from the release page.
2. Run it. If SmartScreen shows "Windows protected your PC", choose **More info**, then **Run anyway**. This appears once, because the build is unsigned.

**Scoop**

```powershell
scoop bucket add kaleidb https://github.com/sudiptacmd/kaleidb
scoop install kaleidb
```

Scoop runs the same installer silently. To uninstall, run `scoop uninstall kaleidb`.

## macOS

**Disk image**

1. Download the `.dmg` that matches your Mac (Apple Silicon or Intel). Not sure? Choose **About This Mac**. "Apple M1" (or later) means Apple Silicon.
2. Open the disk image and drag **Kaleidb** to **Applications**.
3. Open Kaleidb from Applications. The first time, macOS may refuse with "Kaleidb can't be opened because Apple cannot check it for malicious software." To get past this once:
   - right-click (or Control-click) Kaleidb, choose **Open**, then choose **Open** in the dialog; or
   - clear the quarantine flag in Terminal:

     ```sh
     xattr -dr com.apple.quarantine /Applications/Kaleidb.app
     ```

**Homebrew**

```sh
brew tap sudiptacmd/kaleidb https://github.com/sudiptacmd/kaleidb
brew install --cask kaleidb
```

The cask runs the same app bundle. Its caveats repeat the `xattr` command above, and Homebrew shows them after install.

## Linux

**AppImage** (works on most distributions)

```sh
chmod +x Kaleidb_*.AppImage
./Kaleidb_*.AppImage
```

**Debian and Ubuntu**

```sh
sudo apt install ./Kaleidb_*.deb
```

Use `./` in front of the file name so `apt` installs the local package instead of searching the repositories.

**Fedora and RHEL**

```sh
sudo dnf install ./Kaleidb-*.rpm
```

## Verify the download (SHA-256)

Each release's notes end with a **SHA-256** section that lists the hash of every installer. To check a file:

```sh
# Linux
sha256sum Kaleidb_*.deb

# macOS
shasum -a 256 Kaleidb_*.dmg
```

```powershell
# Windows (PowerShell)
Get-FileHash .\Kaleidb_0.1.0_x64-setup.exe -Algorithm SHA256
```

Compare the printed hash with the line for the same file name in the release notes. If they differ, do not run the file, and report it privately through [SECURITY.md](../SECURITY.md).

## Updates

Installed builds check for a new version when Kaleidb starts. You can turn this off under **Settings**, where **Check for updates** also runs a check on demand. Updates are signed, and the app only installs one that matches the signing key built into it. Windows installs updates in passive mode.

Homebrew and Scoop manifests are regenerated for each release. You can also update with `brew upgrade --cask kaleidb` or `scoop update kaleidb`.

## Where your data lives

Kaleidb stores connections, query history, saved queries and workbooks in one SQLite file, `kaleidb.db`, in the platform's application data directory. Set `KALEIDB_HOME` to use another directory. The MCP server reads the same file, and you can point it at a directory with `--home`.

Passwords are kept in the operating system's keychain (see below), not in `kaleidb.db`, unless no keychain is available.

## Troubleshooting

### Linux: passwords are stored in the local database

Kaleidb keeps connection passwords in the system keychain through the Secret Service API. On Linux this needs a running keyring service, such as GNOME Keyring (on GNOME), KDE Wallet (on KDE Plasma) or KeePassXC with its Secret Service integration enabled.

If no such service is running, Kaleidb cannot use the keychain. It then stores the password in the `secrets` table of `kaleidb.db` **in plain text**. The file is readable only by your user (mode `0600`), but it is not encrypted. The app shows a warning when this happens.

To fix it:

1. Install and start a Secret Service provider, for example `gnome-keyring` (most desktops already have it) or KeePassXC with Secret Service enabled.
2. Make sure the service is unlocked when you use Kaleidb.
3. Open each connection and save its password again. Saving with the keychain available stores the password there and removes the plain-text copy.

### Linux: the app will not start, or reports a missing webkit library

Kaleidb uses the system web engine, WebKitGTK 4.1. If it fails to start with an error about `libwebkit2gtk-4.1`, install the WebKitGTK 4.1 runtime package for your distribution:

- Debian and Ubuntu: `sudo apt install libwebkit2gtk-4.1-0`
- Arch: `sudo pacman -S webkit2gtk-4.1`
- Other distributions: install the package that provides `webkit2gtk-4.1`.

The release builds are made on Ubuntu 22.04. Older distributions may not ship WebKitGTK 4.1, so use a newer release of your distribution or the AppImage with a current WebKitGTK.

### Windows: SmartScreen blocks the installer

Choose **More info**, then **Run anyway**. This is expected for an unsigned pre-release. Verify the SHA-256 first if you want to be sure the file is the one from the release.

### macOS: "damaged" or "cannot be opened"

Use the right-click **Open** method, or the `xattr` command, in [macOS](#macos). Do not disable Gatekeeper system-wide.

### The updater cannot find a new version

Version 0.1.0 is a pre-release. Updates are read from a manifest kept on the `updater` release, so a missing update usually means there is no newer version yet. Check the releases page.

## Build from source instead

If you prefer not to run a prebuilt installer, build the app yourself. See [Build from source](../README.md#build-from-source) in the README and [CONTRIBUTING.md](../CONTRIBUTING.md).
