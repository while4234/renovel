# RENovel Web deployment

For the release bundle and claim boundaries, see
[`docs/release/README.md`](../release/README.md) and
[`docs/release/SUPPORT_MATRIX.md`](../release/SUPPORT_MATRIX.md). Copy the
placeholder values from [`web.env.example`](web.env.example) and review the
TLS reverse-proxy example in [`web.nginx.example.conf`](web.nginx.example.conf);
they contain no credentials or private deployment paths.

The Web host is a single-user service. It keeps the SQLite database, immutable
blobs, and the one-way password hash under one data directory. The browser
receives session and CSRF tokens; model catalog responses never contain provider
credentials. Encrypted configuration export returns ciphertext only. Import
decrypts the selected configuration in browser memory and sends each credential
over the authenticated HTTPS connection to the server's secure store. Use a neutral
mock provider for local checks; configure a real provider only through the
server's administrator-owned settings.

## Local loopback

From the repository root, use the installed Rust toolchain and choose a data
directory that is backed up separately from the application binary:

```powershell
$env:RENOVEL_DATA_DIR = "$pwd\.renovel-data"
$env:RENOVEL_ALLOWED_ORIGIN = "http://localhost:5173"
npm.cmd run build
cargo run -p renovel-server
```

Open the same origin through a local reverse proxy or the Vite development
proxy. The first request to `/api/auth/status` reports that initialization is
needed. Set an eight-character-or-longer management password in the browser;
the service writes only a salted password hash to
`$RENOVEL_DATA_DIR\web-auth.json`. The database is
`$RENOVEL_DATA_DIR\renovel.db` and immutable content-addressed blobs are in
`$RENOVEL_DATA_DIR\blobs`.

The default bind is `127.0.0.1:4317`. It is intentionally loopback-only. A
browser served from another local port must be listed in
`RENOVEL_ALLOWED_ORIGIN`; this is an exact origin including scheme and port.

## Same-LAN phone access

On the deployed Windows host, open the current WLAN address on port `8791`
from the same Wi-Fi network. The deployed HTTPS address is
`https://renovel.top/`. Both addresses use the same application database and
management password. The standalone deployment detects the preferred WLAN
IPv4 address at every start and updates the LAN gateway, allowed origin and
verification URL together. For example, when Windows reports `192.168.1.7`,
open `http://192.168.1.7:8791/`.

The existing `RENovel-Web-Standalone` scheduled task supervises the loopback
API, the fixed LAN gateway and the named Cloudflare Tunnel. It starts when the
Windows user signs in and reconnects the tunnel after repeated readiness failures.
To update the installed Web artifacts, stop the task and its owned processes
with `scripts/restart-web-deployment.ps1 -Action Stop`, copy the tested Web
server and UI into the provisioned deployment, and run the script with
`-Action Start`. Use `-Action Restart` when only restarting the deployment.
The launch script updates the deployed workbench HTML to link to the content
hashes of its bridge and illustration scripts. Returning browsers fetch
changes using those URLs and retain unchanged scripts in their private cache.
Verification checks the live HTML, both script checksums and authentication
on all three deployed origins. The checkout-only profile below serves
on a separate port and uses separate data.

For a source checkout, the supported LAN profile keeps the authenticated API
on the computer's loopback interface and exposes only the Vite UI on the local
network. From the repository root, load the project toolchain, build the Web
server once, and start the profile:

```powershell
. .\.codex\toolchains\env.ps1
npm.cmd run build:rust
powershell -ExecutionPolicy Bypass -File scripts\start-web-lan.ps1 -Action Start
```

