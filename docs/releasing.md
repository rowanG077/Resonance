# Publishing a release

**Pushing a `release/vX.Y.Z` branch to this repository enables automatic
publication.** A release PR can publish its head commit before merge. Fork PRs,
ordinary PRs and pushes to `main` only run checks.

## Prepare locally

From the repository root, enter `nix develop`. Replace `X.Y.Z` with three numbers
without leading zeroes.

```sh
version=X.Y.Z
git switch -c "release/v$version"
```

Set `version` under `[workspace.package]` in `Cargo.toml` to the same `X.Y.Z`.
Check that each [changelog entry](../changelog/README.md) links to its PR.

```sh
cargo update --offline --workspace
qlog check --all
qlog collect --version "$version" --insert CHANGELOG.md --delete
qlog clean
python3 tools/ci/release_notes.py "v$version"
git diff -- Cargo.toml Cargo.lock CHANGELOG.md changelog
```

Review the printed release notes and diff. CI requires one nonempty section for
this version and no pending entries. Add any late changes and PR links directly
to that section. When ready to publish, run

```sh
git add Cargo.toml Cargo.lock CHANGELOG.md changelog
git commit -m "Release version $version"
git push -u origin "release/v$version"
```

## Check CI and recover a failed release

Follow [**Test and release**](../.github/workflows/build.yml) on the open release
PR, or on the push if there is no PR. After all four platforms and crash checks
pass, CI tags the tested commit, uploads the archives, symbols, installation
guide and checksums, then publishes the draft. Keep the matching `-symbols`
archives for [crash analysis](crash-debugging.md).

- If a build fails, fix the branch and push again.
- If publication stops after creating the tag or draft, choose **Re-run failed jobs**
  on the same commit. CI resumes the draft, replaces incomplete uploads
  and leaves published releases untouched.
- Manual runs only test by default. To resume publication manually, select the
  release branch and enable `publish_release`.
- If the tag points to another commit, use a new version. CI refuses to move tags.
