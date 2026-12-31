# oxvif Mock ONVIF 裝置參考

[English](mock-server.md) | **繁體中文**

本文件完整說明 `oxvif::mock`：程序內 [`MockTransport`] 與繫結連接埠的 [`MockServer`]，包括 mock 的回應內容、狀態儲存方式、可調整項目，以及未納入模型的行為。

本文件所述行為均可對照具名的原始碼 symbol 驗證。若某項行為是刻意簡化，而非真實度聲明，文件會明確指出。未記錄的遺漏視為錯誤；已記錄的限制則屬設計決策。

- **適用對象**：oxvif 測試、下游 Rust crate，或連線至實體連接埠的非 Rust ONVIF client，例如 Frigate、ODM、gSOAP 或 C++ conformance suite。
- **版本**：0.19.0；新增 35 個 client 操作的路由（0.18.x 對這些操作回應 `Not implemented`），部分 fixture 數量也有變動。
  詳見[版本變更](https://github.com/smiti1642/oxvif/blob/v0.19.0/docs/releases/0.19.0_zh.md#mock)。
- **Feature flag**：程序內 transport 使用 `mock`，HTTP server 使用 `mock-server`。本 crate 不啟用任何 default feature；若未選用其中一項，以下 API 不會編譯。

## 快速導覽

| 章節 | 說明 |
| --- | --- |
| [1. 快速開始](#1-快速開始) | 啟動程序內或 HTTP mock |
| [1.4. 網路限制](#14-本機端點與探索限制) | 本機 HTTP 端點與 WS-Discovery 的差異 |
| [1.5. 影像](#15-影像僅-mock-server) | 設定檔的影像在哪個位址、畫面上有什麼 |
| [2. 請求路由](#2-請求路由) | path、service URL 與 namespace 的分派方式 |
| [3. Envelope 與 namespace 契約](#3-envelope-與-namespace-契約) | mock 保證的 SOAP/XML 結構 |
| [4. 驗證](#4-驗證) | 已建模的驗證行為 |
| [5. 狀態模型](#5-狀態模型) | 服務之間共用的可變狀態 |
| [6. 預載 fixture](#6-預載-fixture) | 初始的裝置、媒體、PTZ、音訊與錄影資料 |
| [6.2.1 Source configuration 契約](#621-source-configuration-契約) | 原子寫入、sensor options 與模型限制 |
| [6.2.2 Encoder configuration 契約](#622-encoder-configuration-契約) | 設定、小數幀率與 Media1 限制 |
| [7. 操作參考](#7-操作參考) | stateful、static 與不支援的操作 |
| [8. 實作範例](#8-實作範例) | 代表性請求與回應 |
| [9. 錯誤模型](#9-錯誤模型) | SOAP fault 結構與代碼 |
| [10. Fault injection 與控制 endpoint](#10-fault-injection-與控制-endpoint) | 強制產生 transport 或 protocol failure |
| [11. 調整裝置](#11-調整裝置) | 自訂狀態與 responder |
| [12. 保證範圍](#12-保證範圍與對應測試) | 各項真實度聲明的驗證測試 |
| [13. 已知限制](#13-已知限制) | 刻意簡化或尚未實作的項目 |
| [13.5. Acknowledgment-only 政策](#135-明確的-acknowledgment-only-政策) | 如何逐項啟用僅確認收件、不宣稱效果的回應 |
| [14. 擴充 mock](#14-擴充-mock) | 安全新增行為的方式 |

---

## 1. 快速開始

### 1.1 程序內 transport（`feature = "mock"`）

此模式不使用 socket 或 `axum`，除 client 已使用的 runtime 外也不需要其他 runtime。它是速度最快的路徑，也是 oxvif 單元測試採用的方式。

```rust
use std::sync::Arc;
use oxvif::{OnvifClient, mock::MockTransport};

let client = OnvifClient::new("http://mock")
    .with_transport(Arc::new(MockTransport::new()));
let info = client.get_device_info().await?;
assert_eq!(info.manufacturer, "oxvif-mock");
```

`MockTransport` 的 clone 成本低，且所有 clone 共用同一份裝置狀態與 fault queue（`src/mock/transport.rs`）。

### 1.2 繫結連接埠的 HTTP server（`feature = "mock-server"`）

當測試、其他 process 或非 Rust client 需要實際 endpoint 時，請使用真實 TCP listener。

```rust
use oxvif::mock::MockServer;

let server = MockServer::start().await?;          // ephemeral 127.0.0.1 port
let client = oxvif::OnvifClient::new(server.device_url());
```

Server 在背景 task 中執行，並於 `MockServer` 被 drop 時關閉，因此必須在使用期間保留該 binding。`MockServer::start()` 繫結 `127.0.0.1:0`；固定連接埠可使用 `MockServer::builder().port(8080)`（`src/mock/server.rs`）。

### 1.3 Builder 選項

| 方法 | 預設值 | 作用 |
|---|---|---|
| `.port(u16)` | `0`（ephemeral） | 要繫結的 TCP port |
| `.rtsp_port(u16)` | `0`（ephemeral） | 提供影像的 RTSP server 所用的 TCP port，見 [§1.5](#15-影像僅-mock-server) |
| `.video_file(path)` | 無（使用測試圖） | 以 MP4 或 MOV 檔的影像軌作為每個設定檔的串流，見 [§1.5](#15-影像僅-mock-server) |
| `.bind_ip(Ipv4Addr)` | `127.0.0.1` | HTTP 介面；LAN 存取會暴露測試／控制端點 |
| `.advertise_ip(Ipv4Addr)` | 明確繫結位址 | URL 使用的本機位址；wildcard 繫結時必填 |
| `.initial_state(DeviceState)` | factory default | 設定完整初始裝置 |
| `.on_change(ChangeHook)` | 無 | 每次 mutation 後觸發，可供持久化；server 本身不存取檔案系統 |
| `.enforce_auth(bool)` | `false` | ONVIF 請求要求 WS-Security `PasswordDigest`，RTSP 要求 Digest 登入 |
| `.record_requests(bool)` | `false` | 保留最近的請求，見 [§10.3](#103-請求紀錄) |
| `.discoverable(Vec<String>)` | 關閉 | 使用指定 scope，於 UDP `3702` 回應 WS-Discovery `Probe` |
| `.replay(FixtureStore)` | 無 | 提供錄製的攝影機 clone；需要 `metamorph` feature |

`.discoverable()` 採 best-effort：若 `:3702` 因連接埠占用或 CI sandbox 而無法繫結，
HTTP server 仍會啟動，但不可被探索。這些獨立 server 不共用 listener；另外的
`FleetBuilder::discoverable` 路徑使用共用 responder，探索啟動失敗會使整體啟動失敗。

### 1.4 本機端點與探索限制

`MockServer` 預設繫結 `127.0.0.1`，僅設定 `.port(...)` 或 `.discoverable(...)`
不會改變位址。自 0.17.0 起，正式版本提供明確的 `.bind_ip(...)` 與 `.advertise_ip(...)`
設定；LAN 存取須刻意啟用，其他電腦收到 loopback URL 不代表可以存取該端點。

- `mock_server` 範例**未啟用 WS-Discovery**。請在同一台電腦，使用輸出的裝置 URL
  直接連線。執行多個 instance 時，須使用不同連接埠及**不同的 `--config` 狀態檔**。
- `Fleet` 建立獨立 HTTP server 與裝置狀態；除非選用 `FleetBuilder::discoverable`，
  否則不啟用探索。可用 `Fleet::device_urls()` 直接連線，並等待 `Fleet::shutdown()`
  完成清理。`mock_fleet` 範例查詢五台裝置後即結束，
  不是持續運行的探索服務。
- `DiscoveryResponder::spawn` 僅公告呼叫者提供的裝置，不會建立或對外開放 HTTP
  服務；呼叫者須確保 XAddr 可由預期的 client 存取。
- 單台 Probe filter 僅比對 type 的 local name，忽略 Scopes。共用的
  `DiscoveryResponder::spawn_many` 路徑檢查 qualified type 並拒絕 scope 篩選，
  未實作完整 scope 比對或 Hello／Bye／Resolve。自動測試涵蓋 loopback unicast，
  不代表原生 multicast／VMS 已驗收。

長駐多台設定、明確 LAN 設定、啟動失敗清理及安全限制，請參閱
[Mock Fleet 指南](mock-fleet_zh.md)。`oxvif serve --mock` 不強制認證，也不回寫設定或狀態檔。

### 1.5 影像（僅 `mock-server`）

`MockServer` 另外在自己的連接埠上提供 RTSP（`MockServer::rtsp_port()`，可用
`.rtsp_port(...)` 指定）。Media1 與 Media2 的 `GetStreamUri` 會回傳各設定檔在該處的位址：

```text
rtsp://127.0.0.1:<RTSP 連接埠>/mock/stream/<ProfileToken>
```

任何 RTSP 播放器都能開啟，`oxvif::stream_probe` 也可以。畫面是一張測試圖：色條、
主機名稱、設定檔的名稱與 token、尺寸與張數、UTC 時鐘、畫面計數器，以及每張畫面
移動一格的方塊。因此從畫面就能看出開啟的是哪一路串流，也看得出畫面凍結或延遲。

串流跟隨該設定檔的 video encoder configuration：

| 設定 | 對串流的影響 |
|---|---|
| `Resolution` | 畫面尺寸。播放中變更時，串流會以新的 parameter set 與關鍵畫面接續。 |
| `FrameRateLimit` | 每秒張數，限制在 1 到 60 之間。 |
| `GovLength` | 兩張關鍵畫面之間的張數。 |
| `Encoding` | **沒有影響。**畫面一律是 H.264（Constrained Baseline）。設定值維持寫入的內容，畫面上會標示，例如 `set to H265, sent as H.264`。 |
| `BitrateLimit`、`Quality`、`Profile` | 沒有影響。 |

每條播放中的連線各有自己的畫面與編碼狀態，因此都從關鍵畫面開始。畫面只有單色
區塊與少量文字，所以不需要真正的編碼器也能維持很小的資料量：預設的 1920x1080、
每秒 25 張、每 25 張一張關鍵畫面時，一路串流約 2 Mbit/s。

#### 以影片檔取代測試圖

`.video_file(path)` 讓每個有串流的設定檔都播放檔案中的影像軌：

```rust
use oxvif::mock::MockServer;

let camera = MockServer::builder()
    .video_file("street.mp4")
    .start()
    .await?;
```

`mock_server` 範例以 `--video <file>` 接受同一個檔案。

檔案須為 MP4 或 MOV，第一條影像軌須為 H.264（`avc1`、`avc3`）或 H.265（`hvc1`、
`hev1`）。影像軌依儲存的內容原樣送出，不解碼也不重新編碼，因此：

- 尺寸、張數、位元率、編碼格式與關鍵畫面都以檔案為準。video encoder configuration
  不會套用到檔案上，其回應也不會改變：`GetVideoEncoderConfiguration` 仍回報設定的值。
  若需要設定與串流一致的攝影機，請依檔案內容設定 encoder configuration 的初始值。
- 每位觀看者都從檔案開頭收看，播完後再從頭播放，RTP timestamp 在接續處保持連續。
  `PAUSE` 之後再 `PLAY` 同樣從頭播放。
- 畫面依檔案記錄的間隔送出，每個 RTP timestamp 代表該畫面的顯示時間。儲存順序與
  顯示順序不同的檔案（含 B 畫面）可正常播放。
- session description 提供檔案中的 parameter set，串流在每張關鍵畫面之前重送一次。
- 聲音與其他軌道不送出。

檔案在 server 啟動時讀取；無法播放時，`start()` 回傳錯誤，訊息包含檔名與原因。
播放期間仍持續從檔案讀取畫面，因此檔案必須留在原處。讀不到下一張畫面的串流會結束；
檔案已不存在時，`PLAY` 得到 `500 Internal Server Error`。

無法播放的檔案：

- 分段（fragmented）檔案，其畫面記錄在 `moof` box。以 ffmpeg 這類工具複製一次
  （`ffmpeg -i in.mp4 -c copy out.mp4`）即可得到非分段檔案。
- H.264 與 H.265 以外的編碼格式。錯誤訊息會指出該軌道的編碼格式；這類檔案須先重新編碼。
- 加密的軌道。
- 索引超過 128 MiB、畫面超過 4,194,304 張，或單張畫面超過 16 MiB。

不套用 edit list：影像軌從第一張關鍵畫面播放到最後一張畫面。

H.264 檔案已由 VLC 透過 mock 攝影機解碼，每張畫面都與檔案中的畫面相同。H.265 由測試
依 RTP 格式（RFC 7798）檢查，尚未以解碼器實際播放。

#### 傳輸方式、報告與登入

播放器在 `SETUP` 中指定影像的傳輸方式：

| 請求的 `Transport` | Server 的做法 |
|---|---|
| `RTP/AVP/TCP;unicast;interleaved=0-1` | 在 RTSP 連線上傳送 RTP，使用播放器指定的兩個 channel。 |
| `RTP/AVP;unicast;client_port=5000-5001` | 以 UDP datagram 將 RTP 送到第一個埠，報告送到第二個埠。回應中的 `server_port` 是 server 的兩個埠：RTP 使用偶數埠，報告使用其後一個埠。 |

Datagram 只送往 RTSP 連線的來源位址。請求中的 `destination` 不採用，因此無法把串流
送到未提出要求的機器。

除了影像，串流也會回報自身狀態（RTCP）：第一張畫面附帶一份 sender report，之後每五秒
一份。報告指出某個 RTP timestamp 對應的實際時間，播放器或錄影程式據此為畫面定時；報告
也記錄目前已送出的封包數與位元組數。走 TCP 時，報告使用第二個 channel。

走 RTSP 連線的串流在連線結束時結束。走 UDP 的串流另有一個條件：server 連續 60 秒沒有
收到播放器的任何訊息時也會結束，也就是既沒有 RTSP 請求，第二個埠也沒有收到播放器的
報告（RTCP）。`SETUP` 回應的 `Session` header 會說明這一點：`timeout=60`。

設定 `.enforce_auth(true)` 時，RTSP server 也要求登入。方式是 HTTP Digest（MD5），使用
攝影機任一使用者的名稱與密碼，也就是 `GetUsers` 列出、由 `CreateUsers`、`SetUser` 與
`DeleteUsers` 變更的使用者。除了 `OPTIONS`，每個請求都需要登入；沒有登入的請求會得到
`401 Unauthorized` 與 challenge。多數播放器可從位址取得登入資訊：

```text
rtsp://admin:admin@127.0.0.1:<RTSP 埠>/mock/stream/Profile_1
```

不接受 Basic。與 ONVIF 請求相同，不檢查使用者的等級。

在同一台機器上，VLC 以 UDP 播放 1920x1080 的測試圖 75 秒，每張畫面都有收到；也以上述
形式的位址完成登入。尚未在跨網路的情況下量測。

#### RTSP server 不提供的部分

- 不提供對一組接收者的串流（multicast）、secure RTP（`RTP/SAVP`），也不提供包在 HTTP
  內的 RTSP。`SETUP` 要求未提供的傳輸方式時會得到 `461 Unsupported Transport`。
- 走 UDP 時，一張畫面會一次送出。1920x1080 測試圖的關鍵畫面約為 150 個 datagram；網路
  若丟失其中一部分，畫面會損壞到下一張關鍵畫面為止。TCP 沒有這種遺失。
- 不讀取播放器的報告內容。報告送達即可讓走 UDP 的串流繼續，除此之外沒有其他作用。
- Digest challenge 不提供 `qop`，nonce 的有效期間與連線相同。
- 只有影像，沒有聲音、metadata 或 backchannel。
- 沒有 video encoder configuration 的設定檔沒有串流：`GetStreamUri` 回傳
  `ter:IncompleteConfiguration` fault，RTSP 回 `404`。使用測試圖時，H.264 無法承載的
  尺寸（零、奇數，或超過 36,864 個 macroblock）同樣回 `404`。
- 攝影機 clone（`.replay(...)`）重播錄下的 `GetStreamUri` 回應，其中的位址是被錄製的
  攝影機，不是這個 server。
- [`MockTransport`](#11-程序內-transportfeature--mock) 沒有 server，回傳
  `rtsp://127.0.0.1:554/mock/stream/<ProfileToken>`，該位址沒有任何服務。

---

## 2. 請求路由

### 2.1 URL path 不參與路由

所有 path 的 `POST` 都由同一個 axum route `/{*path}` 處理（`src/mock/server.rs`）。分派完全依據 SOAP action；SOAP 1.2 將 action 放在 `Content-Type` header：

```text
Content-Type: application/soap+xml; charset=utf-8; action="http://www.onvif.org/ver10/device/wsdl/GetHostname"
```

`http_binding::action`（`src/mock/http_binding.rs`）負責擷取 action，因此：

- 將 Media action 傳至 `/onvif/device` 仍會成功。
- 缺少 `action` 參數時，router 收到空白 action，並產生 `Not implemented` fault（`s:Receiver`，HTTP 500），而非 404 或 path 提示。若提供的 `action` 不是絕對 URI，則於分派前以 HTTP 400 及固定純文字內容拒絕（見 §9.1）。
- mock 公告的 service URL 僅用於模擬真實裝置，讓遵循 `GetCapabilities` 的 client 正常運作。

### 2.2 公告的 service URL

`GetCapabilities` 與 `GetServices` 會回傳以下相對於 server base URL 的位址（`src/mock/services/device.rs`）。Events 僅由 `GetCapabilities` 公告（`GetServices` 未列出 Events），Media2 則僅由 `GetServices` 公告；Analytics 由兩者公告：

| Service | XAddr |
|---|---|
| Device | `{base}/onvif/device` |
| DeviceIO | `{base}/onvif/deviceio` |
| Media（1） | `{base}/onvif/media` |
| Media2 | `{base}/onvif/media2` |
| PTZ | `{base}/onvif/ptz` |
| Imaging | `{base}/onvif/imaging` |
| Events | `{base}/onvif/events` |
| Recording | `{base}/onvif/recording` |
| Search | `{base}/onvif/search` |
| Replay | `{base}/onvif/replay` |
| Analytics | `{base}/onvif/analytics` |

### 2.3 Namespace 與 dispatcher

`src/mock/dispatch.rs` 的 `dispatch()` 依 action namespace 選擇 dispatcher，而不是依 operation name；原因是十項服務都包含 `GetServiceCapabilities`。

Synthetic dispatch 現在比對完整的受支援 Action URI，包含 Events 的 port
segment。下表的縮寫 prefix 僅為概覽，不代表子字串匹配規則。錯誤主機、插入的
path segment、不同 scheme 及跨 port 的別名都會遭拒；既有 client Action 不變。
HB1 已驗證 HTTP representation header；更廣端點 binding 及 replay invalidation 仍為獨立強化項目；fault／auth／replay／
custom responder 的優先順序維持不變。Operation／body 身分已由下述共用
synthetic 邊界檢查。

| Action prefix | Dispatcher | 操作數 |
|---|---|---|
| `…/ver10/device/wsdl/` | `dispatch_device` | 38 |
| `…/ver10/deviceio/wsdl/` | `dispatch_device_io` | 1 |
| `…/ver10/media/wsdl/` | `dispatch_media` | 48 |
| `…/ver20/media/wsdl/` | `dispatch_media2` | 43 |
| `…/ver20/ptz/wsdl/` | `dispatch_ptz` | 27 |
| `…/ver20/imaging/wsdl/` | `dispatch_imaging` | 8 |
| 完整 ONVIF Events／OASIS WSN port path | `dispatch_events` | 9 |
| `…/ver10/recording/wsdl/` | `dispatch_recording` | 14 |
| `…/ver10/search/wsdl/` | `dispatch_search` | 10 |
| `…/ver10/replay/wsdl/` | `dispatch_replay` | 2 |
| `…/ver20/analytics/wsdl/` | `dispatch_analytics` | 5 |

分派器處理 **205 個 Action**，包含 Media2 OSD、隱私遮罩及 Search 的
`GetSearchState`。`deviceio` Action prefix 採用 `deviceio.wsdl` 的拼法，
其元素位於 `…/ver10/deviceIO/wsdl`。Events Action URI 包含 portType segment
與 `Request` suffix，例如 `GetServiceCapabilitiesRequest` 和 `PullMessagesRequest`。

未匹配任何分派規則的 action 會回傳：

```xml
<s:Fault>
  <s:Code><s:Value>s:Receiver</s:Value></s:Code>
  <s:Reason><s:Text xml:lang="en">Not implemented: {action}</s:Text></s:Reason>
</s:Fault>
```

同時在 stderr 記錄 `[WARN] unhandled action:`。

---

## 3. Envelope 與 namespace 契約

### Synthetic 請求邊界

HTTP SOAP 端點僅接受有效 UTF-8 位元組。無效序列會在 fault injection、
authentication、replay 或 mutation 前回傳 HTTP 400、`s:Sender`／
`mock:RequestPolicy`，reason 為 `Mock HTTP request body must be valid UTF-8.`。
不以替代字元修補輸入；正確編碼的 Unicode（包含 U+FFFD 本身）仍可使用。
這是專案的 transport 策略，不代表支援所有 XML charset 或完整 HTTP binding。

到達 synthetic dispatch 的請求會解析一次，建立有資源上限且保留 namespace 的
樹狀結構。Operation 的 namespace／local name 必須符合解析後的 Action，
靜態讀取也適用。SOAP envelope 必須在可選 Header 之後包含單一 Body，Body
內含單一 operation，container text 僅能為 XML 空白；Header 誘導內容不能取代
Body operation。已遷移的 DeleteProfile handler 借用同一棵樹，不重新解析。

直接呼叫測試工具須提供可辨識身分的 operation，不可再送空字串或單獨欄位
fragment。例如 `<GetHostname xmlns="http://www.onvif.org/ver10/device/wsdl"/>`
仍受共用引擎的 standalone operation 路徑支援；實際 client 應傳送 SOAP 1.2
envelope。保留 standalone 支援不代表 HTTP SOAP binding 已驗收。

Malformed XML、namespace 錯誤、operation 不符及 container shape 錯誤改以
結構化 generic fault 回應；錯誤 SOAP Envelope 版本使用 `s:VersionMismatch`。
既有 operation-specific fault 保留各自遷移狀態。Synthetic XML 上限為
2 MiB UTF-8 text、深度 64、16,384 個 node；這些是 mock parser 限制，並非
攝影機容量。資源拒絕使用 `mock:RequestLimit`，不支援的 DTD 使用
`mock:RequestPolicy`，兩者均綁定 `urn:oxvif:mock:error`，reason 不包含請求
文字。HTTP 可能在進入引擎之前拒絕請求；HB1 的 header／status／encoding 策略見 §9.1。

此功能不是 runtime XSD validation，也不是完整欄位驗證。完整 WS-Security、
must-understand／encoding 策略、其他 handler reader 及 replay effect 仍需
各自遷移。Fault／auth／raw／replay responder 保留優先順序。Metamorph 比較
採用較嚴格的 synthetic baseline，但不改寫已儲存的 request／response bytes。

### 回應 envelope

所有回應都由 `helpers::soap` 建立為 SOAP 1.2 envelope：

```xml
<?xml version="1.0" encoding="UTF-8"?>
<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope"
            xmlns:tt="http://www.onvif.org/ver10/schema"
            {service namespace}>
  <s:Body>…</s:Body>
</s:Envelope>
```

`xmlns:s` 與 `xmlns:tt` 一定存在，各 handler 會加入所屬 service namespace。以下規則會對清冊中的路由進行機械式檢查（`src/mock/dispatch.rs`）：

| Guard | 規則 |
|---|---|
| `no_response_declares_an_attribute_twice` | envelope start tag 不得重複宣告 attribute name（XML 1.0 §3.1） |
| `every_response_binds_the_prefixes_it_uses` | 文件使用的每一個 element prefix 都必須完成 namespace binding |

這兩項問題在 0.15.0 前確實存在，但 oxvif 的 `find_response` 只比對 local name，且 quick-xml 不驗證上述規則，因此原有測試無法偵測。嚴格遵循 namespace 的 gSOAP、`lxml` 等 consumer 應特別注意此契約。

| Prefix | Namespace |
|---|---|
| `tt` | `http://www.onvif.org/ver10/schema` |
| `tds` | `http://www.onvif.org/ver10/device/wsdl` |
| `trt` | `http://www.onvif.org/ver10/media/wsdl` |
| `tr2` | `http://www.onvif.org/ver20/media/wsdl` |
| `tptz` | `http://www.onvif.org/ver20/ptz/wsdl` |
| `timg` | `http://www.onvif.org/ver20/imaging/wsdl` |
| `trc` | `http://www.onvif.org/ver10/recording/wsdl` |
| `tse` | `http://www.onvif.org/ver10/search/wsdl` |
| `trp` | `http://www.onvif.org/ver10/replay/wsdl` |
| `tev` | `http://www.onvif.org/ver10/events/wsdl` |
| `wsnt` | `http://docs.oasis-open.org/wsn/b-2` |
| `tns1` | `http://www.onvif.org/ver10/topics`；於 event topic set 的 element 上宣告 |

---

### 3.1 0.17 request 強化

Media1、Media2 `DeleteProfile` 現在從已識別 operation 的直接 child 讀取必要
token，並比對正確的 service namespace。XML 文字僅解碼一次，不修剪 token。
巢狀誤導欄位、重複欄位、錯誤 operation／namespace、未 binding prefix、DTD
及 malformed document 均在修改狀態前拒絕。接受完整 SOAP 1.2 envelope 或
具有 namespace 宣告的 operation document；不接受 prefix 未宣告的測試片段。

遷移後的 parser 限制為最多 2 MiB UTF-8 輸入、64 層 element、16,384 個
element，包含 envelope。這些是 mock 資源限制，不是 ONVIF 協定限制。
失敗時回傳 `env:Sender`，reason 帶有 `InvalidRequest-DELETEPROFILE`。
缺少／空 token 也改用此錯誤，不再回傳舊的 `ter:InvalidArgs`。

這是最初的 scoped 遷移；候選版本也遷移 authentication、選定的 profile／PTZ
身分及下述 source／encoder／audio／metadata 家族。其他 handler 仍使用舊欄位
extractor。這不是完整 XSD 驗證或整體 mock conformance。
詳見[強化計畫](active/mock-fidelity-hardening-plan_zh.md)。

---

## 4. 驗證

驗證預設關閉，因此無憑證的 client 可直接連線。可使用 `MockTransport::with_auth()` 或 `MockServerBuilder::enforce_auth(true)` 啟用。後者也會讓 RTSP server 以自己的方式要求登入，見 [§1.5](#15-影像僅-mock-server)。

啟用後會驗證 WS-Security **`PasswordDigest`**（`src/mock/auth.rs`），計算方式與實機相同：`Base64(SHA1(nonce + created + password))`。

憑證僅從唯一 qualified SOAP 1.2 Header／Security／UsernameToken 路徑讀取。
必要欄位須為唯一直接 scalar，僅解碼一次；username 與 Created 空白保留。
Password 必須宣告完整 PasswordDigest Type。Nonce EncodingType 可省略或宣告
Base64Binary，解碼後須為非空 bytes；只有 base64 解碼會忽略 lexical whitespace。
重複／巢狀欄位、foreign 或 Body 憑證、不支援的 recipient role、malformed／超界
XML 不得通過認證。Role 僅支援省略或明確 SOAP ultimateReceiver。一般缺少憑證
仍回報 `Missing Username`；其餘診斷 reason 為固定文字，不反射憑證。

現在也檢查 Created freshness 與 decoded nonce 重用。限精確 UTC 秒格式，接受
過去 300 秒／未來 60 秒（含邊界）；時間驗證去除外側 XML 空白，digest 仍使用原始
decoded Created。小數／offset 格式超出 mock 政策。Nonce 非空、最多 256 decoded
bytes，每 state 快取 4096 件，同使用者群及 transport clone 共用。保留到 creation+300
與 admission+300 秒都結束，不為容量淘汰 live entry；滿載即拒絕。最後成功時間下限
防止系統時鐘倒退重新打開已淘汰的 freshness interval。

Digest／時間／重用／容量拒絕不改 cache、不觸發 device hook。成功認證立即消耗
nonce，後續服務拒絕不退回；停用 auth／精確免認證查時不消耗。Restart 清除 private
volatile cache。重播 literal token 的測試，成功案例應各自產生新 nonce 與目前時間。

這是認證測試替身，不是正式環境存取控制；user-level authorization、PasswordText、
完整 WSSE 仍未建模。Raw／replay 不繞過 auth，fault injection 優先且不消耗 nonce。既有 HTTP body 上限可能在 SOAP 認證前回傳 `413`。
公開 Fault 分類與 auth-off 預設值不變。

- 預載帳號為 `admin` / `admin`（Administrator）與 `operator` / `operator`（Operator）。
- `GetSystemDateAndTime` 不需要驗證。ONVIF 規範要求此操作允許未驗證存取，因為 client 必須先取得裝置時間才能產生有效 digest。
- ONVIF 請求未實作 HTTP Digest。只設定 HTTP Digest 的 client 即使憑證正確也無法通過 mock 驗證。只有 RTSP server 使用 Digest。

---

## 5. 狀態模型

`DeviceState`（`src/mock/state.rs`）為具有 35 個欄位的 flat serde struct，其中 32 個持久化、3 個僅供 runtime 使用。`MockState` 以 lock 包裝此狀態，並提供 `read()`、`modify()`、`modify_returning()`、`replace()` 與 `set_on_change()`。`replace()` 相當於重新開機，會一併結束訂閱、搜尋與匯出。

所有持久化欄位都有 `#[serde(default = …)]`，因此可載入部分 JSON snapshot，其餘欄位會套用 factory fixture。

| 欄位 | 類型 | 預載內容 | 寫入來源 |
|---|---|---|---|
| `info` | `DeviceInfo` | 有 | 唯讀 |
| `hostname` | `String` | `"mock-camera"` | `SetHostname` |
| `hostname_from_dhcp` | `bool` | `false` | `SetHostname` |
| `users` | `Vec<MockUser>` | 2 筆 | `CreateUsers`、`DeleteUsers`、`SetUser` |
| `scopes` | `Vec<String>` | 有 | `SetScopes` |
| `timezone` | `String` | 有 | `SetSystemDateAndTime` |
| `daylight_savings` | `bool` | `false` | `SetSystemDateAndTime` |
| `dns` | `DnsState` | 有 | `SetDNS` |
| `ntp` | `NtpState` | 有 | `SetNTP` |
| `gateway_ipv4` | `Vec<String>` | 有 | `SetNetworkDefaultGateway` |
| `discovery_mode` | `String` | `"Discoverable"` | `SetDiscoveryMode` |
| `imaging_sources` | `Vec<ImagingState>` | 2 筆 | `SetImagingSettings`、`Move`、`Stop` |
| `ptz` | `PtzState` | 2 channel，以 PTZ node token 為 key | 12 項 PTZ 操作 |
| `ptz_nodes` | `Vec<PtzNodeEntry>` | 2 筆 | 唯讀 |
| `ptz_configs` | `Vec<PtzConfigEntry>` | 2 筆 | `SetConfiguration` |
| `interface` | `NetworkInterfaceState` | 有 | `SetNetworkInterfaces` |
| `protocols` | `Vec<NetworkProtocolState>` | 有 | `SetNetworkProtocols` |
| `osd` | `OsdState` | 有 | `CreateOSD`、`SetOSD`、`DeleteOSD` |
| `profiles` | `ProfilesState` | 4 筆 | profile create/delete、config add/remove |
| `recording` | `RecordingState` | 2 個 recording、2 個 job | 8 項 Recording 操作 |
| `video_sources` | `Vec<VideoSourceEntry>` | 2 筆 | 唯讀 |
| `video_source_configs` | `Vec<VideoSourceConfigEntry>` | 2 筆 | 兩種服務的 `SetVideoSourceConfiguration` |
| `video_encoders` | `Vec<VideoEncoderState>` | 4 筆 | 兩種服務的 `SetVideoEncoderConfiguration` |
| `relay_outputs` | `Vec<RelayOutputState>` | 2 筆 | `SetRelayOutputState`、`SetRelayOutputSettings` |
| `digital_inputs` | `Vec<DigitalInputState>` | 2 筆 | 僅 REST simulator |
| `storage` | `Vec<StorageEntry>` | 3 筆 | `SetStorageConfiguration` |
| `audio_sources` | `Vec<AudioSourceEntry>` | 2 筆 | 唯讀 |
| `audio_source_configs` | `Vec<AudioSourceConfigEntry>` | 2 筆 | 兩種服務的 `SetAudioSourceConfiguration` |
| `audio_encoders` | `Vec<AudioEncoderEntry>` | 2 筆 | 兩種服務的 `SetAudioEncoderConfiguration` |
| `audio_outputs` | `Vec<AudioOutputEntry>` | 2 筆 | 兩種服務的 `SetAudioOutputConfiguration` |
| `audio_decoders` | `Vec<AudioDecoderEntry>` | 2 筆 | 兩種服務的 `SetAudioDecoderConfiguration`（僅名稱） |
| `metadata` | `Vec<MetadataEntry>` | 2 筆 | `SetMetadataConfiguration` |
| `event_seq` | `u64` | runtime | 合成事件累計，溢位循環；各訂閱另有獨立序號 |
| `event_filter` | `Option<Vec<String>>` | runtime | 保留來源相容的舊欄位；不控制存活訂閱 |
| `pending_io_events` | `Vec<PendingIoEvent>` | runtime | REST simulator |

最後三個欄位標記為 `#[serde(skip)]`，只存在於個別 instance，不會持久化。

### 5.1 Media1 與 Media2 共用狀態

兩個 profile 建立操作都要求唯一的直接 scalar `Name`。名稱以解碼後文字存入
狀態，並在 profile 回應轉義一次；透過 `MockState` 設定的名稱亦然，請勿預先
轉義。空名稱及有效空白會保留於狀態與原始 XML（公開 client DOM 仍修剪文字）。
共用 escaping 以 character reference 表示 CR／LF／tab 資料，避免 XML normalization
改變 decoded value。Client request 與 structured Fault serializer 亦使用此機制；
含上述資料字元的 bytewise raw fixture 採用新的 reference 表示。
缺少、重複或巢狀名稱會在配置 token 前被拒絕，不通知狀態 hook。這不代表
巢狀 configuration、attribute、長度、容量或整個操作已完成驗證。
既有持久化 snapshot 不會自動解碼，因為類似 entity 的名稱也可能是刻意使用的
literal 文字。請檢查舊 mock 版本建立的名稱；若誤存 XML 拼法，須明確修正 fixture 值。

Media1 CreateProfile 的 optional Token、GetProfile 的 ProfileToken，以及六個
Media binding 入口，現在讀取唯一、直接 qualified scalar 身分。兩種 profile view
都將 token attribute 轉義一次，保留有效空白；重複或巢狀身分欄位在 mutation 前
回傳 fault。Seed 與持久化的 profile token 應為 literal 字串，而非預先轉義 XML；
不自動重新命名或解碼舊 snapshot。明確空值的 Create token 或 read selector 在
mutation 前回傳 `s:Sender`／`mock:RequestPolicy`；若要自動配置 token，請省略
Create token。非空字串的空白仍有意義。未篩選的 profile 讀取若包含空 seed token，
回傳 `s:Receiver`／`mock:RequestPolicy`；仍可個別選取有效 profile。此類 snapshot
entry 須明確修正。這是 mock 限制，不表示 ONVIF 一律禁止空字串。Raw／replay
override 保留原有優先順序。完整欄位政策仍未完成；選定 configuration／adapter
路徑見下文，recording-key 碰撞處理見 §9。

Media1 `GetProfiles`／`GetProfile` 與 Media2 `GetProfiles` 在同一 read lock
內取得 profile 及全部 configuration catalogue，再產生回應，避免將不同版本
的 binding 與 catalogue 拼接。不同請求仍可觀察不同版本，這不是跨呼叫 transaction。

兩者是同一台裝置的不同檢視。兩個 dispatcher 共有的操作會讀寫同一份 `DeviceState`，只有 XML rendering 不同。Media1 將完整 configuration 列為 `Name` 的 sibling；Media2 則放在 `<tr2:Configurations>` 下，且其中兩種 type 不同。`tests/mock_media1_media2_agree.rs` 會持續驗證兩個介面的一致性。

---

## 6. 預載 fixture

Factory device 是一台**雙感測器攝影機**。單 channel fixture 無法辨識 handler 是否真正依 token 取值；因此兩組預載值刻意不同。

### 6.1 識別資訊

| 欄位 | 值 |
|---|---|
| Manufacturer | `oxvif-mock` |
| Model | `MockCam-1080p` |
| Firmware | `1.0.0` |
| Serial | `MOCK-0001` |
| Hardware ID | `1.0` |

### 6.2 Video chain

| Sensor | Source config | Encoder config | Native resolution |
|---|---|---|---|
| `VS_1` | `VSC_1`（`VSConfig1`） | `VEC_1` `MainStream` 1920×1080、`VEC_2` `SubStream` 704×480 | 2592×1944 |
| `VS_2` | `VSC_2`（`VSConfig2`） | `VEC_3` `MainStream2` 1280×720、`VEC_4` | 1280×720 |

`VEC_1` 公告六種解析度，最高 2592×1944；`VEC_3` 最高為 1280×720。只有 `VS_1` 公告 H.265，因此對解析度或 encoding set 的 assertion 可偵測 handler 是否回傳錯誤 channel。

### 6.2.1 Source configuration 契約

**0.17 起：**兩種 Media service 均要求完整已建模 source configuration，先驗證 scoped
欄位，再一次原子提交。Name 與身分文字解碼、轉義一次。UseCount 與 ViewMode 為唯讀，
caller 不能改寫引用計數。Media1 ForcePersistence 必須是有效 boolean；儲存仍為記憶體
狀態及既有選填、由使用者管理的 persistence hook。

僅建模零原點 crop；非零 x／y、錯誤數字及不存在的 source reference 均拒絕。超過所選
sensor 的正值尺寸會 clamp，回讀顯示實際提交尺寸。非空 extension／其他未建模設定
明確拒絕，不默默捨棄。未知 configuration／profile 採 Sender／InvalidArgVal／NoConfig
或 NoProfile；無法套用的設定採 ConfigModify；結構錯誤沿用共用 request Fault 政策。

Source options 依實體 sensor 尺寸，不再隨 crop 縮小。省略 configuration selector
回傳保守的 generic 範圍與可用 source；ProfileToken 會驗證存在。Media2 清單支援
ConfigurationToken／ProfileToken。Mock 允許所有 profile 重新指定 source，未建模
實體 encoder-routing 衝突。內建 replay 拒絕時保留 recording，成功後才淘汰相依的
source／profile／options 讀取。詳見 [VS1 證據與限制](done/mock-fidelity-video-source_zh.md)。

### 6.2.2 Encoder configuration 契約

**0.17 起：**兩種 Media service 均先驗證完整、具 namespace 範圍的 encoder candidate，
再一次原子提交。拒絕時保留所有欄位、change hook 與內建 replay。Name／token 解碼、
轉義一次；UseCount 為唯讀。既有部分 raw request fixture 須補齊必要 configuration
欄位。Media1 另要求有效 boolean ForcePersistence；持久化仍為記憶體及選填、
由使用者管理的 hook。

Configuration selector 回傳指定 encoder，不存在時回覆 Sender／InvalidArgVal／NoConfig。
Profile selector 驗證存在；明示的全 profile 邏輯相容模型回傳相容 catalogue，而非只列出
目前綁定的 configuration。省略 options selector 回傳整台設備的聯集，不是預設 channel，
也不保證每個 encoder 均接受聯集中所有值。寫入前應查詢實際 configuration。
明確空值、重複、巢狀及錯誤 namespace 欄位均拒絕。

Options 與 setter 共用各 encoder 的解析度／codec／幀率限制。兩個 sensor 均建模
JPEG／H264；H265 僅在 Media2 的 VS_1 提供。Quality 限制於 0–10；有效但超出範圍
的有號 bitrate 調整至公告範圍。提供的幀率確定性地調整至最近公告值，等距時取較低值；
零調整為 1。共用幀率使用 f32，包含 12.5，以及 VS_1 的 29.97。省略 RateControl
保留原幀率／bitrate，即使切換 codec 亦然；需對齊新 codec 限制時應明確提供此欄位。

Media1 encoder／profile view 若包含 H265 或小數幀率，回覆頂層 Receiver／
mock:RequestPolicy Fault，不修改共用狀態。手動 seed 的無效數字亦拒絕輸出。
舊整數 JSON 幀率仍可讀取；負值／非有限幀率不能持久化。不受影響的個別 encoder
仍可讀取。詳見[幀率遷移](media2-frame-rate_zh.md)。

不執行實際串流。Media1 僅接受未變更的 interval 1、零 multicast 位址／port、
TTL 1、AutoStart false 與零 session timeout。不支援的 multicast、簽章或
constant-bitrate 效果明確拒絕。Media2 GetVideoEncoderInstances 要求
**source configuration** token：預設 VSC_1 的 total 為 4、VSC_2 為 2，另列各 codec
限制。這些是合成容量邊界，非使用量或硬體效能；匯入 source catalogue 超過八個 profile
模型上限時拒絕此 view。Source 提交淘汰 capacity recording；profile 提交淘汰具
profile selector 的 encoder options；encoder 提交淘汰相依的 encoder／profile 讀取。
詳見 [VE1 範圍與證據](done/mock-fidelity-video-encoder_zh.md)。

### 6.3 Profile

支援的 configuration binding 會在同一 write lock 中，先驗證完整請求再寫入
slot。拒絕時保留 state 且不通知；成功的多筆 Media2 請求僅通知一次，包含
冪等移除。這不表示已完整建模 configuration conflict。

自動配置的 profile 身分會跳過已用 token；明確 token 的重複檢查與新增共用
同一 write lock。重複拒絕會保留 state 且不呼叫 change hook。持久化 counter
是可環回的搜尋起點，不保證永不重用歷史上已刪除的 token。建立時遵守公告的八個
profile 上限；較大的匯入 fixture 仍可讀取及刪除，但數量低於上限前拒絕新增，
不會默默刪除匯入的 profile。

Media2 建立會原子套用初始 configuration。AddConfiguration 可僅更新 Name，不提供
時保留原名；create／add 忽略 All，remove-All 清空已建模 slot。相同 reference 重複
為冪等，同一 slot 的不同 reference 則拒絕。支援 VideoSource、VideoEncoder、
AudioSource、AudioEncoder 及 PTZ，其他種類仍明確拒絕。拒絕不改名、不配置 token、
不變更計數。受影響的 configuration `UseCount` 在同一鎖中依已提交的 reference 重算，
包含刪除；不改動無關 seed 的任意計數。完整實體 configuration 相容性及欄位驗證仍待
完成，詳見 [組裝批次](done/mock-fidelity-profile-assembly_zh.md)。

| Token | Name | Fixed | Source cfg | Encoder cfg | PTZ cfg | Audio cfg |
|---|---|---|---|---|---|---|
| `Profile_1` | `mainStream` | 是 | `VSC_1` | `VEC_1` | `PTZConfig_1` | `ASC_1` + `AEC_1` |
| `Profile_2` | `subStream` | 否 | `VSC_1` | `VEC_2` | `PTZConfig_1` | 無 |
| `Profile_3` | `mainStream2` | 是 | `VSC_2` | `VEC_3` | `PTZConfig_2` | 無 |
| `Profile_4` | `subStream2` | 否 | `VSC_2` | `VEC_4` | 無 | 無 |

`fixed="true"` 的 profile 不允許刪除，會回傳 `ter:DeletionOfFixedProfile`。`Profile_4` 刻意不繫結 PTZ configuration，用於測試不具 PTZ 能力的 profile；任何以該 profile 執行的 PTZ 操作都會產生 fault。

此旗標不代表 configuration binding 不可修改：已支援的 Add／Remove configuration
操作仍可變更其繫結。這是既有預期行為，不是 acknowledgment-only stub，也不是 mock 專屬例外。

### 6.4 PTZ：每個鏡頭一個 head

Profile 不直接擁有 head，而是透過 PTZ configuration 取得：

```text
ProfileToken → ProfileEntry.ptz_config_token → PtzConfigEntry.node_token → PtzChannel
```

| Node | 可由哪些 profile 存取 | Space | Home | Fixed home | Max presets | Aux |
|---|---|---|---|---|---|---|
| `PTZNode_1` | `Profile_1`、`Profile_2`（lens 1） | 全部 8 種 | 是 | 否 | 100 | 2 |
| `PTZNode_2` | `Profile_3`（lens 2） | 僅 zoom（4 種） | 否 | 是 | 8 | 0 |

| Node | Position（pan、tilt、zoom） | Preset | Tour |
|---|---|---|---|
| `PTZNode_1` | 0.0、0.0、0.0 | `Home`、`Door` | 1 |
| `PTZNode_2` | 0.0、0.0、0.80 | `Lobby`、`Dock`、`Roof` | 0 |

`PTZNode_2` 不宣告 pan/tilt space；若 `Profile_3` 的 `AbsoluteMove`、`RelativeMove` 或 `ContinuousMove` request 含 `<tt:PanTilt>`，即使值為 `x="0" y="0"` 也會被拒絕。oxvif 的 move API 目前一律輸出 `<tt:PanTilt>`，因此 zoom-only head 應使用 `GotoPreset` 定位；這是 client 面對真實 zoom-only hardware 的功能缺口，不是 mock 特例。

| Token | Node | UseCount | Default space | DefaultPTZSpeed | PanTiltLimits | ZoomLimits | Timeout | Options |
|---|---|---|---|---|---|---|---|---|
| `PTZConfig_1` | `PTZNode_1` | 2 | 全部 6 種 | 0.5 / 0.5 / 0.5 | ±0.9 × ±0.7 | 0.0–1.0 | `PT10S` | `PT1S`–`PT60S` |
| `PTZConfig_2` | `PTZNode_2` | 1 | 3 種 zoom | 無 | 無 | 0.1–0.95 | `PT30S` | `PT5S`–`PT30S` |

`DefaultAbsolutePantTiltPositionSpace` 中的 `Pant`（兩個 `t`）是 `onvif.xsd` 的規範拼字，必須保留。

### 6.5 Audio 與 option shape

預載兩組可由 token 定址、且重要值彼此不同的 audio source/configuration。`AEC_1` 為 G711、64 kbps、8 kHz；`AEC_2` 為 AAC、128 kbps、48 kHz。另有兩組 audio output：`AOC_1`（`AudioOut_1`，level 50）與 `AOC_2`（`AudioOut_2`，level 20），以及兩組 decoder：`ADC_1` 與 `ADC_2`；在 0.18.0 之後 Media1 加入這些讀取前，每類只有一筆，而一筆無法顯示 handler 是否讀取所給的 token。只有 `Profile_1` 繫結 audio。

**0.17 音訊／metadata：** 上述使用 Media1 編碼名稱；Media2 顯示 PCMU／MP4A-LATM，G726 以 ONVIF 名稱及 bitrate 選擇變體。完整候選設定須符合該 configuration 的 options 才能原子提交；selector 具作用域，未知參照回傳 Fault。UseCount／AutoStart 為唯讀，省略 Media2 multicast 會保留共用設定。Mock 不產生 RTP。詳見[音訊／metadata 遷移與限制](audio-metadata_zh.md)。

`GetAudioEncoderConfigurationOptions` 在兩個服務中的 nesting 不同：

```text
Media1  Response/Options   tt:AudioEncoderConfigurationOptions   ← wrapper
                /Options   tt:AudioEncoderConfigurationOption    ← repeated entry
Media2  Response/Options   tt:AudioEncoder2ConfigurationOptions  ← repeated entry
```

0.15.0 已修正兩者原先互換的 nesting；AM1 另修正 Items 基數：mock 每個元素輸出一個整數，client 讀取全部重複元素並相容舊式空白清單。Wire-level 測試直接驗證 raw bytes，避免 parser 相容性掩蓋結構問題。

### 6.6 Storage、metadata、recording 與 I/O

| Storage token | Type | LocalPath | StorageUri | User |
|---|---|---|---|---|
| `SD_01` | `LocalStorage` | `/mnt/sd` | 無 | 無 |
| `NAS_01` | `NFS` | `/mnt/nas` | `nfs://192.168.1.50/records` | `recorder` |
| `CIFS_01` | `CIFS` | 無 | `smb://192.168.1.60/cam` | 無 |

Metadata 有 `MetaConf_1` 與 `MetaConf_2`；兩者在 analytics、PTZ status/position、multicast 與 status capability 上刻意不同。0.17 要求完整 multicast；`MetaConf_2` 明確使用 0.0.0.0、port 0、TTL 1。兩者的唯讀 AutoStart 均為 false，session timeout 為 PT60S。

| Recording | Track | Bounds | Status |
|---|---|---|---|
| `Rec_001` | `VIDEO001`（Video） | 2026-01-01 → 2026-04-01 | `Stopped` |
| `Rec_002` | 無 | 2026-05-01 → 2026-06-01 | `Recording` |

預載 job 為 `Job_001` → `Rec_001`（`Active`）與 `Job_002` → `Rec_002`（`Idle`）。I/O 包含兩個 relay output 與兩個 digital input：`RelayOutput_1`（Bistable、idle closed）、`RelayOutput_2`（Monostable、`PT1S`、idle open）、`DigitalInput_1`（idle closed）及 `DigitalInput_2`（idle open）。

---

## 7. 操作參考

圖例：● 表示由 `DeviceState` 支援的讀寫操作；○ 表示每次回覆相同的 static fixture；**T** 表示依 token 回答，且預載 fixture 中至少有兩個 token 的結果不同。

### 7.1 Device 與 DeviceIO

Device 共 38 項操作。裝置資訊、日期時間設定、hostname、NTP、DNS、scope、user、network interface/protocol/gateway、discovery mode、relay 與 storage 均為 ●。`GetCapabilities`、`GetServices` 與 `GetServiceCapabilities` 使用 static service metadata；`GetSystemLog`／`GetSystemUris` 為 static read fixture。`SetSystemFactoryDefault`、auxiliary、upgrade／restore 與 reboot 預設拒絕，須逐項明確 opt-in 僅回覆收件，不執行對應效果（§13.5）。

DeviceIO 的唯一操作是 `GetDigitalInputs`，由 REST simulator 驅動。其 endpoint 為 `{base}/onvif/deviceio`；action segment 使用小寫 `deviceio`，element namespace 則為 `…/ver10/deviceIO/wsdl`。

### 7.2 Media1（48 項操作）

Profile、video source/configuration、video encoder、OSD 與 audio catalog/configuration 均由共享狀態支援。`GetStreamUri` 回傳各 profile 在 RTSP server 上的影像位址（[§1.5](#15-影像僅-mock-server)），與 Media2 相同；未知的 profile 回傳 `ter:NoProfile`，沒有 video encoder 的回傳 `ter:IncompleteConfiguration`。`GetSnapshotUri` 對所有 profile 回傳同一組 canned URI；`GetOSDOptions` 驗證來源後提供共用 static options；`GetServiceCapabilities` 為 static。`SetAudioEncoderConfiguration` 若缺少規範要求的 `Multicast` 或 `SessionTimeout` 會拒絕 request。`GetCompatibleVideoEncoderConfigurations` 要求存在的 profile，並回傳完整的編碼器目錄，與 Media2 依 profile 查詢的 `GetVideoEncoderConfigurations` 相同。Audio source、output 與 decoder configuration 的單筆讀取（`GetAudioSourceConfiguration` 等）依 `ConfigurationToken` 回傳與 Media2 清單相同的項目，未知 token 會 fault；`GetAudioOutputConfigurations`／`GetAudioDecoderConfigurations` 回傳整個目錄；三個 `GetCompatibleAudio…Configurations` 要求存在的 profile，並回傳整個目錄。三個 `GetAudio…ConfigurationOptions` 為整台裝置共用的答案：所有 input、所有 output（level 0–100，不提供 send primacy），以及由編碼器目錄合併而成的 decoder 格式；指定的 configuration 或 profile 必須存在。三個 `SetAudio…Configuration` 寫入 Media2 讀取的同一筆項目；超出 options 的值（未知 input／output、level 超出 0–100、任何 send primacy）會 fault 且不寫入，`UseCount` 為唯讀。Media2 以自己的 shape 提供同樣的 options 與 setter，decoder 格式使用 Media2 的編碼名稱。

`SetSynchronizationPoint` 預設拒絕；Media1 須逐項 opt-in，僅回覆收件，不產生串流效果（§13.5）。

### 7.3 Media2

`GetProfiles` 的可省略 `Token` 使用解碼後完整值，選出單一 profile 或回傳 Fault。
省略 `Type` 時不回傳 configuration；單一 `All` 回傳全部 binding，其他 list
僅投影符合的已建模 configuration kind，不影響 profile 數量或共享 state。
既有完整 profile client 方法明確傳送 `Type=All`。重複 Token、巢狀 scalar 及
不合法欄位順序會被拒絕；完整欄位長度／attribute 政策仍屬未完成的驗證範圍。

Media2 與 Media1 共用 profile、video、audio 狀態，並另提供 metadata。AM1 的 metadata 清單與 options 使用 scoped configuration／profile selector，未知參照均回傳 Fault。`GetVideoSourceModes` 為已宣告 stub；`SetVideoSourceMode` 一律回傳 `ter:ActionNotSupported`，不會宣稱已儲存未建模的 sensor mode。

Media2 OSD 與 Media1 共用狀態。隱私遮罩為獨立 runtime，每個來源 configuration
最多四個，與 `DeviceState` 的持久化 hook 分開。

`SetSynchronizationPoint` 預設拒絕；Media2 有獨立的逐項收件 opt-in，不產生串流效果（§13.5）。

### 7.4 PTZ（27 項操作）

使用 profile／head resolution 的 19 個 handler，從共用 parsed operation 讀取
直接、namespace-qualified `ProfileToken`。XML 文字只 decode 一次，空白具有意義。
重複或內含子節點的 scalar 在 state 變更前回傳通用 `InvalidArgs`；foreign、nested
與 Header 欄位不能提供 token。保留缺失／空值及未知 token 的既有普通 Fault payload。
Configuration／preset／tour token、座標解析、完整 Fault policy、replay invalidation
與時間行為保證仍為獨立工作。

使用 profile／head resolver 的操作要求 `ProfileToken`。缺少 token 時回傳 `env:Sender`；不存在的 profile 回傳 `ter:NoProfile`；未繫結 PTZ configuration 的 profile 回傳 `ter:NoConfig`。PTZ `SendAuxiliaryCommand` 為獨立 receipt-only stub：預設拒絕，opt-in 保留 command allowlist，但不驗證 ProfileToken，也不執行命令（§13.5）。Move 為立即完成，不模擬移動時間。以 node 或 configuration token 定址的 getter/setter 對未知 token 會 fault；`GetCompatibleConfigurations` 對不具 PTZ 能力的 profile 回傳空 list。

### 7.5 Imaging、Events、Recording、Search 與 Replay

- Imaging 的七項影像操作依 `VideoSourceToken` 存取狀態，`GetServiceCapabilities` 為 static。
- Events 建立最多四筆各有 endpoint／filter／queue／expiry 的訂閱；Pull／Renew／Unsubscribe 以回傳的存活 URL 操作。Subscribe／SetSynchronizationPoint／Seek 仍預設拒絕；逐項 receipt opt-in 不產生生命週期、推送／同步效果，也不重新定位 pull point（§13.5）。Capability 不再宣稱 policy／push producer 支援。
- Recording 的 recording、track 與 job 操作均由狀態支援；刪除 recording 會一併刪除所屬 job。
- `FindRecordings` 建立有界快照與有效 token，`GetRecordingSearchResults` 依 cursor 分頁，`GetSearchState` 讀取目前狀態。
- `GetRecordingSummary` 回報所有錄影儲存範圍的最早與最晚時間及錄影數；沒有任何錄影具備範圍時會 fault。`GetRecordingInformation` 與 FindRecordings 結果使用同一渲染（含 track），未知 token 會 fault。`GetMediaAttributes` 回報在 `Time` 有資料的錄影，每個 track 只含 `TrackInformation`。
- `FindEvents`／`GetEventSearchResults` 回報由各錄影儲存範圍推導的 `RecordingHistory/Recording/State` 變化（§13.3）；兩種搜尋只讀取各自的 token。
- `EndSearch` 會釋放有效 token。明確啟用 receipt-only 時保留搜尋（§13.5）。
- `ExportRecordedData` 預設拒絕，選擇 `RecordingExport` 後才接受（§13.5）：檢查 scope 中的錄影與 storage token，不寫入任何檔案，並登錄每個錄影各一個檔案的 job。`GetExportRecordedDataState`／`StopExportRecordedData` 回報該 job 的檔案皆已完成；Stop 之後即遺忘該 job，未知的 operation token 會 fault。
- `GetReplayUri` 依 recording token 回答，未知 token 會 fault。

### 7.6 Analytics（5 項操作）

`src/mock/services/analytics.rs` 中的 static 目錄，不屬於 `DeviceState`：兩個 video analytics configuration，`VAC_1` 與 `VAC_2`。各含一個 `tt:FieldDetector` rule 與一個 `tt:CellMotionEngine` module，名稱、field 與 sensitivity 皆不同；`VAC_1` 的 `MyFieldDetectorRule` 即 pull point 回報的 rule。mock 在 Media 中未建模 `VideoAnalyticsConfiguration`，因此沒有 profile 參照這些 token，也無法修改：rule 與 module 的寫入操作沒有路由。

- `GetServiceCapabilities`：rule 與 module support 為 `true`，rule 與 module options 為 `false`，省略 `SupportedMetadata`。
- `GetRules`／`GetAnalyticsModules` 回傳該 configuration 自己的 rule 或 module；未知 token 回傳 `ter:NoConfig`，缺少 token 會 fault。
- `GetSupportedRules`／`GetSupportedAnalyticsModules`：兩個 configuration 由同一 engine 服務，任何存在的 token 都回傳相同目錄（rule 上限 4、module 上限 2）。

---

## 8. 實作範例

以下內容取自實際 dispatcher；envelope attribute 與 element 順序保持原樣。

### 8.1 簡單讀取

Request action：`http://www.onvif.org/ver10/device/wsdl/GetHostname`

```xml
<tds:GetHostname/>
```

```xml
<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope"
            xmlns:tt="http://www.onvif.org/ver10/schema"
            xmlns:tds="http://www.onvif.org/ver10/device/wsdl">
  <s:Body>
    <tds:GetHostnameResponse>
      <tds:HostnameInformation>
        <tt:FromDHCP>false</tt:FromDHCP>
        <tt:Name>lobby-cam</tt:Name>
      </tds:HostnameInformation>
    </tds:GetHostnameResponse>
  </s:Body>
</s:Envelope>
```

### 8.2 無回傳值的寫入

```xml
<tds:SetHostname><tds:Name>lobby-cam</tds:Name></tds:SetHostname>
```

```xml
<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope"
            xmlns:tt="http://www.onvif.org/ver10/schema"
            xmlns:tds="http://www.onvif.org/ver10/device/wsdl">
  <s:Body><tds:SetHostnameResponse/></s:Body>
</s:Envelope>
```

### 8.3 Media1 與 Media2

兩者會呈現同一份 profile 狀態，但 XML shape 不同。Media1 直接 inline `VideoSourceConfiguration`、`VideoEncoderConfiguration` 等完整 configuration；Media2 則在 `<tr2:Configurations>` 下使用 `VideoSource`、`AudioSource`、`VideoEncoder`、`AudioEncoder`、`PTZ`。Media2 的 `VideoEncoder` 與 `AudioEncoder` 使用各自的 version 2 type；其餘三項與 Media1 使用相同 type。

Media2 member 順序為 `VideoSource, AudioSource, VideoEncoder, AudioEncoder, Analytics, PTZ, …`。`tt:VideoEncoder2Configuration` 將 `GovLength` 與 `Profile` 表示為 attribute：

```xml
<tr2:VideoEncoder token="VEC_1" GovLength="25" Profile="Main">
```

### 8.4 Per-channel 回應與可選 element

`VEC_1`（`VS_1`）的 H264 options 最高支援 2592×1520，`VEC_3`（`VS_2`）最高為 1280×720。Response 另含 nested `Extension`；mock 的 Media1 response 僅有以下兩層（`src/mock/services/video_encoder.rs`）：

```text
Options/JPEG, Options/H264                       no BitrateRange; drops the first of several resolutions
Options/Extension/JPEG, Options/Extension/H264   full resolution list, adds BitrateRange
```

在 ONVIF Media1 中，H265 僅存在於更深一層的 `Options/Extension/Extension/H265`；mock 不輸出該層，也不輸出 H265。

Parser 應優先使用最深層節點，並逐層向外 fallback。不存在的可選值會省略 element，而不輸出空 element。

### 8.5 Fault

`DeleteRecording` 使用不存在的 `Rec_999` 時：

```xml
<s:Fault>
  <s:Code><s:Value>ter:NoRecording</s:Value></s:Code>
  <s:Reason><s:Text xml:lang="en">NoSuchRecording-DELREC-5701: Rec_999</s:Text></s:Reason>
</s:Fault>
```

---

## 9. 錯誤模型

Fault 使用 SOAP 1.2 `<s:Fault>`，包含 `Code/Value` 與 `Reason/Text`（多數服務 handler 仍使用 `helpers::resp_soap_fault`）。HB1 依作用域解析直接 Fault Code QName：SOAP Sender 使用 HTTP **400**；Receiver、VersionMismatch、MustUnderstand、DataEncodingUnknown 使用 **500**。舊有非標準 code、錯誤 raw fixture 及非 Fault 回應維持 **200**。回應 XML 與 SOAP Content-Type 保持不變；既有 HttpTransport 繼續解析 200/400/500 的 SOAP 內容。HTTP SOAP 入口的無效 UTF-8 仍使用 **400**。

HTTP 請求必須有唯一 `application/soap+xml` Content-Type，最多 8192 bytes。
媒體類型與參數名不分大小寫，action 值保留大小寫；引號參數支援跳脫與內嵌分號。
重複參數／header、錯誤語法、超長 Content-Type 或提供的 action URI 語法錯誤回 **400**。
缺少／不支援的媒體類型、非 UTF-8 charset 或非單一 `identity` 內容編碼回 **415**。
Charset 與 Content-Encoding 可省略；忽略語法正確的未知參數。Header 拒絕回固定
純文字，不回顯輸入，且在 auth、已排入故障、replay、mutation 前執行。
忽略 SOAPAction；省略 action 時由既有 router 處理空值，不代表支援 Body／
WS-Addressing 推導。完整端點映射與更廣 HTTP／WS-Addressing 相容仍為其他工作。

Action 依 RFC 3986 驗證 component 結構，不做 URI 正規化或查詢；scheme 後額外要求
非空 remainder 屬 Mock 本地政策。Fault status 判讀上限為 2 MiB、深度 64、16,384
元素，超限維持 200，不截斷或改寫 raw 回應。Framework 會先緩衝 request body，
超過 2 MiB 時在 header／UTF-8 檢查前回 413。

在強化分支中，Media1／Media2 `DeleteProfile` 對不存在或固定 profile 的拒絕使用
巢狀 Sender Fault。`SoapError::Fault.code` 為 `s:Sender`，`subcode` 維持**第一層**：
不存在 profile 為 `ter:InvalidArgVal`，固定 profile 為 `ter:Action`。Wire 最深層條件
分別為 `ter:NoProfile` 與 `ter:DeletionOfFixedProfile`；reason 文字不變。
此局部遷移不代表其他操作已修正。DeleteProfile 現在對不存在／固定 profile 的拒絕
不通知 change hook，成功刪除則通知一次。內部通知 predicate 並非 rollback；公開
`modify`／`modify_returning` 語意不變。內建 replay clone 現在於拒絕建立或刪除時保留
profile 錄製結果，成功 synthetic 建立或刪除後才淘汰 Media1 GetProfile／GetProfiles
與 Media2 GetProfiles。因此建立會刷新錄製的 profile 清單及單筆 profile 檢視。
已提交的 Media1 video source／encoder Add／Remove 與 Media2 Add／RemoveConfiguration
亦淘汰上述 profile 讀取，包含成功的冪等 remove。這些已提交 effect 亦淘汰依賴 binding／
引用計數的已建模 configuration read、PTZ compatible configuration 及具 profile selector
的 encoder options。Encoder capacity 不依賴 profile 使用量，故 binding 不淘汰其
recording；source configuration 提交則會淘汰。
被拒絕的 binding 保留錄製結果，
也不會使其他服務中同 family 名稱的讀取失效。其他 configuration 寫入與 mutation、
單獨建構 ReplayResponder、更多相依關係及併發可見性
仍待審查。

Profile 組裝亦遷移重複 token 及 binding reference 的拒絕。公開 `subcode` 仍保留
第一層，不改成最深層條件：

| 拒絕原因 | SOAP code | 依序巢狀 subcode |
| --- | --- | --- |
| 明確 profile token 重複 | Sender | InvalidArgVal → ProfileExists |
| Binding 的 profile／configuration 不存在 | Sender | InvalidArgVal → NoProfile／NoConfig |
| 建立 profile 達容量上限 | Receiver | Action → MaxNVTProfiles |
| 同一已建模 slot 指派不同 configuration | Receiver | Action → ConfigurationConflict |

其他 legacy service Fault 與完整實體相容性仍屬後續工作。

Replay key 現在於投影後清除 URL `user:pass@`，包含 XML entity decoding 後的帳密。
舊檔載入僅清理記憶體中的 key，不自動覆寫磁碟；需明確保存，分享前亦須檢查舊副本。
只有同一 key 群組內等價的請求保留最後一筆。Raw envelope 仍僅針對指定格式去除憑證，
不保證任意裝置資料均無秘密。詳見[函式庫指南](../LIBRARY_GUIDE_zh.md#metamorphmetamorph--metamorph-server-feature)。

儲存層保留 key 碰撞下的不同請求；replay 選取唯一 scoped XML 身分，沒有匹配才
轉入 synthetic，完全相同的 raw recording 仍受支援。非同一原文的 malformed XML、
mixed content 與未解析 `xsi:type` 不構成等價。僅提供 key 的 `lookup` 在歧義時回傳
`None`，請改用 `lookup_request`。這不是完整 protocol／QName-valued content 驗證，
也不能恢復舊版已覆蓋的錄製。JSON 格式不變；降版前應備份，以免舊讀取器再次合併資料。
詳見[錄製儲存與報告遷移](replay-storage_zh.md)。

許多 token-error reason 帶有 operation tag 與 numeric id，例如：

```text
NoSuchRecording-DELREC-5701: Rec_999
│              │      │      └─ offending value
│              │      └──────── unique numeric id
│              └─────────────── operation abbreviation
└────────────────────────────── condition
```

| Code | 意義 | Reason tag 範例 |
|---|---|---|
| `env:Sender` | request 格式錯誤或缺少必要輸入 | `NoProfileToken-STATUS-5601`、`NoStorageType-STOR-5801` |
| `ter:NoProfile` | profile token 不存在 | `NoSuchProfile-ABSMOVE-5606` |
| `ter:ProfileExists` | 建立時 profile token 重複 | |
| `ter:DeletionOfFixedProfile` | 嘗試刪除 `fixed="true"` profile | |
| `ter:NoConfig` | configuration token 不存在 | `NoPTZConfig-…-5619`；不存在的 audio／metadata configuration 回傳 `s:Sender`，subcode 為 `ter:InvalidArgVal` → `ter:NoConfig`，reason 為 `Configuration not found: {token}` |
| `ter:ConfigurationConflict` | Media2 `AddConfiguration` type 未建模 | `UnmodelledConfigType-CFG2-5542` |
| `ter:InvalidArgs` | Media operation argument 無效 | |
| `ter:InvalidArgVal` | 值不在可接受範圍 | `NoSuchStorage-STOR-5802`、`BadJobMode-SETJOBMODE-5705` |
| `ter:NoRecording` / `ter:NoTrack` / `ter:NoJob` | recording family token 不存在 | `NoSuchRecording-REPLAY-5709` |
| `ter:ActionNotSupported` | action 已路由，但刻意未建模 | `NotModelled-VSMODE-5813` |
| `s:Receiver` | action 未路由 | `Not implemented: {action}` |

**0.17 修正：** 共用 Fault helper 現在宣告 `ter:`、`env:` 及既有的 `s:`，
並轉義 code／reason 文字，包含明確注入的 Fault。Injection API 應傳入原始文字，
不要預先轉義 XML。Helper 不會自動解析自訂、未知的 QName prefix。

認證 Fault 及空 responder chain 的防禦性 Receiver Fault 已使用私有結構化
serializer。認證錯誤維持 `s:Sender` 與第一層 subcode `wsse:FailedAuthentication`，
並於其 Value element 宣告 namespace。Reason 原始文字只轉義一次；XML 不允許
的字元改為 U+FFFD，原始 CR 使用 character reference 表示。憑證解析另依 §4
更新；豁免項目與認證預設值不變。HB1 現將 SOAP Sender 對應 HTTP 400。Client 仍只公開第一層 subcode，
而非最深層。

**仍有偏差：** 其他服務 Fault 仍採平面的 `Code/Value` 表示。Namespace binding
修正並未完成各操作的 code／subcode 階層。HB1 另將已知 SOAP code 對應 HTTP status；其餘服務
遷移仍待完成，不得因此宣稱完整 SOAP／ONVIF Fault conformance。尚未遷移的
request extractor 也可能將已轉義文字放入 reason，因此目前只有已遷移路徑
具備 token 原始文字回傳正確性的驗證。

---

## 10. Fault injection 與控制 endpoint

### 10.1 Rust API

```rust
server.inject_fault("GetProfiles", "ter:NoProfile", "injected");
// next action whose URI ends with "GetProfiles" faults, once
server.clear_faults();
```

注入 fault 僅觸發一次，第一次符合的 action 會消耗該項目。`MockTransport` 提供相同 API。

### 10.2 HTTP API（僅 `mock-server`）

| Endpoint | Method | 參數 |
|---|---|---|
| `/admin/inject_fault` | POST | 必要 `action`；`code` 預設 `s:Receiver`；選用 `subcode`；`reason` 預設 `Injected fault` |
| `/admin/clear_faults` | POST | 無 |
| `/mock/snapshot.jpg` | GET | 產生 BMP（`Content-Type: image/bmp`），雖然 path 為 `.jpg` |
| `/mock/digital-input/{token}/pulse` | POST | 觸發 event 後還原 |
| `/mock/digital-input/{token}/set` | POST | 固定目前狀態 |

缺少 `action` 會回傳 `400`。`/admin` **沒有驗證機制**；請維持預設 loopback binding，切勿對外暴露。
唯一會被拒絕的呼叫者，是瀏覽器裡其他網站的頁面；見[設定頁面](#104-設定頁面僅-mock-server)。

沒有 `subcode` 時，Fault 是扁平的：`code` 是唯一的 code。此時若 `code` 不是 SOAP code（例如
`ter:NotAuthorized`），回應的 HTTP 狀態是 `200`。真的攝影機會把 ONVIF 錯誤放在 SOAP code 底下。
要得到這種格式，兩個參數都要給：`code=env:Sender&subcode=ter:NotAuthorized` 回應 `400`，
`ter:NotAuthorized` 位於 `Code/Subcode/Value`，也就是 `SoapError::not_authorized` 讀取的位置。
有 `subcode` 時，`code` 必須是 `env:Sender` 或 `env:Receiver`（`s:` 也可以），`subcode` 必須是
`ter:` 開頭的名稱；其他組合回傳 `400`，不會排入任何 Fault。`MockServer::inject_fault` 與
`MockTransport::inject_fault` 排入的是扁平 Fault。

`oxvif serve --mock` 以 JSON 提供相同及更多的功能，並需要 token；見[由測試控制](http-service_zh.md#由測試控制)。
人工操作可以改用[設定頁面](#104-設定頁面僅-mock-server)。

### 10.3 請求紀錄

```rust
let server = MockServer::builder().record_requests(true).start().await?;
// … run the program under test against server.device_url() …
let recorded = server.requests();
assert!(recorded.requests.iter().any(|r| r.action.ends_with("GetProfiles")));
server.clear_requests();
```

每筆包含 SOAP `action`、HTTP `path` 與 `body`。保留最近 1000 筆，最多 8 MiB；`dropped` 是已捨棄的筆數。
`Password` 與 `Nonce` 元素的內容會換成 `[masked]`；不是 well-formed XML 的 body 會留空。被注入 Fault 或
驗證失敗的請求也會記錄；被 HTTP adapter 拒絕的不會。

`server.set_digital_input(token, active)` 與 `server.pulse_digital_input(token)` 的作用和上述兩個
digital-input 端點相同。

### 10.4 設定頁面（僅 `mock-server`）

用瀏覽器開啟 mock 攝影機的位址（`server.base_url()`）。Mock 和真的攝影機一樣提供設定頁面：即時畫面
（內容是測試圖樣，下方列出各 profile 的 RTSP 位址），以及識別資訊、網路、DNS、連接埠、影像編碼、影像設定、OSD、PTZ 位置與預設點、
警報輸入與輸出、使用者、時間等設定頁。在頁面上儲存的值，就是下一次 ONVIF 讀取得到的值；event
subscription 不受影響。頁面也能觸發警報輸入、以攝影機的格式排入 Fault（見 [10.2](#102-http-api僅-mock-server)）、查看請求紀錄、匯出與匯入完整狀態，以及回到
server 啟動時的狀態。

頁面使用以下端點，測試程式也可以直接呼叫：

| Endpoint | Method | 作用 |
|---|---|---|
| `/` | GET | 頁面本身。 |
| `/mock/web/state` | GET | `{"state": …, "meta": …}`：`DeviceState` 的 JSON，以及 server 的 `address`、`version`、`auth_enforced`、`records_requests`、`replays_recording`、`uptime_s`、`unix_time`，各個有串流的 profile（`streams`：`profile`、`address`，以及 `plays`，RTSP 會回 `404` 時為 `false`），與播放中的影片檔名稱（`video_file`，沒有時為 `null`）。 |
| `/mock/web/state` | PATCH | 對狀態套用 JSON merge patch（RFC 7396）：物件逐欄合併，陣列整個取代。結果不是合法狀態時不做任何變更，回傳 `422` 與原因。 |
| `/mock/web/state` | PUT | 完整狀態。攝影機的行為如同以該狀態重新開機，與 `MockState::replace` 相同。 |
| `/mock/web/reset` | POST | 回到啟動時的狀態，並清除等待中的 Fault 與請求紀錄。 |
| `/mock/web/faults` | GET | 等待請求的 Fault，每筆有 `action`、`code`、`subcode`（扁平 Fault 為 `null`）與 `reason`。 |
| `/mock/web/requests` | GET、DELETE | 最近 100 筆請求紀錄，或 `"recording": false`。DELETE 會清除紀錄。 |

和 `/admin` 一樣，**頁面不需要登入**，即使 server 對 ONVIF 請求強制驗證也是如此。狀態文件是這個 oxvif
版本的內部模型，任何版本都可能改變。重播錄製內容的攝影機分身，只有未被錄到的部分會反映變更，頁面上
會註明。頁面上的畫面是靜態的測試圖樣，每個 profile 都相同。各 profile 的影像在其 RTSP 位址播放
（[§1.5](#15-影像僅-mock-server)），瀏覽器無法開啟該位址。頁面會在畫面下方列出該位址，並說明播放器
會收到什麼：測試畫面、指定名稱的影片檔，或 `404`。

Mock 有了頁面，就會和其他網站一起開在瀏覽器裡。因此上述端點與 [10.2](#102-http-api僅-mock-server) 的端點，
遇到瀏覽器標示為「由其他網站的頁面送出」的寫入請求（`POST`、`PUT`、`PATCH`、`DELETE`）時會回傳 `403`；
判斷依據是 `Sec-Fetch-Site`，或與 mock 位址不符的 `Origin`。不是瀏覽器的程式不會送出這兩個 header，
不受影響；ONVIF 請求不在此限。頁面的回應也禁止其他網站嵌入，並且不允許載入外部的 script、樣式或圖片。
這些都不是登入機制：連得到這個位址的人仍然可以讀取與修改 mock。

---

## 11. 調整裝置

### 11.1 直接修改狀態

```rust
server.device().modify(|s| {
    s.info.model = "MyCam-4K".into();
    s.video_encoders[0].width = 3840;
});
```

`device()` 回傳 `MockState`；測試 assertion 使用 `read()`，修改則使用 `modify()`。

### 11.2 提供完整 `DeviceState`

```rust
let state: DeviceState = serde_json::from_str(&saved)?;   // `serde` feature
let server = MockServer::builder().initial_state(state).start().await?;
```

所有欄位都有 serde default，因此允許部分 JSON，未指定欄位會使用 factory fixture。

### 11.3 變更時持久化

```rust
let server = MockServer::builder()
    .on_change(Arc::new(|s: &DeviceState| { /* write to disk */ }))
    .start().await?;
```

Library 本身不存取檔案系統；此 hook 是唯一的持久化接點。
快照在 mutation 的 write lock 內擷取，釋放鎖後才執行 hook。Hook 可以進行
有界重入寫入，但必須自行避免無限遞迴。併發 callback 不保證按 commit 順序
執行；持久化需要順序時，請協調 mutation 或使用具版本的儲存機制。因此快照
可能不同於 hook 內重新 `read()` 的結果。未註冊 hook 時不複製快照。明確拒絕的
conditional outcome 仍不通知；此機制不提供部分寫入的 rollback。

### 11.4 插入 responder

`Chain`、`Responder` 與 `RequestCtx`（`src/mock/responder.rs`）可在 synthetic dispatcher 前插入自訂 handler；`metamorph` replay clone 即使用此機制。

### 11.5 無法透過 ONVIF API 修改的內容

以下內容在 SOAP 介面中為唯讀，請使用 §11.1：

- `info` 與 `video_sources`。
- `digital_inputs`；只能由 REST simulator 驅動。
- `MetadataEntry::pan_tilt_status_supported`、`zoom_status_supported` 與 Media2 已棄用的 `session_timeout`。
- Multicast `auto_start` 為唯讀狀態；address／port／TTL 可儲存設定，但 mock 不送出 multicast 串流。
- 所有 `use_count`；實機會由 binding 關係推導。

---

## 12. 保證範圍與對應測試

Mock 契約由使用 public API、且每次使用全新 server 的 property test 驗證。

| 保證 | 測試 |
|---|---|
| 清冊中的用戶端 Action 涵蓋 169 條路由 | [來源清冊](active/mock-fidelity-source-audit_zh.md)、分派器測試與 [Media2 疊加測試](../tests/media2_overlays.rs) |
| Response 不重複 attribute | `no_response_declares_an_attribute_twice` |
| Response 不使用未宣告 prefix | `every_response_binds_the_prefixes_it_uses` |
| 選定的 55 組 write／read 配對可 round-trip | `tests/mock_roundtrip.rs`；不涵蓋全部 effectful 操作 |
| 每個接受 token 的操作都能區分 token，或明確宣告為 blind | `tests/mock_token_discrimination.rs` |
| 串流位址播放的是 H.264，並跟隨該設定檔的 encoder | `tests/mock_video.rs`，使用真實的 RTSP 連線；每張畫面解碼後與原始取樣完全相同，則由 `src/mock/video/h264/tests.rs` 內的解碼器檢查 |
| 影片檔依儲存內容原樣送出，依檔案的間隔播放，播完後從頭再播 | `tests/mock_video.rs`，使用另一個函式庫寫出的 H.264 與 H.265 檔案（`tests/support/movie.rs`）；讀取器本身對各種檔案配置的處理，由 `src/mock/video/mp4/tests.rs` 檢查 |
| Media1 與 Media2 的共享狀態保持一致 | `tests/mock_media1_media2_agree.rs` |
| Per-sensor 回應確實不同 | `tests/mock_multi_sensor.rs` |
| End-to-end flow | `tests/mock_workflow.rs` |
| XML namespace、name、cardinality 與 sequence order 符合 ONVIF schema | `tests/mock_schema_shape.rs`；限制如下 |

`tests/mock_schema_shape.rs` 標記為 `#[ignore]`，執行時由 `$OXVIF_ONVIF_SCHEMA` 讀取 repository 外的 ONVIF schema。明確選取執行時，缺少資源即失敗；現在也要求外部 SOAP 1.2 envelope schema。逐節點 namespace 解析與分別執行的 Envelope／payload 檢查涵蓋 Fault 結構，但不驗證全部 XSD 值或錯誤語意。獨立 Windows／Linux CI 已設定使用固定版本的 Xerces 與外部 schema，驗證選定的 224 份 profile／source／rate／encoder／audio／metadata／synchronization／read-selector／event-pull／auth-freshness／OSD-CRUD request／response instance（112 exchanges、60 Actions；詳見[認證新鮮度完成紀錄](done/mock-fidelity-auth-freshness_zh.md)）。此有限 corpus 不涵蓋所有操作；匯出的認證 request 已移除 Security header，因此不驗證該 header；清冊 job 本身不驗證 XML。詳見[驗證檢查點](active/mock-fidelity-schema-preflight_zh.md)。0.15.0 的十項計數均為 0，但這不等同於宣告 mock 已通過 ONVIF conformant 認證；`xs:any` 與全 optional child 等 schema 特性仍可能掩蓋語意錯誤。

目前 55 組 round-trip 全數為 working，無 static 或 known-broken；57 組 token row 中 42 組可區分、15 組明確標記為 blind。測試表的每個 row 都宣告意圖，避免已知限制演變成未追蹤的永久盲點。

---

## 13. 已知限制

### 13.1 已宣告的 static read stub

`tests/mock_roundtrip.rs` 的 55 組配對已無 `Static` row，但不涵蓋全部 `Set` 或 effectful 操作；§13.5 另列選定的拒絕與 receipt-only stub。仍為 static 的 read family 包括：

- Media2 `GetVideoSourceModes`：所有 `VideoSourceToken` 都回傳同一個 `Mode_1`。
- 兩種 media service 的 `GetSnapshotUri`：所有 profile 都回傳同一 URI。
- Media1 `GetOSDOptions`：驗證來源後，各來源共用 static options。Media2 `GetVideoEncoderInstances` 已改為依 source configuration
  選擇合成容量，詳見 §6.2.2，不再列為 static stub。

### 13.2 型別真實度缺口

- ONVIF schema 的 `PTZConfiguration` 可含 `MoveRamp`、`PresetRamp`、`PresetTourRamp`，`PTZNode` 可含 `GeoMove`；oxvif public type 目前未解析這四個 attribute。
- `VideoSourceMode/@Enabled` 未包含在 `oxvif::VideoSourceMode` 中，因此無法透過 getter 驗證 active mode；補足此能力需要 public API 變更。

### 13.3 已記錄的簡化

- 不模擬移動時間；PTZ move 立即更新 position，`MoveStatus` 固定為 `IDLE`。Monostable relay 也不會自動還原，請使用 REST pulse hook。
- FindRecordings 支援全部錄影或 IncludedRecordings 子集。快照結果立即可用，
  成功讀取會推進 cursor 並續租，完成後在期限內可 EndSearch。搜尋 runtime 不觸發
  DeviceState 持久化 hook。
- 錄影事件為推導而非儲存。mock 不保存事件歷史，因此 FindEvents 回報
  `RecordingHistory/Recording/State`：在各錄影的 `earliest` 開啟，在 `latest` 關閉
  （仍在錄影者除外）；設定 `IncludeStartState` 時，每筆錄影另有一個 `Initialized`
  起始狀態事件。非空的 `SearchFilter` 與 `IncludedSources` 會被拒絕，因為 mock 沒有可比對的
  topic set 或來源索引。`GetMediaAttributes` 省略 Video／Audio／MetadataAttributes，因為
  track 未儲存 codec 或解析度。metadata 搜尋與實際錄影仍為獨立工作。
- Source crop 僅支援零原點；非零 `Bounds/@x`／`@y` 現在回 Fault，正值尺寸可 clamp 至所選 sensor 範圍，詳見 §6.2.1。
- Media1 audio encoder request 缺少 required `Multicast` 或 `SessionTimeout` 時會回傳通用 request fault（`s:Sender` / `ter:InvalidArgs`，reason 為 `Invalid Args`）。
- Media2 `SetAudioEncoderConfiguration` 無法表示 `SessionTimeout`，所以會保留原值；省略可選 `Multicast` 時保留共用設定，提供完整 block 時才更新。
- `SetConfiguration` 忽略 `ForcePersistence`，一律持久儲存；`UseCount` 不由 caller 修改。
- 新建 recording 不建立虛構 time bound，因此省略 `Earliest` / `Latest`；刪除 recording 會同時刪除其 job。
- Media1 encoder options 不提供 H.265；H.265 僅位於 extension。Media2 只在 `VS_1` 公告 H.265。
- `SetRelayOutputState` 會寫入 `logical_state`，但 ONVIF getter 不回傳 live state；可由 Rust state 與 event 觀察。
- `SetVideoSourceMode` 回傳 `ter:ActionNotSupported` / `NotModelled-VSMODE-5813`，不會回報無法驗證的成功。

### 13.4 未實作的 protocol surface

- ONVIF 請求的 HTTP Digest authentication；只支援 WS-Security `PasswordDigest`。RTSP 則使用 Digest。
- Multicast 與 secure RTP、包在 HTTP 內的 RTSP，以及聲音、metadata 與 backchannel track。影像
  串流本身已提供，可走 TCP 或 UDP，啟用驗證時需要登入，見 [§1.5](#15-影像僅-mock-server)。
- Media2 `AddConfiguration` 會拒絕 `Metadata`、`Analytics`、`AudioOutput` 與 `AudioDecoder` configuration type，錯誤為 `UnmodelledConfigType-CFG2-5542`。`ProfileEntry` 與 `MediaProfile2` 未提供可觀察這些 binding 的欄位。

---

### 13.5 明確的 acknowledgment-only 政策

Media synchronization 在 opt-in 後也驗證唯一且 scoped 的 profile selector，不產生
串流、不淘汰已錄製讀取結果，也不重播已錄製的寫入回覆。`MediaSynchronizationPoint`
與 `Media2SynchronizationPoint` 分別選擇 Media1／Media2，不受 Events 許可影響。
目前分類共十五項（`EventsSeek` 與 `RecordingExport` 於 0.18.0 之後，隨 Events `Seek` 與錄影匯出接上路由而加入）；參閱[Media synchronization 指南](media-synchronization_zh.md)。

**0.17 起：**已分類操作預設回傳 `s:Receiver`，第一層 subcode 為
`mock:UnmodeledEffect`。若測試流程僅需確認收件，可逐項啟用：

```rust
use oxvif::mock::{AckOnlyOperation, MockTransport};

let mock = MockTransport::new()
    .with_acknowledgment_only(AckOnlyOperation::EventsUnsubscribe);
```

| 選項 | 收件回應不證明的效果 |
| --- | --- |
| `DeviceFactoryDefault` | 裝置 state 已重設 |
| `EventsUnsubscribe` | Subscription 已終止或佇列事件已移除 |
| `EventsSynchronizationPoint` | 已產生或送出同步事件 |
| `DeviceAuxiliaryCommand` | 已執行 Device auxiliary command |
| `PtzAuxiliaryCommand` | 已執行 PTZ auxiliary command 或驗證 profile |
| `DeviceReboot` | 已重啟；收件訊息明確表示未執行重啟 |
| `DeviceFirmwareUpgrade` | Upload endpoint 可用或已升級韌體 |
| `DeviceSystemRestore` | Upload endpoint 可用或已還原設定 |
| `EventsSubscribe` | 已建立 push subscription 或推送通知 |
| `MediaSynchronizationPoint` | Media1 video／metadata 串流同步 |
| `Media2SynchronizationPoint` | Media2 video／metadata 串流同步；與 Media1／Events 分開 |
| `EventsRenew` | 已延長 subscription lifetime |
| `SearchEnd` | 已終止搜尋或使其過期 |
| `EventsSeek` | 已重新定位 pull point 或重播已儲存事件 |
| `RecordingExport` | 已將任何檔案寫入儲存空間；job 回報完成是因為沒有任何傳輸 |

`MockServer::builder()`、`MetamorphTransport` 與 `AdapterTransport` 亦提供相同
方法。重複呼叫會累加選定操作；transport clone 個別複製政策，但保留既有共用
裝置 state。`AckOnlyOperation::action()` 顯示精確 Action URI；沒有全域或 suffix
opt-in。Events synchronization 與 Media synchronization 為不同操作。

拒絕與 acknowledgment 均不改變 state、change hook、committed effect 或 replay
invalidation。共用 XML／Action／body 身分檢查仍執行，但不代表各操作全部欄位及
subscription 已驗證。Fault／auth 與呼叫端 raw adapter 回應仍保有優先順序。
選項不寫入裝置 snapshot。PTZ auxiliary 保留 legacy command allowlist，但不完整
驗證 ProfileToken／欄位。Upload URI、subscription reference 與 timestamp 均為
fixture 資料，不代表服務可用或效果已完成。選定的匯出不只是收件回覆：仍會拒絕未知的
錄影或 storage token，且其 job 在 `StopExportRecordedData` 之前都能以
`GetExportRecordedDataState` 讀取。Job 與搜尋 session 同屬 runtime state，不寫入裝置
snapshot，同時最多 16 個。Capability 回應仍為 static fixture，
可能高估已建模行為；完整核對另列 W17。其他操作契約及部分建模效果仍須審閱。
詳見[政策檢查點](done/mock-fidelity-ack-policy-preflight_zh.md)
及 `tests/mock_ack_policy.rs`；這不是 hardware-effect 或 conformance 測試。

## 14. 擴充 mock

完整程序請參閱 `CLAUDE.md` 的 *Adding a new ONVIF service* 第 5a–5c 步。摘要如下：

1. 在 `src/mock/dispatch.rs` 的正確 `dispatch_*` arm 加入 action URI。
2. 在 `src/mock/services/<service>.rs` 加入 `resp_<operation>()` 或 `handle_<operation>()`。
3. 若操作同時存在於 Media1 與 Media2，必須讀寫同一份狀態。將狀態操作放在 `services/media.rs`，再由各服務輸出各自的 envelope。
4. 每個 `Set` 都必須在 `tests/mock_roundtrip.rs` 中宣告 `Works`、`Broken(audit §)` 或 `Static(audit §)`。
5. 每個接受 token 的操作都必須在 `tests/mock_token_discrimination.rs` 中宣告 `Discriminates` 或 `Blind(audit §)`，並指定兩個預載值不同的 token。

第 4、5 步不可省略；`Broken` 是可接受且可追蹤的狀態，缺少 row 則不可接受。路由會由 `mock_handles_every_action_the_client_can_send` 自動檢查；於執行期組出 action 的 client 則由 `dynamic_actions_are_routed_as_declared` 檢查。0.18.0 出貨時有 35 個 action 沒有 mock route：Analytics 服務、大部分音訊設定操作、錄影匯出、時間軸搜尋、Media1 相容編碼器清單與事件 `Seek`。現已全部接上路由，`src/mock/dispatch.rs` 中不再有宣告為 `Unrouted` 的項目。日後發現的缺口仍在該處宣告並回應 `Not implemented`；接上路由後測試會變紅，直到移除該項目或標為 `Routed`。`tests/mock_scoped_clients.rs` 對這 35 個 action 逐一斷言 client 解析出的 payload。payload 不會自動驗證，因此新增 handler 時仍必須提供符合規範且有針對性的 response assertion。

候選版本的 `GetOSD`、PTZ `GetNode`／`GetConfiguration` 及 Recording `GetRecordingJobState` 只採用操作內直接且 namespace 正確的 selector。重複或巢狀 scalar 拒絕，Header／extension 誘餌不能提供身分；缺少／未知 token 的原操作 fault 保留。OSD／PTZ 輸出 escape 儲存字串，並修正 OSD 文字順序、圖片容器與 recording token escape。這不代表 OSD 寫入、PTZ 運動或錄影生命週期完成。

EP1 原本共用一份 instance filter／queue；EP2 改為獨立訂閱，詳見下方生命週期。IO token 保留 XML escape；成功操作在釋放 state／subscription 鎖後通知。

### 已建模 OSD CRUD（OS1）

Media1 OSD 建立／替換先驗證 scoped candidate 與既有來源 configuration；Set
拒絕改變來源綁定。每來源總配額為八（包含圖片），Plain／Date／Time／DateAndTime
分別為 7／1／1／1；替換時排除自身。配額、唯一 token 分配及 commit 同鎖完成。
未知／無效／超額寫入不改狀態、counter 或通知次數；成功寫入通知一次，並退休
內建 replay 的 GetOSD／GetOSDs，options 與無關錄製保留。

支援 Text／Image、預設／自訂位置、有限座標、8–72 字級、宣告的日期／時間格式、
文字及字色；透明度接受整數 0–255。背景色、暫存文字及未建模 write 欄位／extension
明確拒絕；缺少日期／時間格式採宣告的預設值。Image URI 只儲存、不下載／解碼；
options URN 為 synthetic reference。選用 persistent=true 正規化為既有預設狀態，
不另存欄位。磁碟持久化由 host change hook 負責，不宣稱實體疊圖或 reboot 效果。

GetOSD 未知 token 的既有 Fault 不在本批 Fault 稽核內。Client 現可保留自訂座標與
標準 color／persistence attribute；舊 child 形式仍可相容讀取。
範圍及證據見 [OS1 紀錄](done/mock-fidelity-osd-crud_zh.md)。

### Pull-point 生命週期（EP2）

先建立訂閱再產生 IO 事件，PullMessages／Renew／Unsubscribe 必須使用回傳的 URL；
服務 URL 本身不是訂閱。各訂閱有 namespace scope 正確解析的 ConcreteSet filter、
序號及最多 128 個事件的 queue；最多四份存活訂閱。成功生命週期操作會將 IO ingress
分送給原已存活的訂閱，新訂閱不補發歷史 ingress。慢 consumer 溢位後明確回 mock
policy fault，需取消重建；其他訂閱仍可繼續。

Lifetime 支援整數 PT 時／分／秒組合及精確 UTC YYYY-MM-DDTHH:MM:SSZ，剩餘期限
1–3600 秒（預設 60）。Pull timeout 0–60 秒，立即回應、不真的等待期限；正整數
MessageLimit 上限截為 128。Queue 空時選一筆合成 motion／rule 事件，filter 可能使
回應為空；Pull 保留至少 timeout 的剩餘 lifetime。這是有限模擬模型。

未知／過期 endpoint、無效時間、溢位回 Sender/mock:RequestPolicy；容量回
Receiver/mock:RequestLimit；未支援設定回 Sender/mock:UnmodeledEffect。
這些是 mock 政策，不宣稱完整 WS-Notification Fault。Filter 支援四個已公告 literal
topic 及 union；完整 XPath、content filter、policy、push、sync 初始化與持久化未建模。
Renew／Unsubscribe 的明確 receipt opt-in 保持不改狀態。

內建 Metamorph chain 將生命週期交給 live state，不以錄製資料代替；公開 RequestCtx
建構不變，transport 私下帶入 endpoint。沒有 endpoint 的直接 custom chain 不能操作
pull point。DeviceState.event_filter 為不再使用的舊欄位；event_seq 計算合成選取次數，
達 u64::MAX 後循環。
