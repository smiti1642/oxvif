# HTTP 服務

[English](http-service.md) | [繁體中文](http-service_zh.md)

`oxvif serve` 把已登錄在 oxvif CLI 的攝影機，以 HTTP/JSON 提供給其他程式使用。適用於
不是用 Rust 寫的後端，以及需要模擬攝影機的測試套件。

服務只讀取攝影機，不會修改設定，也不轉送影像：呼叫端取得 RTSP 位址後，自行連線到攝影機。

| 章節 | 內容 |
| --- | --- |
| [快速開始](#快速開始) | Token、啟動、第一個請求 |
| [端點](#端點) | 可以讀取的內容 |
| [回應與錯誤](#回應與錯誤) | 外層格式、狀態碼、`reason` |
| [一次檢查多台攝影機](#一次檢查多台攝影機) | Group 或 View 的健康狀態 |
| [事件](#事件) | Server-sent events、缺口、重新連線 |
| [產生 client](#產生-client) | OpenAPI 文件與測過的產生器 |
| [攝影機憑證](#攝影機憑證) | 憑證庫或 secret 目錄 |
| [限制](#限制) | 並行數、session、錯誤密碼 |
| [模擬攝影機](#模擬攝影機) | 測試用的 `--mock` |
| [由測試控制](#由測試控制) | 重設、準備狀態、讓請求失敗、檢查請求 |
| [執行](#執行) | 就緒訊息、日誌、停止、其他機器 |
| [由其他程式啟動](#由其他程式啟動) | 以標準輸入傳入攝影機與停止要求 |
| [安全邊界](#安全邊界) | 保護了什麼、沒有保護什麼 |

## 快速開始

服務需要一個 token，至少 16 個可見的 ASCII 字元，放在檔案裡。知道 token 的程式可以讀取所有
已登錄的攝影機，因此檔案只應讓執行服務的帳號讀取。

```sh
openssl rand -hex 32 > oxvif-token
chmod 600 oxvif-token
oxvif device add front-door --target 192.168.1.100
oxvif device credential set front-door --username viewer --password-stdin
oxvif serve --token-file oxvif-token
```

在另一個終端機執行：

```sh
curl -H "Authorization: Bearer $(cat oxvif-token)" http://127.0.0.1:8787/v1/devices/front-door/info
```

裝置以登錄時的 ID 指定。沒有任何端點接受位址，因此無法借用服務連到其他主機。用 CLI 新增裝置、
修改位址或密碼後，下一個請求就會使用新值，不必重新啟動。

## 端點

| `GET` | 回應 |
| --- | --- |
| `/healthz` | 程序是否回應。唯一不需要 token 的端點，不連線攝影機。 |
| `/openapi.json` | 這個版本的契約。 |
| `/metrics` | 給[監控系統](http-service-deployment_zh.md#監控)的計數。 |
| `/v1/devices` | 已登錄的攝影機，不連線。 |
| `/v1/devices/{id}` | 一台已登錄的攝影機，不連線。 |
| `/v1/devices/{id}/info` | 廠商、型號、韌體、序號。 |
| `/v1/devices/{id}/capabilities` | 攝影機提供的 ONVIF 服務。 |
| `/v1/devices/{id}/profiles` | Media profile 與設定的影像參數。 |
| `/v1/devices/{id}/stream-uri?profile=TOKEN` | 單一 profile 的 RTSP 位址，不含帳密。 |
| `/v1/devices/{id}/snapshot?profile=TOKEN` | 單一 profile 的靜態影像：JPEG、PNG 或 BMP。 |
| `/v1/devices/{id}/health` | 與 `oxvif health` 相同的檢查。 |
| `/v1/devices/{id}/events` | 即時[事件](#事件)。 |
| `/v1/groups/{id}/health` | 檢查 [Group 裡的每一台攝影機](#一次檢查多台攝影機)。 |
| `/v1/views/{id}/health` | 同上，對象是 View。 |

`profile` 必填。多鏡頭攝影機在沒有指定 profile 時會以第一個鏡頭回答，而回應內容看不出來。

服務會逐台選擇 Media1 或 Media2；`--media-service media1` 或 `media2` 可讓所有裝置固定使用一種。

## 回應與錯誤

```json
{
  "ok": true,
  "data": { "manufacturer": "…", "model": "…" },
  "warnings": [],
  "meta": { "request_id": "5f…-12", "device_id": "front-door", "elapsed_ms": 84 }
}
```

Snapshot 的內容就是影像本身。錯誤一律是 JSON：

```json
{
  "ok": false,
  "error": {
    "code": "DEVICE_CONNECTION_FAILED",
    "message": "…",
    "reason": "device_auth_rejected",
    "retryable": false
  },
  "meta": { "request_id": "5f…-13", "device_id": "front-door", "elapsed_ms": 61 }
}
```

沒有值的欄位會省略，不會是 `null`。在 `/v1` 之內可能新增欄位、`code` 和 `reason`，client 必須
能接受不認得的值；破壞性變更會使用新的路徑前綴。

| 狀態碼 | `reason` | 由誰處理 |
| --- | --- | --- |
| 400、404、405 | | 呼叫端：參數、裝置 ID、profile token 或 method。 |
| 401 | | 呼叫端：缺少服務 token，或 token 錯誤。 |
| 421 | | 呼叫端：`Host` 標頭不是 loopback 名稱，也不在 `--allow-host` 裡。 |
| 502 | `device_auth_rejected` | 攝影機拒絕儲存的帳密，與服務 token 無關。 |
| 502 | `device_fault` | 攝影機回 SOAP Fault，`error.fault` 是它的代碼。 |
| 502 | `device_response_invalid` | 攝影機回了無法使用的內容。 |
| 502 | `device_unreachable` | 連不上攝影機。 |
| 504 | `device_timeout` | 攝影機沒有在時限內回應。 |
| 503 | `busy` | 請求太多，等 `Retry-After` 之後再試。 |
| 503 | `credential_unavailable` | 維運人員：儲存的密碼無法讀取。 |

`retryable` 表示不做任何更改、稍後重送是否可能成功。健康檢查有項目失敗不是錯誤：回應仍是 200，
內容為 `healthy: false`。

## 一次檢查多台攝影機

`/v1/groups/{id}/health` 檢查 Group 的每個成員，`/v1/views/{id}/health` 檢查 View 目前選到的每一台。
Group 和 View 以 CLI 管理，見 [CLI 指南](oxvif-cli_zh.md)。

```sh
curl -N -H "Authorization: Bearer $(cat oxvif-token)" http://127.0.0.1:8787/v1/groups/outside/health
```

```text
{"ok":true,"data":{"healthy":true,…},"warnings":[],"meta":{"request_id":"5f…-20","device_id":"front-door","elapsed_ms":740}}
{"ok":false,"error":{"code":"DEVICE_CONNECTION_FAILED","reason":"device_unreachable",…},"meta":{"request_id":"5f…-20","device_id":"yard","elapsed_ms":10022}}
```

每台攝影機一行，先完成的先送出。每一行的內容與 `/v1/devices/{id}/health` 的回應相同，因此一台失敗不影響
其他台。只要找得到 Group，狀態碼就是 200。

回應正常結束才算完整。連線在這之前中斷時，HTTP 函式庫會回報錯誤；`curl` 的結束碼是 18。

這些檢查會排隊等待，不會以 `busy` 失敗。它們合計最多使用 `--max-concurrent` 的一半，其他請求仍能得到
回應。

## 事件

`/v1/devices/{id}/events` 是持續開啟的 server-sent events 串流：

```sh
curl -N -H "Authorization: Bearer $(cat oxvif-token)" http://127.0.0.1:8787/v1/devices/front-door/events
```

```text
id: 5f…-41
event: notification
data: {"delivery":"live","topic":"tns1:VideoSource/MotionAlarm","utc_time":"2026-12-22T08:00:00Z","source":[…],"data":[{"kind":"simple","name":"IsMotion","value":"true"}],…}
```

| `event` | 意義 |
| --- | --- |
| `notification` | 攝影機回報的內容。`delivery` 平常是 `live`；中斷之後也可能是 `recovered`（攝影機保留的較早事件）或 `snapshot`（目前狀態）。 |
| `event_gap` | 從這裡開始，事件可能遺漏或重複。先前由事件推得的狀態應視為過期。原因在 `reason`。 |
| `event_resumed` | 缺口之後，事件恢復送達。 |

攝影機只允許少數訂閱，因此同一台攝影機的所有 client 共用一個。第一個 client 連線時建立訂閱，最後一個
離開約五秒後結束。無法建立時，回應與其他端點一樣是錯誤。

連線中斷時，把最後收到的 `id` 放在 `Last-Event-ID` 標頭重新連線，串流會從下一筆繼續。如果服務已經
不認得這個 ID（服務重新啟動過，或之後已超過 512 筆或 1 MiB 的事件），串流會先送一筆 `event_gap`，
再送仍保留的事件。

攝影機停止回應時，只要還有 client 連線，服務就會持續重試，間隔最長一分鐘。沒有事件時，每 15 秒會送
一行冒號；超過這個時間沒有收到任何內容，表示連線已經斷了。讀得太慢的 client 會被中斷，不影響其他
client。等待事件不計入[限制](#限制)。

ONVIF 不保證事件的順序，也不保證送達。不可漏掉的動作，不要只靠這個串流觸發。

## 產生 client

`/openapi.json` 是 OpenAPI 3.0.3，發布的壓縮檔與套件也附有
`schema/oxvif-service-v1.openapi.json`。以下產生器都實際執行過，產出的程式也編譯並對服務呼叫過：

| 產生器 | 結果 |
| --- | --- |
| openapi-generator 7.28.0，Python | 型別、錯誤分支、影像都正常。 |
| openapi-generator 7.28.0，C# | 型別、錯誤分支、影像都正常。 |
| NSwag 14.8.0，C# | 加上 `/GenerateOptionalPropertiesAsNullable:true` 後正常；沒有加時，省略的數字會變成 `0`。 |

產生器通常不會替 snapshot 的三種影像格式各產生一種型別，內容都是檔案或 stream。產生器完全不支援事件
串流，讀取方式見下面的程式。整批檢查的回應和圖片一樣是檔案或串流，請逐行讀取。

不使用產生器、只用標準函式庫的完整程式：
[Python](../crates/oxvif-cli/examples/http-service/python) 與
[C#](../crates/oxvif-cli/examples/http-service/csharp)。

## 攝影機憑證

服務預設和 CLI 一樣，從作業系統的憑證庫讀取密碼。多數伺服器沒有已解鎖的 Secret Service，這時可以
指定一個由其他工具管理的目錄：

```sh
oxvif serve --token-file oxvif-token --credentials-dir /run/oxvif-credentials
```

| 檔案 | 內容 |
| --- | --- |
| `device.ID` | 這個登錄 ID 的裝置密碼。 |
| `device.ID.username` | 使用者名稱。只有 registry 沒有這台裝置的帳號時才需要。 |
| `profile.ID` | 裝置所使用的 credential profile 的密碼。 |

每個檔案只放一個值，結尾的換行會忽略。這個格式可以直接搭配 systemd credentials，或掛載到容器的
secret。oxvif 只讀取這個目錄，而且每個請求都重新讀取，更換密碼不必重新啟動。檔案是否安全取決於
它的權限：oxvif 不加密，也不檢查。沒有指定這個選項時，不會退回使用檔案。

`OXVIF_USERNAME` 和 `OXVIF_PASSWORD` 對服務沒有作用，否則它們會被送到每一台沒有自己帳密的攝影機。

## 限制

| 限制 | 預設 | 選項 |
| --- | --- | --- |
| 同時對一台攝影機的請求 | 2 | `--max-per-device`（1–16） |
| 同時對所有攝影機的請求 | 32 | `--max-concurrent`（1–256） |
| 等待多久後回 `busy` | 5 秒 | |
| 與攝影機的每一個步驟 | 10 秒 | `--timeout` |
| 連線數 | 512 | |
| 沒有送出請求的連線 | 75 秒 | |

每台 2 個是假設值，尚未以實機校準。攝影機在負載下出錯時請調低。

對一台攝影機的第一個請求會建立 session，之後的請求共用它，最長五分鐘。攝影機在幾次錯誤密碼後會
鎖定帳號，因此被拒絕的帳密先停用一分鐘，之後最長 15 分鐘；改了密碼則立即使用。

`--timeout` 是每個步驟的時限：建立 session、讀取、下載影像。三者都需要的請求可能更久。

## 模擬攝影機

`--mock` 啟動 TOML 檔案裡的攝影機，並以它們取代已登錄的裝置。不會開啟你的 registry 和憑證庫。

```toml
schema_version = 1

[[devices]]
id = "front-door"

[[devices]]
id = "yard"
model = "Dome 2"
```

```sh
oxvif serve --mock cameras.toml --token-file oxvif-token --listen 127.0.0.1:0
```

檔案沒有指定埠時會使用空閒的埠，所以多個測試可以同時執行。檔案格式，以及如何讓 VMS 使用這些模擬
攝影機，見 [Mock Fleet 指南](mock-fleet_zh.md)。

## 由測試控制

使用 `--mock` 時，任何語言的測試套件都可以準備攝影機的狀態、讓請求失敗，並檢查受測程式送出了什麼。
受測程式自行連線到攝影機，位址是 `/v1/devices/{id}` 的 `target`。
用瀏覽器開啟該位址的主機與連接埠，會看到這台攝影機的[設定頁面](mock-server_zh.md#104-設定頁面僅-mock-server)，
可以手動調整。

| 請求 | 作用 |
| --- | --- |
| `POST /v1/mock/reset` | 所有攝影機回到啟動時的狀態，並清除注入的錯誤、請求紀錄、訂閱和帳密停用。 |
| `GET /v1/mock/devices/{id}/state` | 攝影機的完整狀態。 |
| `PUT /v1/mock/devices/{id}/state` | 更換狀態，相當於攝影機以新狀態重新開機。 |
| `POST /v1/mock/devices/{id}/faults` | 下一個 SOAP action 以 `action` 結尾的請求會失敗，只生效一次。 |
| `DELETE /v1/mock/devices/{id}/faults` | 清除尚未用掉的錯誤。 |
| `POST /v1/mock/devices/{id}/digital-inputs/{token}` | `{"state": "active"}`、`"inactive"` 或 `"pulse"`；攝影機會送出事件。 |
| `GET /v1/mock/devices/{id}/requests` | 收到的 SOAP 請求，由舊到新。 |
| `DELETE /v1/mock/devices/{id}/requests` | 清除請求紀錄。 |

每個測試開始前先呼叫 `reset`。要更改攝影機時，先讀取狀態，修改後再送回：

```sh
AUTH="Authorization: Bearer $(cat oxvif-token)"
curl -X POST -H "$AUTH" http://127.0.0.1:8787/v1/mock/reset
curl -H "$AUTH" -H "Content-Type: application/json" \
  -d '{"action": "GetProfiles", "code": "ter:NotAuthorized", "reason": "Injected"}' \
  http://127.0.0.1:8787/v1/mock/devices/yard/faults
```

`PUT` 也接受 `state_file` 的 TOML，標頭為 `Content-Type: application/toml`；省略的欄位使用出廠值。
**狀態內容是這個 oxvif 版本的內部模型，任何版本都可能改變**，不像 `/v1` 的其他部分。請把準備好的
狀態和測試放在一起，並固定 oxvif 的版本。

每台攝影機保留最近 1000 筆請求，最多 8 MiB；`dropped` 是已捨棄的筆數。密碼摘要和 nonce 會遮罩。
服務自己送給攝影機的請求也會記錄。

沒有 `--mock` 時，這些路徑不存在。模擬攝影機不檢查帳密，要測試登入被拒時，請注入
`ter:NotAuthorized`。
[`mock_service.py`](../crates/oxvif-cli/examples/http-service/python/mock_service.py) 為 Python 的
`unittest` 包裝了上述功能，使用方式見
[`test_your_client.py`](../crates/oxvif-cli/examples/http-service/python/test_your_client.py)。

## 執行

服務可以接受請求時，會在標準輸出印出一行：

```json
{"event":"ready","mode":"gateway","url":"http://127.0.0.1:8787","version":"0.19.0"}
```

使用埠 0 時，從這一行的 `url` 取得實際位址。啟動失敗時，錯誤以 `--output` 選擇的格式輸出，結束碼
與 CLI 相同。

標準錯誤輸出每個請求一行 JSON，加上 `--quiet` 可關閉：

```json
{"unix_ms":1798000000000,"request_id":"5f…-13","method":"GET","endpoint":"/v1/devices/{id}/info","device_id":"front-door","status":502,"elapsed_ms":61,"reason":"device_auth_rejected"}
```

Ctrl+C 或 SIGTERM 會停止服務：結束事件串流、向攝影機退訂，並給進行中的請求十秒完成。

要隨伺服器啟動、讓其他機器連線，或監控服務，見[長期執行 HTTP 服務](http-service-deployment_zh.md)。

## 由其他程式啟動

自己有攝影機清單的程式（例如桌面應用程式）可以把服務當成子程序啟動，並直接交給它要提供的攝影機。
使用者的 registry 和憑證庫不會被開啟，密碼也不會寫入任何檔案。

```sh
oxvif serve --token-file oxvif-token --cameras-stdin --control-stdin
```

使用 `--cameras-stdin` 時，標準輸入的第一行是一份 JSON 文件：

```json
{"schema_version": 1, "devices": [{"id": "front-door", "name": "Front door", "target": "192.168.1.100", "username": "viewer", "password": "…"}, {"id": "yard", "target": "https://192.168.1.101/onvif/device_service"}]}
```

| 欄位 | 意義 |
| --- | --- |
| `id` | 服務路徑裡使用的 ID：小寫字母、數字、`-` 和 `_`。 |
| `target` | 攝影機位址，格式與 `oxvif device add --target` 相同。URL 裡含帳密時會被拒絕。 |
| `name` | 顯示名稱，可省略。 |
| `username`、`password` | 攝影機的帳密，可省略，但必須同時提供。 |

一份文件可以有 1 到 1024 台裝置，最大 4 MiB。服務會等待這份文件十秒。文件被拒絕時，服務以錯誤結束；
錯誤訊息會指出是哪一台、什麼原因，但不會重複位址或密碼。服務執行期間無法更換攝影機，要更換請用新的
文件重新啟動。

使用 `--control-stdin` 時，標準輸入收到一行 `stop` 或結束時，服務也會停止。這樣服務不會在啟動它的程式
結束後繼續執行，在 Windows 上也能正常停止（沒有主控台的程序收不到 Ctrl+C）。停止最多需要十秒。這個選項
也適用於已登錄的攝影機和模擬攝影機。

支援這兩個選項的執行檔，會在 `oxvif describe --grammar --output json` 裡把這個指令標示為
`"hosted_service": "serve_stdin_v1"`。

## 安全邊界

- 服務預設只在 loopback 位址上接受連線。同一台機器上的其他程式和網頁也連得到，因此一律需要 token、檢查
  `Host` 標頭，而且不送 CORS 標頭。
- 沒有[加密](http-service-deployment_zh.md#讓其他機器連線)時，拒絕在其他位址上接受連線。
  `--behind-tls-proxy` 是維運人員的聲明，oxvif 無法驗證。
- Token 以固定時間比較，只接受 `Authorization` 標頭；query 參數會留在各種日誌裡。
- 攝影機 URI 裡的帳號和密碼會移除。如果攝影機把機密放在位址的路徑或 query 裡，呼叫端仍會看到。
- 回應和日誌不含密碼與 token。日誌記錄登錄的 ID，不記錄位址。
- 沒有使用者或角色：token 可以存取所有已登錄的攝影機。
- 被強制終止的 `--mock` 程序會在系統暫存目錄留下一個小的 `oxvif-mock-*` 目錄，裡面沒有機密。
- 被強制終止的 `--cameras-stdin` 程序會在同一處留下 `oxvif-serve-*` 目錄，裡面有攝影機的名稱、位址和
  使用者名稱，但沒有密碼。
