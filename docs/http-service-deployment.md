# Running the HTTP service permanently

[English](http-service-deployment.md) | [繁體中文](http-service-deployment_zh.md)

The [HTTP service guide](http-service.md) explains `oxvif serve` itself. This one
is for the person who runs it on a server.

| Section | Contents |
| --- | --- |
| [Access from other machines](#access-from-other-machines) | Own certificate or reverse proxy |
| [Linux with systemd](#linux-with-systemd) | Unit file, account, files |
| [Windows](#windows) | Task Scheduler |
| [Monitoring](#monitoring) | `/healthz`, `/metrics`, log |

## Access from other machines

By default the service listens on `127.0.0.1` only. Everyone who can read the
connection can read the token, and with it every camera. The service therefore
refuses to start on another address unless the connections are encrypted, and
unless you name the host that clients use.

### With a certificate

```sh
oxvif serve --token-file oxvif-token --listen 0.0.0.0:8787 \
  --tls-cert fullchain.pem --tls-key privkey.pem \
  --allow-host cameras.example.com
```

Both files are PEM: the certificate with its intermediate certificates, and the
key without a passphrase. TLS 1.2 and 1.3 are supported. The files are read at
startup, so restart the service after a renewal; event clients reconnect by
themselves.

Requests that name another host are refused with status 421. Repeat
`--allow-host` for more names or addresses. Loopback names always work.

### Behind a reverse proxy

A proxy on the same machine needs no option, because the service can stay on
loopback. For nginx:

```nginx
location / {
    proxy_pass http://127.0.0.1:8787;
    proxy_http_version 1.1;
    proxy_buffering off;
}
```

Without `proxy_buffering off`, events arrive late or not at all. With HTTP 1.0,
which older versions of nginx use, a client cannot tell a complete answer of a
[Group check](http-service.md#many-cameras-at-once) from an interrupted one.

nginx sends the address from `proxy_pass` as `Host`. A proxy that passes on the
name the client used, such as Caddy, needs `--allow-host` with this name.

If the proxy runs on another machine or in another container:

```sh
oxvif serve --token-file oxvif-token --listen 0.0.0.0:8787 \
  --behind-tls-proxy --allow-host oxvif.internal
```

`--behind-tls-proxy` is your statement that clients reach the service only through
a proxy that encrypts; oxvif cannot check it. The connection between the proxy and
the service is not encrypted. Make sure that nobody else can use or read it.

## Linux with systemd

The unit file [`oxvif.service`](../crates/oxvif-cli/examples/http-service/oxvif.service)
runs the service under an account of its own, without write access to anything but
its registry. A server usually has no credential store, so camera passwords come
from files.

```sh
sudo install -m 755 oxvif /usr/local/bin/
sudo useradd --system --home-dir /var/lib/oxvif --shell /usr/sbin/nologin oxvif
sudo install -d -m 750 -o root -g oxvif /etc/oxvif /etc/oxvif/credentials
sudo install -d -m 700 -o oxvif -g oxvif /var/lib/oxvif
openssl rand -hex 32 | sudo install -m 640 -o root -g oxvif /dev/stdin /etc/oxvif/token
```

Register a camera in the registry of the service, and store its login:

```sh
sudo -u oxvif env OXVIF_CONFIG_DIR=/var/lib/oxvif oxvif device add front-door --target 192.168.1.100
echo viewer | sudo install -m 640 -o root -g oxvif /dev/stdin /etc/oxvif/credentials/device.front-door.username
sudo install -m 640 -o root -g oxvif password.txt /etc/oxvif/credentials/device.front-door
```

Start it:

```sh
sudo install -m 644 oxvif.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now oxvif
systemctl status oxvif
journalctl -u oxvif -f
```

New cameras and passwords need no restart. For TLS, add the options from above to
`ExecStart` and let the group `oxvif` read the key.

## Windows

oxvif is a normal program, not a Windows service. Task Scheduler can start it with
the computer, under the restricted account LOCAL SERVICE. Run these commands in
PowerShell as administrator, with `oxvif.exe` in the current directory:

```powershell
$program = "$env:ProgramFiles\oxvif"
$data = "$env:ProgramData\oxvif"
New-Item -ItemType Directory -Force $program, "$data\config", "$data\credentials" | Out-Null
Copy-Item oxvif.exe $program

# SYSTEM and administrators: full access. LOCAL SERVICE: change. Nobody else.
icacls $data /inheritance:r /grant "*S-1-5-18:(OI)(CI)F" "*S-1-5-32-544:(OI)(CI)F" "*S-1-5-19:(OI)(CI)M"

$bytes = [byte[]]::new(32)
[Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
[BitConverter]::ToString($bytes).Replace("-", "") | Set-Content -Encoding ascii "$data\token"

@'
@echo off
set "OXVIF_CONFIG_DIR=%ProgramData%\oxvif\config"
"%ProgramFiles%\oxvif\oxvif.exe" serve --token-file "%ProgramData%\oxvif\token" --credentials-dir "%ProgramData%\oxvif\credentials" 2>> "%ProgramData%\oxvif\oxvif.log"
'@ | Set-Content -Encoding ascii "$program\serve.cmd"

$settings = @{
    ExecutionTimeLimit = [TimeSpan]::Zero
    RestartCount = 999
    RestartInterval = New-TimeSpan -Minutes 1
    AllowStartIfOnBatteries = $true
    DontStopIfGoingOnBatteries = $true
}
Register-ScheduledTask -TaskName oxvif `
    -Action (New-ScheduledTaskAction -Execute "$program\serve.cmd") `
    -Trigger (New-ScheduledTaskTrigger -AtStartup) `
    -Settings (New-ScheduledTaskSettingsSet @settings) `
    -Principal (New-ScheduledTaskPrincipal -UserId "S-1-5-19" -LogonType ServiceAccount)
Start-ScheduledTask oxvif
```

Register cameras as administrator with the same registry, and put the logins into
files:

```powershell
$env:OXVIF_CONFIG_DIR = "$env:ProgramData\oxvif\config"
& "$env:ProgramFiles\oxvif\oxvif.exe" device add front-door --target 192.168.1.100
Set-Content -Encoding ascii "$env:ProgramData\oxvif\credentials\device.front-door.username" viewer
Set-Content -Encoding utf8NoBOM "$env:ProgramData\oxvif\credentials\device.front-door" (Read-Host "Password")
```

`utf8NoBOM` needs PowerShell 7. In Windows PowerShell 5.1 use `ascii`, if the
password has ASCII characters only.

The Windows credential store belongs to one user, so LOCAL SERVICE cannot read
passwords that you saved with `oxvif device credential set`. Task Scheduler ends
the program without letting it unsubscribe from the cameras; they drop the
subscriptions by themselves within a minute. The log file grows without a limit:
add `--quiet` to `serve.cmd` if you do not need it.

## Monitoring

| What | How |
| --- | --- |
| Is the process alive? | `GET /healthz`, without a token. It does not contact cameras. |
| Do the cameras answer? | `GET /metrics`, with the token |
| What happened to one request? | The log line with the `request_id` of the answer |

`/metrics` has the text format of Prometheus:

```yaml
scrape_configs:
  - job_name: oxvif
    scheme: https
    authorization:
      credentials_file: /etc/prometheus/oxvif-token
    static_configs:
      - targets: ["cameras.example.com:8787"]
```

| Name | Meaning |
| --- | --- |
| `oxvif_http_requests_total{endpoint,status}` | Answered requests |
| `oxvif_http_request_duration_seconds_sum`, `_count` `{endpoint}` | Time until the answer started |
| `oxvif_device_requests_total{device_id,result}` | Requests that needed a camera. `result` is `ok` or a [`reason`](http-service.md#answers-and-errors). |
| `oxvif_device_requests_running` | Requests that use a camera now; compare with `--max-concurrent` |
| `oxvif_event_clients{device_id}` | Connected event clients |
| `oxvif_event_gaps_total{device_id}` | Times that events may have been missed |
| `oxvif_info{version}` | Always 1 |

The service does not contact cameras by itself, so `oxvif_device_requests_total`
only shows cameras that somebody uses. To check all of them, call a
[Group or View check](http-service.md#many-cameras-at-once) at intervals; every
camera in it is counted. The counters start at 0 when the service starts.