The script detects the computer's preferred LAN IPv4 address, sets the exact
allowed origin for that address, and prints the URL to open on the phone (for
example `http://192.168.1.6:5173`). Windows Firewall must allow inbound TCP
5173 on the Private network profile. Stop it with:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\start-web-lan.ps1 -Action Stop
```

The LAN profile is a local-network HTTP convenience. It still requires the
Web management password, but it does not provide TLS; use the HTTPS reverse
proxy deployment below for an untrusted network or an Internet-facing host.
The native Android/desktop LAN sync screen remains separate and is not exposed
to a normal Web browser.

## HTTPS reverse proxy

Redirect HTTP to HTTPS before displaying the login form, including when a tunnel
accepts both schemes. The allowed origin remains the exact HTTPS origin; allowing
HTTP in the authentication middleware is not a substitute for a redirect. A page
opened through HTTP otherwise submits `Origin: http://...` and receives
`cross-origin request rejected`. The nginx example includes an HTTP 308 redirect.
Behind a trusted tunnel, the equivalent proxy rule can match the incoming
`X-Forwarded-Proto: http` header and redirect to the fixed configured HTTPS origin.
Do not derive the redirect destination from arbitrary request headers.

Terminate TLS at a reverse proxy and keep the Rust process on loopback. The
proxy must preserve the `Host` header and set `X-Forwarded-Proto: https` so the
session cookie receives its `Secure` attribute. For nginx:

```nginx
server {
    listen 443 ssl;
    server_name renovel.example.test;

    location / {
        proxy_pass http://127.0.0.1:4317;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-Proto https;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_buffering off;
        proxy_read_timeout 1h;
    }
}
```

Run the service with the public origin and an optional one-time setup token:

```powershell
$env:RENOVEL_DATA_DIR = "D:\data\renovel"
$env:RENOVEL_ALLOWED_ORIGIN = "https://renovel.example.test"
$env:RENOVEL_SETUP_TOKEN = "<choose-a-one-time-value>"
cargo run --release -p renovel-server
```

For a container or a private network listener, set
`RENOVEL_ALLOW_REMOTE_BIND=true` explicitly and bind a specific interface. Do
not expose the service without HTTPS and authentication. Provider URL checks
use the administrator-owned `RENOVEL_PROVIDER_HOSTS` comma-separated allow-list
and reject HTTPS redirects, IPv4/IPv6 loopback/private/link-local/metadata
addresses, and DNS answers that resolve into those ranges. A local model can
be enabled only with the explicit server setting
`RENOVEL_ALLOW_PRIVATE_DESTINATIONS=true`.

## Runtime behavior and rollback

### Configuration and credentials

The standalone Web executable stores model keys in the hosting account's OS
credential store, scoped to the canonical data-directory path. SQLite stores only
opaque references. Start the service under the same OS account with the same data
directory after upgrades. Windows uses Credential Manager; a Linux host needs an
available, unlocked Secret Service. A headless container without such a store is
not a validated credential-persistence deployment. There is no plaintext fallback.

Earlier Web builds kept keys only in memory. Keys already lost by a previous
restart cannot be recovered; re-save the key or import a configuration package.
Changing the hosting account or moving the data directory also requires credential
migration. Database backups alone do not include OS-held keys.

Both model management and prompt management expose configuration import/export.
The encrypted v3 format matches Windows and Android, carrying text/image model
settings, prompt documents, and seven default bindings. Existing v1/v2 imports
remain supported. Import assigns destination IDs and applies defaults only after
all referenced resources succeed. Same-named resources are renamed, so do not
repeat a successful import. The export password is separate from the Web login
password and is never stored by the application.

Web settings omit native version/update/install controls: deploy the server and
UI together. A 401 response returns the user to login while keeping the mounted
workbench and unsaved fields in memory. Re-login restores the form; explicitly
retry the interrupted save. Refreshing or closing the browser still loses unsaved
fields. HTTPS, mobile-layout and platform-parity evidence is documented in
[`web-parity-2026-10-30.md`](../release/web-parity-2026-10-30.md).

### Jobs and rollback

Pipeline runs and events are durable in SQLite. Closing the browser only ends
the session's event stream; the server worker continues and a later
`/api/runs/{id}` or SSE connection replays events after the supplied sequence.
On startup the runtime fences in-flight leases, marks runs interrupted, and
resumes them from the durable queue.

Before a rollback, stop new requests, keep the data directory mounted, and
check the target binary's supported schema version. Restore the previous
service version only after that check; never delete `renovel.db` or `blobs` as
part of an application rollback. Back up both together before upgrades.
