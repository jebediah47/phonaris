# Packaging and releases

Push a `release/*` branch to build and verify both packages in [GitHub Actions](workflows/release.yml). A new version tag such as `v0.3` deploys the signed Flatpak repository to GitHub Pages after both builds pass, then publishes the packages and `SHA256SUMS` to GitHub Releases.

Before tagging the first release with Flatpak updates, set **Settings → Pages → Source** to **GitHub Actions**. If the `github-pages` environment restricts deployments, allow release tags matching `v*`. Set the Actions variable `FLATPAK_GPG_FINGERPRINT` to the full fingerprint of a dedicated Flatpak signing key, and the Actions secret `FLATPAK_GPG_KEY` to its ASCII-armored private key usable by unattended CI. Back up the key securely and reuse it across releases so existing installations can verify updates.

The deployment refuses to replace the stable feed with an earlier version. To republish earlier code, tag it with a new version.

## Build packages locally

On Apple Silicon, install cargo-packager with `cargo install cargo-packager --locked --version 0.11.8`, then run `cargo packager --release`. The app and DMG appear in `target/release`.

On x86-64 Linux, use Flatpak, flatpak-builder, uv and the Flathub remote. From the repository root, run the workflow's **Generate offline Cargo sources** command, then build the bundle.

```sh
flatpak-builder --user --install-deps-from=flathub --default-branch=stable \
  --repo=target/repo target/flatpak packaging/io.github.jebediah47.Phonaris.yml
flatpak build-bundle target/repo target/Phonaris-x86_64.flatpak \
  io.github.jebediah47.Phonaris stable --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
```
