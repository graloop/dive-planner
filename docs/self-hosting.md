# Self-hosting the dive planner

`dive-planner` is a single binary (crate `crates/dive-server`) that serves the web UI and a JSON API. It needs no database, no internet access and no CDN, so it works on a home server, a Raspberry Pi or a laptop on the boat's Wi-Fi. Open it from your phone's browser at the dive site.

> Planning aid only. It is not a dive computer and does not plan decompression. Dive within your training, carry redundant gas when diving solo and follow your own instruments.

## Configuration

Everything is set with environment variables. The only command-line argument is `healthcheck` (see [Health checks](#health-checks)).

| Variable                | Default        | Meaning                                                                                                   |
| ----------------------- | -------------- | --------------------------------------------------------------------------------------------------------- |
| `DIVE_PLANNER_ADDR`     | `0.0.0.0:8080` | Address and port to listen on. Use `127.0.0.1:8080` behind a reverse proxy.                               |
| `DIVE_PLANNER_DATA`     | `./data`       | Data directory, created if missing. Holds `profile.json` and `last_import.json`.                          |
| `DIVE_PLANNER_PASSWORD` | (none)         | If set, every page and API call except `/api/health` needs HTTP Basic auth: any user name, this password. |
| `RUST_LOG`              | `info`         | Log level (`warn`, `info`, `debug`; `tower_http=debug` logs every request).                               |

The server logs a warning if it listens on a non-loopback address without a password. Anyone who can reach the port can then read and change your profile, so set a password unless the network is yours alone.

## Build from source

Needs Rust 1.85 or later (`rustup` from <https://rustup.rs>).

```sh
cargo build --release -p dive-server
./target/release/dive-planner             # http://localhost:8080
DIVE_PLANNER_PASSWORD=change-me DIVE_PLANNER_DATA=/srv/dive ./target/release/dive-planner
```

The web UI is compiled into the binary, so copying `target/release/dive-planner` to another machine of the same OS and CPU is enough. To build for a Raspberry Pi from another machine, use `cross build --release --target aarch64-unknown-linux-gnu -p dive-server`, or just build on the Pi.

## Docker

```sh
docker build -t dive-planner .
docker run -d --name dive-planner --restart unless-stopped \
  -p 8080:8080 -v dive-data:/data \
  -e DIVE_PLANNER_PASSWORD=change-me \
  dive-planner
```

Or with Compose, using the example `docker-compose.yml` in the repository root (uncomment the password line first):

```sh
docker compose up -d
```

The image is based on `gcr.io/distroless/cc-debian13`: no shell or package manager, just the two binaries (`dive-planner` and `dive`) and the C runtime. It runs as an unprivileged user (uid 10001) and keeps its data in the `/data` volume. It has a built-in `HEALTHCHECK`, so `docker ps` shows `healthy` once the server answers.

The build needs BuildKit (the default builder since Docker 23; Podman and Buildah work too). The cargo registry and `target/` are cache mounts, so rebuilding after a code change only recompiles the planner's own crates. Release binaries are built with thin LTO, one codegen unit and stripped symbols (see `[profile.release]` in `Cargo.toml`).

Because there is no shell in the image, use `docker exec -it dive-planner dive ...` to run the command-line tool, and a separate container (as in [Backups](#backups)) to look at the data volume.

## systemd

```sh
cargo build --release -p dive-server
sudo install -m 0755 target/release/dive-planner /usr/local/bin/dive-planner
sudo install -m 0644 deploy/dive-planner.service /etc/systemd/system/
sudo install -m 0600 /dev/null /etc/dive-planner.env
sudoedit /etc/dive-planner.env      # e.g. DIVE_PLANNER_PASSWORD=change-me
sudo systemctl daemon-reload
sudo systemctl enable --now dive-planner
journalctl -u dive-planner -f
```

The unit uses `DynamicUser=yes` and `StateDirectory=dive-planner`, so data lives in `/var/lib/dive-planner` (with dynamic users systemd actually stores it in `/var/lib/private/dive-planner` and links it). It is sandboxed (`ProtectSystem=strict`, no capabilities, restricted system calls). To listen on a port below 1024 directly, add `AmbientCapabilities=CAP_NET_BIND_SERVICE` and `CapabilityBoundingSet=CAP_NET_BIND_SERVICE`; a reverse proxy is usually the better option.

## Health checks

`GET /api/health` answers `{"status":"ok","version":...}` and never needs the password, so uptime monitors and container health checks work with protection on. Every other route still requires it.

`dive-planner healthcheck` asks the server configured by `DIVE_PLANNER_ADDR` for `/api/health` (on loopback when the address is `0.0.0.0` or `::`) and exits 0 if it answers 200, 1 otherwise. It needs no curl or shell, which is how the Docker image and `docker-compose.yml` check health:

```sh
DIVE_PLANNER_ADDR=0.0.0.0:8080 dive-planner healthcheck && echo up
```

## Limits and caching

- Request bodies are limited to 1 MB, except UDDF uploads (`POST /api/import/uddf`, 50 MB).
- Requests time out after 30 seconds (408), uploads after 5 minutes.
- JSON and the web UI are compressed (gzip) when the browser asks for it.
- UI files carry an `ETag` and `Cache-Control: no-cache`: browsers check for changes on every load and get an empty `304 Not Modified` until you upgrade the server.
- Saves are serialized and flushed to disk (`fsync`) before they replace the old file.

## Reverse proxy and TLS

The server speaks plain HTTP. Basic auth sends the password with every request, so if you use a password over anything other than a trusted LAN, put the planner behind a reverse proxy that terminates TLS and bind the planner to loopback (`DIVE_PLANNER_ADDR=127.0.0.1:8080`).

Caddy (automatic HTTPS for a public name):

```
dive.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

nginx:

```nginx
server {
    listen 443 ssl;
    server_name dive.example.com;
    # ssl_certificate / ssl_certificate_key ...
    client_max_body_size 50m;   # UDDF uploads
    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

You can also leave the password unset and let the proxy handle authentication. For access away from home without opening ports, a VPN such as WireGuard or Tailscale works well.

## Backups

All state is in the data directory: `profile.json` (units, SAC, gas, cylinder, limits, saved plans) and `last_import.json` (the most recent log import). Both are plain JSON written atomically (written to a temporary file, flushed to disk, then renamed), so copying them at any time is safe.

```sh
# source build
cp -a ./data ~/dive-planner-backup-$(date +%F)
# systemd
sudo cp -a /var/lib/private/dive-planner ~/dive-planner-backup-$(date +%F)
# Docker volume
docker run --rm -v dive-data:/data -v "$PWD":/backup debian:stable-slim \
  tar czf /backup/dive-planner-$(date +%F).tgz -C /data .
```

Restore by putting the files back and restarting. If `profile.json` is damaged, the server renames it to `profile.json.bad` and starts with defaults.

## Importing from Shearwater

Shearwater has no public API, so the planner cannot log in to your Shearwater account. Export a file instead:

1. Open Shearwater Cloud (desktop or web) and sync your dive computer.
2. Select the dives to learn from. Several recent dives on your usual gear give the steadiest average.
3. Choose **Export**, then **UDDF**, and save the file.
4. In the planner, open **Profile**, then **Import from Shearwater Cloud**, choose the file and press **Import**.

The planner shows each dive's depth, time, gas, cylinder, pressures and SAC, plus the average SAC. Use the buttons to copy the average SAC, a gas or a cylinder into your profile. Imported cylinders carry only their water volume (and sometimes working pressure); when the working pressure is missing it is assumed to be 3000 psi (207 bar) and can be changed under **Profile**.

From the command line:

```sh
curl -u any:change-me --data-binary @dives.uddf -H 'Content-Type: application/xml' \
  http://localhost:8080/api/import/uddf
curl -u any:change-me -H 'Content-Type: application/json' \
  -d '{"use_sac": true}' http://localhost:8080/api/import/apply
```

## API summary

| Method and path          | Purpose                                                                                       |
| ------------------------ | --------------------------------------------------------------------------------------------- |
| `GET /api/health`        | `{"status":"ok","version":...}`; never needs the password                                     |
| `GET /api/profile`       | Saved profile                                                                                 |
| `PUT /api/profile`       | Replace the profile (missing fields take defaults); 400 with `{"error":...}` if invalid       |
| `GET /api/cylinders`     | Cylinder and pony presets with water volume, working pressure and rated capacity              |
| `POST /api/plan`         | Plan a dive. Body is a `PlanInput`; fields left out come from the profile. 422 on plan errors |
| `GET /api/mod`           | `?gas=ean32&ppo2=1.4` or `?o2=32&he=0`: MOD at that ppO2 and 1.6, min depth, END at MOD       |
| `GET /api/best-mix`      | `?depth_m=30&ppo2=1.4` (or `depth_ft=`): richest nitrox for the depth                         |
| `POST /api/import/uddf`  | UDDF file as the raw body or a multipart `file` field (50 MB max)                             |
| `GET /api/import/last`   | The last import, or `null`                                                                    |
| `POST /api/import/apply` | `{"use_sac":true,"gas_index":0,"cylinder_index":0}` copies imported values into the profile   |

Example plan (30 m for 10 min then 18 m for 15 min, EAN32, AL80 filled to 3000 psi):

```sh
curl -s -H 'Content-Type: application/json' http://localhost:8080/api/plan -d '{
  "blocks": [{"depth_m": 30, "minutes": 10}, {"depth_m": 18, "minutes": 15}],
  "gas": "ean32", "cylinder": "al80", "start_pressure_bar": 206.8
}'
```

`gas` accepts a name (`air`, `ean32`, `tx18/45`) or `{"o2":0.32,"he":0}`; `cylinder` accepts a preset id (`al80`, `hp100`, `12l232`, ...) or `{"name","water_volume_l","working_pressure_bar"}`.

## Command-line tool

The same engine is available as `dive` for use over SSH. Build it with
`cargo build --release -p dive-cli`; the Docker image also ships it
(`docker exec -it <container> dive ...`).

```sh
dive plan -b 30m:10 -b 18m:15 --gas ean32 --tank al80 --fill 3000psi --sac 0.6cuft --units imperial
dive mod --gas ean32 --ppo2 1.4
dive best-mix --depth 30m
dive tanks
dive import my-dives.uddf
```

`DIVE_SAC`, `DIVE_TANK`, `DIVE_GAS`, `DIVE_FILL` and `DIVE_UNITS` set defaults for `dive plan`.
