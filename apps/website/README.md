# Resonance website

A Rust server with HTML templates, SQLite accounts, and ZIP storage. It serves
project downloads, a mod catalogue and the [modding tutorial](modding/src/SUMMARY.md).
The templates and site artwork are embedded in the binary. The tutorial is
a separate static mdBook served at `/modding/`.

## Development

From the repository root:

```sh
nix develop .#website
mdbook build apps/website/modding
cargo run --locked --manifest-path apps/website/Cargo.toml
```

The website has its own Cargo workspace and lockfile. Build from a checkout
that includes the shared [mod manifest parser](../../crates/formats/).
Open <http://127.0.0.1:3000>. Data lives in `apps/website/data/`.
Restart after editing templates or static files. Without Nix, install Rust,
a C compiler and mdBook 0.5.

## Write the tutorial

Edit chapters in [modding/src](modding/src/) and list them in
[SUMMARY.md](modding/src/SUMMARY.md). Keep chapters at that directory level
so they share mdBook's startup scripts. Run `mdbook serve apps/website/modding`
for a live preview, or open `apps/website/modding/book/index.html` after a
build. Leave generated files out of Git.

Build from a checkout that includes [Prism Cross](../../mods/prism-cross/)
and [the Glass Choir](../../mods/martel-chamber/). The book includes their
example code directly. Rebuild after changing those files to update the
examples. No game installation or imported assets are needed to build it.

To try the website integration, rebuild the book and restart the server.
Open <http://127.0.0.1:3000/modding/>. The server reads the generated script
hashes on startup. If the book is absent or `print.html` cannot be read,
the server redirects guide links to the chapter list on GitHub.

## Configuration

| Environment variable | Default |
| --- | --- |
| `RESONANCE_WEB_LISTEN` | `127.0.0.1:3000` |
| `RESONANCE_WEB_URL` | `http://127.0.0.1:3000` (public origin, no trailing slash) |
| `RESONANCE_WEB_DATA` | `apps/website/data` in the source tree |
| `RESONANCE_WEB_BOOK` | `apps/website/modding/book` in the source tree |
| `RESONANCE_WEB_REGISTRATION` | `false`; set `true` to allow sign-ups |
| `RESONANCE_WEB_TRUSTED_PROXIES` | Empty; comma-separated proxy IPs |
| `RESONANCE_WEB_DISK_RESERVE_MIB` | `2048` |

Use `RUST_LOG` to adjust logging.

## Deployment

Install `rsync` alongside the build tools on the Linux server. Reserve
`/opt/resonance-website/modding/` for the generated book only. The `--delete`
option removes files from that directory if the new build omits them.

Run these commands from the repository root to install the
[systemd service](deploy/resonance-website.service).

```sh
cargo build --release --locked --manifest-path apps/website/Cargo.toml
sudo useradd --system --user-group --home-dir /var/lib/resonance-website --no-create-home --shell /usr/sbin/nologin resonance-website
sudo install -D -m 0755 apps/website/target/release/resonance-website /opt/resonance-website/resonance-website
sudo install -d /opt/resonance-website/modding
mdbook build apps/website/modding &&
    sudo rsync --recursive --times --delete apps/website/modding/book/ /opt/resonance-website/modding/
sudo install -m 0644 apps/website/deploy/resonance-website.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now resonance-website
```

On upgrades, skip `useradd` and replace the last command with
`sudo systemctl restart resonance-website`. Restart even for book-only updates.
The server reads `print.html` at startup to build the book's Content Security
Policy. Check `/healthz` or `journalctl -u resonance-website`.

The service stores user data separately in `/var/lib/resonance-website`.
Back up that whole directory with the service stopped.

The service trusts local Caddy. Terminate HTTPS there and overwrite the client-IP
header used for login rate limiting:

```caddyfile
resonance-project.net {
    reverse_proxy 127.0.0.1:3000 {
        header_up X-Resonance-Client-IP {client_ip}
    }
}
```

Behind a CDN, configure Caddy's trusted proxy ranges and `trusted_proxies_strict`
so `{client_ip}` resolves to the visitor. Change the public URL in the service for another domain.

## Administration

Create the first administrator on the server:

```sh
systemd-ask-password "Admin password (10–128 bytes):" | sudo -u resonance-website env RESONANCE_WEB_DATA=/var/lib/resonance-website /opt/resonance-website/resonance-website create-admin USERNAME
```

Sign in and use `/admin` to approve upload access and releases, set account limits,
manage administrators, or remove mods. The CLI also supports `list-accounts`,
`grant-admin USERNAME`, and `revoke-admin USERNAME`. There is no password recovery.

Authors upload ZIPs and can resume interrupted uploads by reselecting the file.
Defaults are 64 MiB per ZIP, 256 MiB expanded, 512 MiB stored, and 2048 MiB uploaded
per day. Administrators change these directly on the account form.

Place [`mod.jsonc`](../../mods/prism-cross/mod.jsonc) (at most 64 KiB) and
`README.md` at the ZIP root. Use a unique manifest `name` and keep it across
releases. The submitted version must match `version` exactly and increase
with each release. The tested Resonance version must satisfy `resonance`.

The server checks ZIP integrity, package paths and the manifest before
submitting a release for review. It rejects symbolic links, nested mods,
old `.json` metadata, duplicate names, case conflicts, file/directory
conflicts and multiple loose files defining the same media member. It never extracts files or renders the README or its
images. Public descriptions come from the upload form.

The public JSON endpoints `/api/v1/mods` and `/api/v1/mods/{id}` expose
the mod's stable `name` alongside its website `id`. Each release has a
compatibility requirement (`resonance`) and a tested version
(`resonance_version`). Older releases without manifest data have a null
requirement. The mod's name stays null until a release with a manifest
is approved. Download ZIPs from `/api/v1/releases/{id}/download`.

## Checks

```sh
cargo fmt --manifest-path apps/website/Cargo.toml --check
cargo test --locked --manifest-path apps/website/Cargo.toml
```
