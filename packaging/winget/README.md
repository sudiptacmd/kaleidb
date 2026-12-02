# winget

Templates for `Sudipta.Kaleidb` in the [Windows Package Manager community repo](https://github.com/microsoft/winget-pkgs). Nothing here is submitted automatically.

The installer is the Tauri NSIS `-setup.exe` (`InstallerType: nullsoft`, per-user). winget needs a stable release URL, so submit after the GitHub release is published.

## First submission

1. Wait for the release workflow to finish and the release to be public (winget-pkgs rejects URLs that 404).
2. Install [wingetcreate](https://github.com/microsoft/winget-create): `winget install Microsoft.WingetCreate`.
3. Create the manifest from the release installer. It downloads the file and fills in the hash:

   ```powershell
   wingetcreate new https://github.com/sudiptacmd/kaleidb/releases/download/v0.1.0/Kaleidb_0.1.0_x64-setup.exe
   ```

   Use `Sudipta.Kaleidb` as the identifier and copy the descriptive fields from `Sudipta.Kaleidb.locale.en-US.yaml`. Alternatively, copy the three files here, set `InstallerSha256` (`Get-FileHash <setup.exe>`), and check them with `winget validate --manifest .`.
4. Test locally: `winget settings --enable LocalManifestFiles`, then `winget install --manifest .`.
5. Submit: `wingetcreate submit` (or `wingetcreate new ... --submit`). It opens a PR against microsoft/winget-pkgs under your GitHub account. Reviewers may ask about the unsigned installer; SmartScreen warnings are not a rejection reason by themselves.

## Later versions

```powershell
wingetcreate update Sudipta.Kaleidb --version 0.1.1 --urls https://github.com/sudiptacmd/kaleidb/releases/download/v0.1.1/Kaleidb_0.1.1_x64-setup.exe --submit
```

winget does not know about Kaleidb's in-app updater; `winget upgrade` works once the new manifest is merged.
