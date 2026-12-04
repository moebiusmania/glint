# Contributing to Glint

Thanks for helping out. Glint is small, so the process is too.

## Requesting a device

Glint handles the Razer Huntsman Mini and the DeathAdder V2 so far. To ask for
another device, [open a device request](https://github.com/moebiusmania/glint/issues/new?template=device-request.yml).
The template lists what to send.

## Reporting a bug

Open an issue with what you did, what you expected and what happened, plus your
device and distribution. Glint talks to the OpenRazer daemon, so say whether
`openrazer-daemon` is running.

## Sending a change

`main` is protected: everyone but the maintainer sends a pull request, and pull
requests are merged by **rebase and merge**, so keep a clean, linear history.

1. Fork the repo and branch from `main`.
2. Build and test (see the [README](README.md) for requirements):

   ```sh
   just test          # unit tests; never touch hardware
   cargo fmt --check
   cargo clippy --locked
   ```

   `just live` changes real hardware settings, so run it only on devices you
   own and read the README first.
3. Commit with [Conventional Commits](https://www.conventionalcommits.org/)
   prefixes (`feat:`, `fix:`, `docs:`, `style:`, `chore:`, `build:`, `ci:`),
   one logical change per commit.
4. Open the pull request and say what it changes and why. Add a screenshot for
   UI changes.

Don't edit the `version` in `Cargo.toml`: it is a placeholder (`0.0.0-dev`)
that the release workflow replaces with the pushed tag.

## License

Glint is licensed under the GNU AGPL-3.0-or-later. By contributing you agree
that your contribution is licensed the same way.
