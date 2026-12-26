# Version numbers and releases

Ziggy has one version number, in `Cargo.toml` under `[workspace.package]`. The player shows it at the bottom of Settings, and `ziggy --version` and `ziggy status` print it.

## Choosing the number

Versions are `0.MINOR.PATCH`.

- **Patch** (0.3.1 to 0.3.2): only fixes and small improvements.
- **Minor** (0.3.2 to 0.4.0): something new to use, or a change that needs a step on the player beyond updating. The patch number goes back to 0.
- **1.0.0**: when Ziggy is ready for people outside the project to rely on.

Numbers only go up. A published number is never used again, even if its release was broken: fix it and release the next patch.

## Making a release

1. On a branch named `release/vX.Y.Z`, change the version in `Cargo.toml`, then run `cargo check --workspace` so `Cargo.lock` follows.
2. Open a pull request titled "Release X.Y.Z: " and what changed, and merge it.
3. Tag the merged commit on `main`:

   ```bash
   git switch main && git pull && git tag vX.Y.Z && git push origin vX.Y.Z
   ```

The tag starts the release workflow. It stops at once if the tag isn't the version in `Cargo.toml`; otherwise it builds everything and publishes the release. `ziggy update <host>` then installs it, and players from 0.3.2 on ask on their screens whether to install it, within 6 hours.

Try the build on a player before tagging, because every player is offered the release:

```bash
scripts/build-pi.sh
cargo run -p ziggy-setup --bin ziggy -- update <host> --player-binary target/pi/release/ziggy-player
```
