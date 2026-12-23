# oxvif HTTP 服務模式計畫

2026-12-22 依 `develop` 的 `eeb88d4`（0.19.0）走訪。**狀態：H0 至 H5 都已完成
並驗證，尚未發布。** 剩下的見[發布前要確認的事](#發布前要確認的事)。

## 目標

讓不寫 Rust 的程式也能用 oxvif。做法是在現有的 `oxvif` 執行檔加上常駐服務，提供兩種
**互斥**的模式：

| 模式 | 指令 | 對象 | 做什麼 |
| --- | --- | --- | --- |
| Gateway | `oxvif serve` | 不想自己實作 ONVIF 的應用程式 | 呼叫端用 HTTP／JSON 讀取已登錄的真實攝影機，ONVIF 由 oxvif 處理 |
| 測試裝置 | `oxvif serve --mock fleet.toml` | 自己就是 ONVIF client 的產品，以及要試用 gateway 的人 | 啟動 mock fleet，gateway 只看得到這些 mock；另有測試用的控制端點 |

兩種模式不能同時開。測試控制端點和真實攝影機若共用一個服務，設定錯一次就可能把測試
功能開在正式環境上。

使用方式見 [HTTP 服務指南](../http-service_zh.md)和[部署指南](../http-service-deployment_zh.md)。

## 現況：哪些能重用，哪些要先改

CLI 的應用層本來就和終端分開，這是本計畫可行的主要理由。

| 元件 | 走訪結果 | 對服務的意義 |
| --- | --- | --- |
| [`Application::execute`](../../crates/oxvif-cli/src/application.rs#L272)、[`with_stores`](../../crates/oxvif-cli/src/application.rs#L100) | 接受型別化的請求，回傳型別化的結果，不依賴命令列參數。registry 和憑證庫都能替換。 | **可重用。** `--mock` 用暫存 registry 和記憶體憑證庫，完全不碰使用者的資料。 |
| [`DeviceDiagnostic.result`](../../crates/oxvif-cli/src/contract.rs#L724) | 型別是 `serde_json::Value`。[envelope schema](../../crates/oxvif-cli/schema/oxvif-envelope.schema.json) 只描述了 `diagnose`、`media.snapshot-save`、`config.export`、`config.diff` 的 `result`；capabilities、profiles、stream URI、PTZ 和 health 都沒有。 | **要先改。** 直接拿來產生 OpenAPI，SDK 裡這些結果只會是無型別的物件。 |
| [`execute_diagnostic`](../../crates/oxvif-cli/src/application.rs#L1618) | 每次呼叫都重建 session：可能先讀時鐘，再讀 `GetCapabilities`，多數裝置還要讀 `GetServices`，最後才是真正的請求。 | **要先改。** 取得 session 和使用 session 必須拆開，服務才能重用連線。 |
| [`device_operation_failed`](../../crates/oxvif-cli/src/error.rs#L264) | 逾時、連不上、密碼錯誤、SOAP Fault 都是 `DEVICE_CONNECTION_FAILED`，差別只在訊息文字和 `retryable`。 | **要先改。** HTTP 呼叫端需要穩定的原因代碼。 |
| [已存裝置的憑證解析](../../crates/oxvif-cli/src/application.rs#L1159) | 裝置沒有設定憑證時，會改用 `OXVIF_USERNAME`／`OXVIF_PASSWORD`。 | **服務要停用。** 單次 CLI 可以接受；常駐服務會把同一組密碼送給每一台沒設憑證的裝置。 |
| [`RegistryStore`](../../crates/oxvif-cli/src/registry.rs#L1243)、[`CredentialStore`](../../crates/oxvif-cli/src/credential.rs#L8) | 都是同步 I/O；寫入 registry 時持有檔案鎖。 | 在 `spawn_blocking` 裡呼叫。 |
| [`watch_events`](../../crates/oxvif-cli/src/event_watch.rs#L108) | 上限 60 分鐘，一次呼叫開一個攝影機訂閱，整個生命週期最多恢復 [2 次](../../src/events/managed.rs#L63)。 | 不適合常駐。改用函式庫的 [`managed_events_recovering`](../../src/events/managed.rs#L486)，它不受這個次數限制，並回報 gap。 |
| [事件的 JSON 投影](../../crates/oxvif-cli/src/watch_output.rs#L180) | JSONL 的 `event_notification`、`event_gap` 都已有 schema。 | **可重用**，搬到應用層共用。 |
| [`snapshot::fetch`](../../src/health/snapshot.rs#L165) | 直接回傳圖片位元組和 MIME type。限制同主機、16 MiB、不跟隨 redirect，錯誤有型別化分類。 | **可重用。** |
| [`FleetBuilder`](../../src/mock/fleet.rs#L44)、[mock 控制端點](../../src/mock/server.rs#L225) | 已有單次 SOAP Fault 注入和數位輸入觸發。fleet 的設定檔解析寫在 example 裡，沒有隨執行檔發布。 | 設定檔解析要搬進 CLI；`/admin/*` 維持相容。 |

## 架構

```text
crates/oxvif-cli/src/
  main.rs ──────┐
  serve/ ───────┼──> 應用層（Application、共用的裝置讀取）──> oxvif 函式庫
    router、auth│
    session pool│
    event hub   │
    openapi     ┘
```

1. **`serve` 只能透過應用層做事。** CLI 和 HTTP 執行同一段裝置讀取程式，不寫第二份
   實作。[CLI 計畫](oxvif-cli-plan.md)對未來的 MCP adapter 也是同樣要求，H1 的整理兩邊都用得到。
2. **服務放在 `oxvif-cli`，不放進 `oxvif` 函式庫。** 這符合 [Metamorph 的 D6](metamorph.md#1-locked-decisions)：
   控制介面只在執行檔裡，函式庫維持 headless。
3. **`serve` 模組只使用 CLI crate 的應用層**（`Application`、`device_read`、`device_failure`），不解析
   CLI 的輸出。其中 `device_read` 只在 crate 內可見，日後若要拆成獨立 crate，要先公開它。

## HTTP 契約

### 端點

| 端點 | 內容 | 階段 |
| --- | --- | --- |
| `GET /healthz` | 服務是否存活。不需 token，不含任何裝置資訊 | H2 |
| `GET /openapi.json` | 目前版本的 OpenAPI 文件 | H2 |
| `GET /v1/devices`、`GET /v1/devices/{id}` | registry 內容，不連線 | H2 |
| `GET /v1/devices/{id}/info` | 廠牌、型號、韌體、序號 | H2 |
| `GET /v1/devices/{id}/capabilities` | 裝置提供的服務與能力 | H2 |
| `GET /v1/devices/{id}/profiles` | media profiles，註明來自 Media1 或 Media2 | H2 |
| `GET /v1/devices/{id}/stream-uri?profile=TOKEN` | RTSP URI，已移除帳密 | H2 |
| `GET /v1/devices/{id}/snapshot?profile=TOKEN` | 圖片位元組 | H2 |
| `GET /v1/devices/{id}/health` | 健康檢查的摘要與各項結果 | H2 |
| `GET /v1/devices/{id}/events` | SSE 事件串流 | H3 |
| `/v1/mock/...` | 見 [H4](#h4--mock-控制端點)；只在 `--mock` 模式註冊 | H4 |
| `GET /v1/groups/{id}/health`、`GET /v1/views/{id}/health`、`GET /metrics` | 整批健康檢查與監控指標 | H5 |

- **`profile` 必填。** 多鏡頭裝置在沒有 token 時會回答預設鏡頭的資料，而且看不出錯。
- `profile` 放在 query 而不放在路徑：token 是裝置自訂的字串，可能含 `/`，部分 reverse
  proxy 會改寫路徑裡的 `%2F`。
- 沒有「轉送任意 SOAP」的端點，那等於把各家裝置的差異丟回給呼叫端。

### 回應格式

- 外層欄位沿用 CLI 的名稱和意義：成功是 `ok`、`data`、`warnings`、`meta`，失敗是 `ok`、`error`、
  `meta`。`error` 保留 `code`、`message`、`retryable`，另加 `reason`。
- **不標 `schema_version: "3"`。** 那份 schema 描述的是 CLI stdout，且不允許多餘欄位。HTTP
  契約以路徑的 `/v1` 為版本，可新增欄位；刪除、改名或改變意義要進 `/v2`。
- 每個端點的 `data` 都有自己的型別，另外定義，不直接序列化函式庫的 struct。oxvif 還在 0.x，
  函式庫改欄位不應連帶改變 HTTP 契約。
- 裝置資料不含使用者名稱、憑證參照和憑證來源，只回 `has_credentials`。

### 錯誤對應

HTTP 狀態碼表示服務有沒有完成這次請求。健康檢查跑完但有項目失敗，仍是 200。

| 情況 | HTTP | `reason` |
| --- | --- | --- |
| 參數錯誤 | 400 | — |
| 服務的 token 缺少或錯誤 | 401 | — |
| 裝置不在 registry | 404 | — |
| 超過服務的並行上限 | 503 加 `Retry-After` | `busy` |
| 找不到或讀不到裝置憑證 | 503 | `credential_unavailable` |
| 攝影機拒絕帳密 | 502 | `device_auth_rejected` |
| 攝影機回 SOAP Fault | 502 | `device_fault`，附 fault code 和 subcode |
| 回應無法解析 | 502 | `device_response_invalid` |
| 連不上攝影機或 TLS 失敗 | 502 | `device_unreachable` |
| 攝影機逾時 | 504 | `device_timeout` |

攝影機拒絕帳密時**不能**回 401 或 403，否則呼叫端會以為是自己的 API token 有問題。

`reason` 由新的內部分類提供，不加到公開的 `AppError`：它的欄位全部公開，加欄位會破壞
現有使用者，CLI 的 error schema 也不接受新欄位。

## 連線與並行

- **Session 重用。** 每次請求都重新讀 registry 和憑證，和快取中的 session 比對位址、帳號、
  密碼與認證模式，有任何不同就重建。使用者用 CLI 改了密碼，服務不需要重啟。
- **時鐘偏移會過期。** Session 只在建立時[讀一次裝置時鐘](../../src/session.rs#L201)，
  長期持有會讓 WS-Security 時間戳逐漸失準。Session 要有存活上限；認證失敗時重建一次再試。
- **避免鎖住攝影機帳號。** 重建後仍被拒絕，就在一段時間內直接回錯誤，不再送出密碼；憑證
  一有變更立即解除。
- **同一台同時只建立一個 session**，其他請求等同一個結果。
- **並行上限**：每台裝置一個、整個服務一個。每台的預設值先設 2，這是暫定值，沒有實機
  數據支持，可由使用者調整。事件的長輪詢不計入。

## 事件串流（H3）

- 每台裝置只開一個攝影機訂閱，由服務分送給所有 SSE 連線。最後一個連線離開後保留一小段
  時間，再關閉訂閱。
- 訂閱由服務的背景工作持有，不屬於任何一個 HTTP 請求。直接丟棄訂閱物件只會中止本機工作，
  [不會向攝影機送出 unsubscribe](../../src/events/managed.rs#L286)，所以一定要走 `close`。
- SSE 的 `id` 是「服務啟動識別＋序號」。重連帶 `Last-Event-ID` 時，從有上限的緩衝補送；
  補不齊或服務重啟過，就先送 `event_gap`，不假裝連續。
- 函式庫遇到無法恢復的錯誤仍會結束訂閱。只要還有 SSE 連線，服務就以遞增間隔重新訂閱，並送出
  `event_gap`。
- 讀取太慢的連線由服務中斷，不拖累其他連線，也不影響攝影機訂閱。
- 停止服務時，先停止接受新請求，再關閉所有訂閱，每個都有時限。

## 安全

| 風險 | 做法 |
| --- | --- |
| 同一台電腦上的其他程式和瀏覽器都連得到本機埠 | 綁本機也必須有 token；檢查 `Host`，擋 DNS rebinding；不送 CORS 標頭 |
| Token 外洩 | 只從 `--token-file` 讀；不接受命令列參數或 query；固定時間比較；不寫入日誌 |
| 服務被當成進入攝影機網段的跳板 | 只能用已登錄的裝置 ID，沒有任何端點接受 URL 或 IP；H2 沒有修改 registry 的端點 |
| 服務意外對外開放 | 非 loopback 位址必須有憑證，或聲明 TLS 由 proxy 處理，而且要用 `--allow-host` 指定名稱；缺一項就拒絕啟動 |
| 密碼誤送其他裝置 | 停用環境變數憑證的自動套用，見[現況](#現況哪些能重用哪些要先改) |
| 回應或日誌含機密 | URI 一律移除帳密；日誌只記裝置 ID、端點、狀態、耗時和 `reason` |

**限制要寫進使用文件**：服務不轉送影像。呼叫端拿到的 RTSP URI 不含帳密，要播放仍需自己
持有攝影機帳密，也要能直接連到攝影機。

### 無桌面環境的憑證

沒有可用 Secret Service 的 Linux 主機會回 `CREDENTIAL_UNAVAILABLE`，而伺服器大多是這種環境。
H2 增加唯讀的 `--credentials-dir DIR`：一個檔案放一個密碼，由外部工具管理，oxvif 不寫入也不
建立。這可以直接對應 [systemd credentials](https://systemd.io/CREDENTIALS/) 或掛載的 secret。

現有的憑證參照是 `device/{id}` 和 `profile/{id}`，不能直接當檔名；ID 本身只允許
`[a-z0-9_-]`，因此對應成 `device.{id}` 和 `profile.{id}` 不會衝突。

## 實作階段

每個階段各自提交、可單獨驗收。勾選時附上實際查證過的 `path:line` 或 commit。

### H0 — 契約試做

不發布，目的是在寫正式程式前先排除最大的不確定。

- [x] 為 `devices`、`profiles`、`stream-uri` 寫出 OpenAPI 文件和假回應，另加 `snapshot` 測試
      二進位回應。
- [x] 用文件**實際產生** C# 和 Python client，編譯並呼叫假回應，確認 `data` 有具體型別、
      錯誤可以依 `reason` 分支。
- [x] 依結果決定 OpenAPI 3.1 或 3.0，並記下測過的產生器與版本。
- [x] 確認[決定事項](#決定事項)的 D1 與 D2。

**結果（2026-12-22）：採用 OpenAPI 3.0.3。**

| 產生器 | 3.0.3 | 3.1.0 |
| --- | --- | --- |
| openapi-generator 7.28.0，Python | 型別、錯誤分支、圖片都正確 | 自行標示為 beta；圖片回應拿到 `None` |
| openapi-generator 7.28.0，C#（net9.0） | 編譯並呼叫成功；未測圖片 | 可產生；自行標示為 beta，未編譯 |
| NSwag 14.8.0，C#（net9.0） | 型別、錯誤分支、圖片都正確 | 圖片回應固定回 `default`，拿不到內容 |

3.1 的差別在二進位回應的標準寫法（空的 media type），兩套產生器都沒有讀出內容。契約因此遵守
以下規則：

- 選用欄位沒有值時**直接省略**，不回 `null`，不需要 nullable 型別。
- 只有封閉的值才用 `enum`，例如 `media1`／`media2`。`code`、`reason` 是一般字串，已知值寫在
  說明裡：產生的 client 遇到 enum 以外的值會直接失敗，之後就無法新增。
- 每個錯誤狀態碼都明確列出，產生的 client 才會把錯誤內容解析成型別。
- NSwag 預設把省略的整數變成 `0`。使用文件要寫明加上 `/GenerateOptionalPropertiesAsNullable:true`。

### H1 — 應用層整理

CLI 的輸出、結束碼和 JSON schema 都不變。

- [x] 把 `execute_diagnostic` 拆成「取得 session」和「用 session 讀取」，CLI 和服務共用後者
      （[`device_read.rs`](../../crates/oxvif-cli/src/device_read.rs)）。
- [x] 讀取結果改為型別化，CLI 在輸出前才轉成 `Value`。
- [x] 新增裝置錯誤的內部分類，涵蓋[錯誤對應](#錯誤對應)的每一種 `reason`
      （[`device_failure.rs`](../../crates/oxvif-cli/src/device_failure.rs)）。
- [x] 憑證解析可停用環境變數；CLI 維持預設啟用。
- [x] 事件 JSON 投影移到應用層。

**驗收**：既有 CLI 測試和 schema 驗證不改預期值就通過。每種 `reason` 都有一個測試，fixture 的
fault code 和訊息各不相同；改掉 fixture 後測試要在斷言處失敗。

**結果**：既有 CLI 測試全數通過，沒有改動任何預期值。五種由攝影機造成的 `reason` 都有測試；
`busy` 和 `credential_unavailable` 由服務本身產生，和停用環境變數一起在 H2 測試。

### H2 — 唯讀 gateway

- [x] `oxvif serve`：`--listen`、`--token-file`、`--credentials-dir`、`--mock`。`--listen` 可用埠 0；
      就緒後在 stdout 印出一行含實際 URL 的 JSON，供測試程式讀取。
- [x] 上表 H2 的端點與 `/openapi.json`。
- [x] Session 重用、並行上限、認證失敗後的暫停。
- [x] `--mock` 啟動 fleet；fleet 設定檔解析從 example 移到 CLI（`serve/fleet.rs`），example 移除。
      ID 遵守 registry 的規則，不符時拒絕啟動並指出是哪一台；埠可以省略或設為 0，測試才能平行執行。
- [x] `describe`、command grammar、Agent guide、shell completion、man page 納入 `serve`；中英文
      CLI 指南和 `support.md` 同步。
- [x] C# 和 Python 的最小範例，並在 CI 對 `--mock` 執行。

**驗收**

- 兩個 profile 的 stream URI 和 snapshot 不同，分別查詢得到各自的結果；省略 `profile` 得到 400。
- 連續兩次讀取只建立一次 session；用 CLI 改位址或密碼後，下一次請求使用新值。
- 錯誤密碼連續請求多次，mock 收到的認證嘗試不超過上限。
- 沒有憑證的裝置在設有 `OXVIF_PASSWORD` 時，mock 收不到任何憑證。
- 缺 token、錯 token、`Host` 不符、非 loopback 綁定全部被拒絕。
- 所有回應和日誌都不含密碼、token 和 URI 帳密。
- `--mock` 模式下，使用者的 registry 檔案內容和憑證庫都沒有變動。
- `/openapi.json` 和實際路由一致：每個路由都有文件，每個文件端點都可呼叫，實際回應通過 schema。
- 記錄執行檔增加的大小；MSRV 1.88、五個平台的封裝和 SBOM 檢查通過。

**結果（2026-12-22）**：除下列兩項外全部通過，測試在
[`tests/service/`](../../crates/oxvif-cli/tests/service)。每項保護都曾刻意弄壞一次，確認對應測試會失敗。

- 執行檔大小在 H5 完成後一次量測，見[執行檔大小](#執行檔大小)。
- 五個平台的封裝和 SBOM 要等推送後由 CI 和 release staging 執行；本機只驗證了 Windows 與 MSRV 1.88。

實作時多發現兩件事，都已處理：

- 有些攝影機把 `wsse:FailedAuthentication` 放在 SOAP Fault 的主代碼，原本的判斷只看 subcode 和文字，
  會漏掉並繼續送出錯誤密碼。
- 無桌面主機連使用者名稱都無法登錄，因此 `--credentials-dir` 另接受 `device.{id}.username`。

用正式契約對執行中的服務重跑三套產生器，型別、錯誤和圖片都正確，包含 H0 沒測到的
openapi-generator C# 圖片。

### H3 — 事件串流

- [x] 每台裝置共用一個訂閱的 event hub、SSE 端點、`Last-Event-ID` 補送和 gap（`serve/events.rs`）。
- [x] 有時限的關閉流程：先結束串流並退訂，每台最多 5 秒。

**驗收**：兩個 SSE 連線時 mock 只有一個訂閱；慢速連線被中斷時另一個不漏事件；攝影機斷線恢復後
收到 `event_gap`；服務停止後 mock 收到 unsubscribe。

**結果（2026-12-22）**：全部通過，測試在
[`tests/service/events.rs`](../../crates/oxvif-cli/tests/service/events.rs)。慢速連線以單元測試驗證：一個測
佇列滿時只移除落後的 client，另一個測對方 30 秒不收資料時中斷 TCP 連線（`serve/listener.rs`）；沒有用真實
socket 塞滿 1024 筆事件。兩種語言的範例都實際跑過，包括服務重啟後自動重連並收到 `event_gap`。

與原設計的差異：裝置在 registry 裡改了位址或帳密時，既有串流會收到 `event_gap`（`device_changed`）並改用
新設定；裝置移除時串流結束。最慢 10 秒後反映。

### H4 — mock 控制端點

目標是讓非 Rust 的測試套件不必自己寫 Rust 啟動程式。這類測試常見的需求有四種：

| 需求 | 現況 | 本階段 |
| --- | --- | --- |
| 設定裝置身分、profiles 等初始狀態 | fleet 的 `state_file` 可用，但執行中不能更換 | 可在執行中更換單一裝置的狀態，或全部重設為啟動時的狀態 |
| 讓下一次呼叫失敗 | 已有單次 SOAP Fault 注入 | 納入 `/v1/mock`，加上 token |
| 斷言 client 送了什麼 | 沒有 | 可查詢與清除請求紀錄；密碼摘要和 nonce 先遮罩 |
| 讓回應缺少某個欄位，模擬不完整的裝置 | 沒有 | **不在本階段**。會和 [backlog F05](post-0.17-backlog.md) 的注入設計重疊，另行決定 |

- [x] `POST /v1/mock/reset`（`serve/control.rs`）
- [x] `GET`／`PUT /v1/mock/devices/{id}/state`：內容與 `state_file` 相同。這個格式隨 oxvif 版本改變，
      文件要寫明不受 `/v1` 相容性承諾保護。
- [x] `POST`／`DELETE /v1/mock/devices/{id}/faults`
- [x] `POST /v1/mock/devices/{id}/digital-inputs/{token}`
- [x] `GET`／`DELETE /v1/mock/devices/{id}/requests`

Fleet 成員在執行中增減、persona 切換和 clone 載入仍屬 [Metamorph M4](metamorph.md)，不在本階段。

**驗收**：非 Rust 範例測試依序完成「重設、設定狀態、注入錯誤、連線、檢查請求紀錄」，兩個測試之間
沒有殘留狀態；gateway 模式下所有 `/v1/mock` 路徑都是 404。

**結果（2026-12-22）**：全部通過。非 Rust 範例是
[`test_your_client.py`](../../crates/oxvif-cli/examples/http-service/python/test_your_client.py)，在三個平台的
CI 執行；服務端測試在 [`tests/service/control.rs`](../../crates/oxvif-cli/tests/service/control.rs)。

與原設計的差異：

- 多了 `GET …/state`。沒有它，測試只能提供整份狀態，無法只改一個欄位。
- `PUT …/state` 接受 JSON 和 TOML，因為多數測試語言內建的是 JSON。
- `reset` 也會清除服務對錯誤帳密的暫停，否則前一個測試注入的 `ter:NotAuthorized` 會影響下一個測試。

### H5 — 部署與維運

- [x] 對外綁定：內建 TLS，或明確宣告由 reverse proxy 終止 TLS；兩者都沒有就拒絕啟動
      （`serve/access.rs`、`serve/listener.rs`）。
- [x] systemd unit 範例與 Windows 常駐方式（[部署指南](../http-service-deployment_zh.md)）。
- [x] Group／View 的整批健康檢查，逐台輸出，允許部分成功；和單台請求共用全域並行上限
      （`serve/batch.rs`）。
- [x] `/metrics`。標籤只用裝置 ID 和固定代碼，不放位址或錯誤文字（`serve/metrics.rs`）。

**結果（2026-12-22）**：全部通過，測試在
[`tests/service/deployment.rs`](../../crates/oxvif-cli/tests/service/deployment.rs) 和兩個模組的單元測試。
15 項保護都曾刻意弄壞一次，確認對應測試會失敗。CLI crate 的全部測試另外在 Linux（WSL2）通過。

- **實際跑過**：指南中的 nginx 設定（事件即時送達、中斷的整批檢查看得出來）、TLS 1.2／1.3 與拒絕 1.1、
  有事件串流時以 SIGTERM 停止、Windows 啟動腳本。
- **只檢查過寫法**：systemd unit 以 `systemd-analyze verify` 檢查，排程工作只建立物件而沒有註冊。兩者都
  需要管理員權限，沒有真的安裝成常駐服務。
- 用三套產生器的 client 讀整批檢查時，發現契約原本把它標成一般字串，三套都讀不了。已改為二進位，並加上
  測試。

設計上的選擇：

- 整批檢查以 NDJSON 逐行輸出，每行就是單台檢查的回應。合計最多用掉全域並行上限的一半，其他請求才不會
  因為一次大批檢查而全部得到 `busy`。
- 憑證更新後要重新啟動服務，沒有做自動重新載入。
- Windows 用工作排程器，沒有做成 Windows 服務。工作排程器會直接結束程式，來不及退訂。

## 不在範圍內

- 任何攝影機寫入，包括 PTZ 移動。要等 [CLI 計畫 Stage 4](oxvif-cli-plan.md) 的寫入安全模型。
- 影像轉送、轉碼，以及透過 API 觸發網路掃描。
- 瀏覽器前端、WebSocket、多使用者和角色權限。

## 決定事項

2026-12-22 由維護者定案。

| # | 問題 | 決定 |
| --- | --- | --- |
| D1 | `serve` 放在現有的 MIT CLI crate，還是獨立 crate？ | 放在 CLI crate，沿用現有的發布管道、registry 和憑證庫。 |
| D2 | 是否接受 `--credentials-dir`？ | 接受，但必須明確指定、唯讀。`support.md` 目前承諾「no plaintext fallback」，要改寫成「不會自動退回明文；可明確指定由外部管理的 secret 目錄」。 |
| D3 | H3 和 H4 誰先做？ | 兩者都做，順序為 H3、H4。 |
| D4 | 並行上限要不要先用實機校準？ | 這一輪不測。預設值維持 2 並可調整，使用文件寫明尚未以實機校準。 |

## 發布前要確認的事

- [x] 五個平台的建置、封裝和 SBOM：2026-12-22 推送 `f684aa5` 後，release staging（run 51050543108）的
      五個平台建置、Homebrew 與 APT 安裝測試都通過；CI 在 `59dbc0e` 通過 27 項。
- [ ] 每台攝影機 2 個並行請求是否合理。目前沒有實機數據，使用文件已寫明。
- [ ] systemd 和 Windows 的常駐安裝各實際做一次，需要管理員權限。

發布後把本文件移到 `docs/done/`。

## H5 之後的追加：由其他程式啟動

2026-12-23 追加，讓桌面應用程式（例如 OxDM）把服務當成子程序使用：

- `--cameras-stdin`：標準輸入的第一行是一份 JSON，列出要提供的攝影機和帳密。服務使用暫存 registry，
  密碼只放在記憶體，不開啟使用者的 registry 和憑證庫。上限 1024 台、4 MiB，等待十秒。
- `--control-stdin`：標準輸入收到 `stop` 或結束時停止，和 `events watch` 相同。啟動它的程式結束時，
  服務也會跟著結束；Windows 上沒有主控台的子程序也能正常停止。
- `describe --grammar` 以 `hosted_service: "serve_stdin_v1"` 標示這份契約，供啟動端檢查。

不做的事：執行期間更換攝影機（重新啟動即可）、由標準輸入傳入 token、Group 和 View。使用方式見
[HTTP 服務指南](../http-service_zh.md#由其他程式啟動)。

## 執行檔大小

2026-12-22 在 Windows x64 以 `cargo build --release --locked` 量測：

| 版本 | 執行檔 | ZIP |
| --- | --- | --- |
| `eeb88d4`，沒有服務 | 14.4 MB | 5.3 MB |
| `9990217`，H5 完成 | 20.6 MB | 7.3 MB |
| 增加 | 6.2 MB（44%） | 2.0 MB（37%） |

增加的部分包含 HTTP 伺服器、mock 攝影機和 TLS 伺服器端。
