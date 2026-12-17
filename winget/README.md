# winget manifests

Manifests for `winget install not-frontee.DiskExplain`.

## First version (by hand, once)

`manifests/n/not-frontee/DiskExplain/2.3.4/` is the first version for
https://github.com/microsoft/winget-pkgs. On Windows:

```powershell
winget settings --enable LocalManifestFiles   # once, in an admin terminal
winget validate winget\manifests\n\not-frontee\DiskExplain\2.3.4
winget install --manifest winget\manifests\n\not-frontee\DiskExplain\2.3.4
winget install wingetcreate
wingetcreate submit --token <classic token with public_repo> winget\manifests\n\not-frontee\DiskExplain\2.3.4
```

`wingetcreate submit` forks winget-pkgs if needed and opens the pull request. A Microsoft
moderator reviews new packages, which usually takes a few days.

## Next versions (automatic)

After 2.3.4 is in winget-pkgs, `.github/workflows/winget.yml` opens the pull request by itself when a
release is published (draft → Publish). It needs the `WINGET_TOKEN` secret: a classic token with the
`public_repo` scope. A version can also be sent by hand from Actions → Publish to winget → Run workflow.
New versions no longer need a folder here.
