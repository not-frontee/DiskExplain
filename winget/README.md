# winget manifests

Ready manifests for `winget install not-frontee.DiskExplain`. They are not submitted yet.

To publish a version: copy `manifests/n/not-frontee/DiskExplain/<version>/` into a fork of
https://github.com/microsoft/winget-pkgs (same path), check it with `winget validate <folder>` and
`winget install --manifest <folder>`, then open a pull request there. For a new release change
`PackageVersion`, `InstallerUrl`, `InstallerSha256` (from `DiskExplain.exe.sha256` of the release)
and `ReleaseDate`.
