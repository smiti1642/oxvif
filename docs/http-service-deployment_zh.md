# 長期執行 HTTP 服務

[English](http-service-deployment.md) | [繁體中文](http-service-deployment_zh.md)

`oxvif serve` 本身的說明在 [HTTP 服務指南](http-service_zh.md)。本文件寫給在伺服器上維運它的人。

| 章節 | 內容 |
| --- | --- |
| [讓其他機器連線](#讓其他機器連線) | 自己的憑證，或 reverse proxy |
| [Linux 與 systemd](#linux-與-systemd) | Unit 檔、帳號、檔案 |
| [Windows](#windows) | 工作排程器 |
| [監控](#監控) | `/healthz`、`/metrics`、日誌 |

## 讓其他機器連線

服務預設只在 `127.0.0.1` 上接受連線。能讀到連線內容的人就能讀到 token，進而讀取所有攝影機。因此，
除非連線有加密，而且你指定了 client 使用的主機名稱，否則服務拒絕在其他位址上啟動。

### 使用憑證

```sh
oxvif serve --token-file oxvif-token --listen 0.0.0.0:8787 \
  --tls-cert fullchain.pem --tls-key privkey.pem \
  --allow-host cameras.example.com
```

兩個檔案都是 PEM：憑證（包含中繼憑證），以及沒有密碼保護的私鑰。支援 TLS 1.2 和 1.3。檔案只在啟動時
讀取，憑證更新後請重新啟動服務；事件的 client 會自行重新連線。

指定其他主機名稱的請求會以狀態碼 421 拒絕。有多個名稱或位址時，重複使用 `--allow-host`。Loopback
名稱一律可用。

### 在 reverse proxy 後面

Proxy 在同一台機器時不需要任何選項，因為服務可以留在 loopback。以 nginx 為例：

```nginx
location / {
    proxy_pass http://127.0.0.1:8787;
    proxy_http_version 1.1;
    proxy_buffering off;
}
```

沒有 `proxy_buffering off` 時，事件會延遲或根本收不到。較舊的 nginx 對後端使用 HTTP 1.0，這時 client
無法分辨[整批檢查](http-service_zh.md#一次檢查多台攝影機)的回應是完整還是中斷。

nginx 會以 `proxy_pass` 的位址作為 `Host`。會轉送 client 所用名稱的 proxy（例如 Caddy），則需要以
`--allow-host` 指定該名稱。

Proxy 在另一台機器或另一個容器時：

```sh
oxvif serve --token-file oxvif-token --listen 0.0.0.0:8787 \
  --behind-tls-proxy --allow-host oxvif.internal
```

`--behind-tls-proxy` 是由你聲明：client 只能經由有加密的 proxy 連到服務，oxvif 無法驗證。Proxy 與服務
之間的連線沒有加密，請確保其他人無法使用或讀取它。

## Linux 與 systemd

Unit 檔 [`oxvif.service`](../crates/oxvif-cli/examples/http-service/oxvif.service) 以專用帳號執行服務，
除了自己的 registry 之外沒有寫入權限。伺服器通常沒有憑證庫，因此攝影機密碼來自檔案。

```sh
sudo install -m 755 oxvif /usr/local/bin/
sudo useradd --system --home-dir /var/lib/oxvif --shell /usr/sbin/nologin oxvif
sudo install -d -m 750 -o root -g oxvif /etc/oxvif /etc/oxvif/credentials
sudo install -d -m 700 -o oxvif -g oxvif /var/lib/oxvif
openssl rand -hex 32 | sudo install -m 640 -o root -g oxvif /dev/stdin /etc/oxvif/token
```

在服務使用的 registry 登錄攝影機，並儲存帳密：

```sh
sudo -u oxvif env OXVIF_CONFIG_DIR=/var/lib/oxvif oxvif device add front-door --target 192.168.1.100
echo viewer | sudo install -m 640 -o root -g oxvif /dev/stdin /etc/oxvif/credentials/device.front-door.username
sudo install -m 640 -o root -g oxvif password.txt /etc/oxvif/credentials/device.front-door
```

啟動：

```sh
sudo install -m 644 oxvif.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now oxvif
systemctl status oxvif
journalctl -u oxvif -f
```

新增攝影機或更換密碼不必重新啟動。要使用 TLS 時，把前述選項加入 `ExecStart`，並讓群組 `oxvif` 可以讀取
私鑰。

## Windows

oxvif 是一般程式，不是 Windows 服務。工作排程器可以在開機時以權限受限的 LOCAL SERVICE 帳號啟動它。
請以系統管理員身分在 PowerShell 執行以下指令，目前目錄要有 `oxvif.exe`：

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

以系統管理員身分、使用同一個 registry 登錄攝影機，並把帳密放進檔案：

```powershell
$env:OXVIF_CONFIG_DIR = "$env:ProgramData\oxvif\config"
& "$env:ProgramFiles\oxvif\oxvif.exe" device add front-door --target 192.168.1.100
Set-Content -Encoding ascii "$env:ProgramData\oxvif\credentials\device.front-door.username" viewer
Set-Content -Encoding utf8NoBOM "$env:ProgramData\oxvif\credentials\device.front-door" (Read-Host "Password")
```

`utf8NoBOM` 需要 PowerShell 7。在 Windows PowerShell 5.1，如果密碼只有 ASCII 字元，可以改用 `ascii`。

Windows 的憑證庫屬於單一使用者，所以 LOCAL SERVICE 讀不到你用 `oxvif device credential set` 儲存的密碼。
工作排程器會直接結束程式，來不及向攝影機退訂；攝影機會在一分鐘內自行取消訂閱。日誌檔會一直變大，不需要
時請在 `serve.cmd` 加上 `--quiet`。

## 監控

| 要知道什麼 | 方法 |
| --- | --- |
| 程序是否存活 | `GET /healthz`，不需要 token，不連線攝影機 |
| 攝影機是否回應 | `GET /metrics`，需要 token |
| 某個請求發生了什麼事 | 日誌中 `request_id` 與回應相同的那一行 |

`/metrics` 使用 Prometheus 的文字格式：

```yaml
scrape_configs:
  - job_name: oxvif
    scheme: https
    authorization:
      credentials_file: /etc/prometheus/oxvif-token
    static_configs:
      - targets: ["cameras.example.com:8787"]
```

| 名稱 | 意義 |
| --- | --- |
| `oxvif_http_requests_total{endpoint,status}` | 已回應的請求 |
| `oxvif_http_request_duration_seconds_sum`、`_count` `{endpoint}` | 到開始回應為止的時間 |
| `oxvif_device_requests_total{device_id,result}` | 需要攝影機的請求。`result` 是 `ok` 或 [`reason`](http-service_zh.md#回應與錯誤) |
| `oxvif_device_requests_running` | 正在使用攝影機的請求，可與 `--max-concurrent` 比較 |
| `oxvif_event_clients{device_id}` | 連線中的事件 client |
| `oxvif_event_gaps_total{device_id}` | 可能漏掉事件的次數 |
| `oxvif_info{version}` | 固定為 1 |

服務不會主動連線攝影機，所以 `oxvif_device_requests_total` 只包含有人使用的攝影機。要檢查全部，請定期
呼叫 [Group 或 View 的整批檢查](http-service_zh.md#一次檢查多台攝影機)，其中每一台都會計入。服務啟動時，
計數從 0 開始。
