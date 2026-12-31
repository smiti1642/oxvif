# oxvif 函式庫與功能指南

[English](LIBRARY_GUIDE.md) | **繁體中文**

本文件詳細說明 oxvif Rust 函式庫、ONVIF service 操作介面、健康檢查、Mock 裝置與 Metamorph 工具。若只需要安裝方式與最短的 client 建立流程，請先閱讀[專案 README](README_zh.md)。

## 快速導覽

| 章節 | 內容 |
| --- | --- |
| [架構概覽](#架構概覽) | Discovery、session、client 與各 service family 的關係 |
| [快速開始](#快速開始) | 最小 `OnvifSession`、direct client 與 mock 範例 |
| [安裝](#安裝) | Library dependency 與 feature 指引 |
| [從同步程式呼叫](#從同步程式呼叫) | 一個 runtime 搭配 `block_on`，以及不提供阻塞式 API 的原因 |
| [命令列介面](#命令列介面) | CLI 概覽與完整手冊連結 |
| [Serde 支援](#serde-支援serde-feature) | Response 與 discovery type 的 JSON serialization |
| [`OnvifSession`](#onvifsession) / [`OnvifClient`](#onvifclient) | Service URL cache、builder、constructor 與 accessor |
| [WS-Discovery](#ws-discovery) | Multicast 與 unicast discovery，以及可指定網路介面的 API |
| [Device 與 Media](#device-service-方法) | Device、Media1、Media2 與 audio 操作 |
| [PTZ、Imaging 與 OSD](#ptz-方法) | 攝影機移動、影像與 overlay configuration API |
| [Events 與 Recording](#events-service-方法) | Pull event、中斷後仍持續的事件監看、recording、search 與 replay |
| [健康檢查](#健康檢查health-feature) | 診斷行為、選項與報告解讀 |
| [錯誤處理](#錯誤處理) | Typed failure 與處理方式 |
| [HTTP 回應限制](#http-回應限制) | Deadline、有界 body 與 custom transport |
| [日誌與隱私](#日誌與隱私) | oxvif 記錄的內容、0.9.4–0.17.1 曾記錄的內容，以及如何檢視實際傳輸內容 |
| [無實機測試](#不使用實機進行測試) | Mock transport、mock server 與 fault injection |
| [Metamorph](#metamorphmetamorph--metamorph-server-feature) | Clone、replay、compare 與 adapter |
| [內建範例](#執行內建範例) | Repository 中可執行範例的命令 |
| [已實作操作](#已實作的-onvif-操作) | 連結至各 service 的 operation coverage table |

---

## 架構概覽

oxvif 是用於 IP 攝影機（Profile S/T/G）的非同步 [ONVIF](https://www.onvif.org/) client，涵蓋 discovery、device、media、PTZ、imaging、events 與 recording workflow。

```
UDP multicast ──► discovery::probe() ──► Vec<DiscoveredDevice>
                                                  │
                                                  ▼ XAddr
                      OnvifSession ─── caches service URLs, delegates every call
                           │
SOAP/HTTP ──────►  OnvifClient ──► Device    (capabilities, hostname, NTP, reboot)
                               ──► Media1    (profiles, RTSP/snapshot URIs, video + audio configs)
                               ──► Media2    (H.265, metadata, audio, video source modes)
                               ──► PTZ       (move, stop, presets, home, status, configurations, nodes)
                               ──► Imaging   (brightness, contrast, exposure, IR cut, focus move/stop)
                               ──► OSD       (create, read, update, delete on-screen display elements)
                               ──► Events    (subscribe, pull, renew, unsubscribe, continuous stream)
                               ──► Recording (list, create/delete recordings and recording jobs)
                               ──► Search    (find recordings by time/scope)
                               ──► Replay    (RTSP URI for playback)
```

- 以 `tokio` 與 `reqwest` 為基礎的 async-first API。
- WS-Security `UsernameToken` 搭配 `PasswordDigest`（ONVIF Profile S §5.12）。
- HTTP Digest Authentication（RFC 7616，ONVIF Profile T §7.1）。
- 透過 UDP multicast（`239.255.255.250:3702`）執行 WS-Discovery，或對呼叫端列出的位址送出 unicast probe。
- 可替換的 transport，並內建 mock ONVIF 裝置（`mock` / `mock-server` feature），不需實機即可對 client 程式碼進行單元測試。
- Metamorph（`metamorph` / `metamorph-server` feature）：clone 實機並離線逐字重播、從 bound port 提供 clone、比較 response shape 差異，或將非 ONVIF 裝置包裝（skin）成 ONVIF。
- 不使用 unsafe code；XML 由 pure Rust `quick-xml` 解析。
- 可程式化的選用裝置健康檢查，具 parse-coverage 偵測（`health` feature），另有 `conformance` 範例可對實機驗證 parser。
- 數百個單元測試與 doc test，涵蓋 in-process mock 裝置、健康檢查，以及已去敏的實機回歸 capture。

---

## 快速開始

oxvif 有兩種使用方式，請依自己的工作流程選擇。

### `OnvifSession`：自動快取 service URL

`media_catalogue(MediaSelection::Auto)` 在裝置有公告 Media2 時從 Media2 讀取
profile，否則退回 Media1。它的錯誤可以用 `?` 轉成 `OnvifError`；需要各 service
的 `attempts` 時，先比對錯誤再使用 `?`。

```rust
use oxvif::media_workflow::{MediaSelection, StreamRequest};
use oxvif::{OnvifSession, OnvifError};

#[tokio::main]
async fn main() -> Result<(), OnvifError> {
    let session = OnvifSession::builder("http://192.168.1.100/onvif/device_service")
        .with_credentials("admin", "password")
        .with_clock_sync()   // 讓 WS-Security timestamp 與裝置時鐘同步
        .build()
        .await?;

    let catalogue = session.media_catalogue(MediaSelection::Auto).await?;
    // 多鏡頭攝影機會列出每個鏡頭的 profile：第一個 profile
    // 只是其中一路串流，不代表整台裝置。
    let Some(profile) = catalogue.profiles.first() else {
        return Ok(()); // 裝置沒有回報任何 media profile
    };
    let uri = session
        .media_stream_uri(&profile.handle(), StreamRequest::Rtsp)
        .await?;
    println!("RTSP: {}", uri.uri());
    Ok(())
}
```

### `OnvifClient`：直接控制，由呼叫端管理 service URL

```rust
use oxvif::{OnvifClient, OnvifError};

#[tokio::main]
async fn main() -> Result<(), OnvifError> {
    let client = OnvifClient::new("http://192.168.1.100/onvif/device_service")
        .with_credentials("admin", "password");

    let caps = client.get_capabilities().await?;
    let media_url = caps.media.url.unwrap();

    let profiles = client.get_profiles(&media_url).await?;
    let uri = client.get_stream_uri(&media_url, &profiles[0].token).await?;
    println!("RTSP: {}", uri.uri);
    Ok(())
}
```

`OnvifSession` 在 `build()` 時呼叫一次 `GetCapabilities` 並快取所有 service URL，各方法不需要 URL 參數。`OnvifClient` 為 stateless，呼叫端需自行傳入 URL，因此可完整控制每次呼叫的路由。

### 測試：操作 mock 裝置，不需要攝影機

啟用 `mock` feature，並將 client 指向內建、具狀態的 mock ONVIF 裝置，不需要網路，
也不需要硬體，最適合單元測試。

```toml
[dev-dependencies]
oxvif = { version = "0.19", features = ["mock"] }
```

```rust
use std::sync::Arc;
use oxvif::{OnvifClient, mock::MockTransport};

#[tokio::test]
async fn talks_to_a_mock_camera() {
    let client = OnvifClient::new("http://mock")
        .with_transport(Arc::new(MockTransport::new()));

    client.set_hostname("lab-cam").await.unwrap();
    let h = client.get_hostname().await.unwrap();   // Set → Get 可往返讀回
    assert_eq!(h.name.as_deref(), Some("lab-cam"));
}
```

需要實際 bound port 時，`mock-server` feature 提供 `MockServer::start()`。
詳見[不使用實機進行測試](#不使用實機進行測試)。

---

## 安裝

```toml
[dependencies]
oxvif = "0.19"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

---

## 從同步程式呼叫

oxvif 只提供非同步 API。在同步程式中，請建立一個 Tokio runtime，並以 `block_on`
執行每個呼叫：

```rust
use oxvif::OnvifSession;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Session 存續期間只用一個 runtime；每個呼叫都在其上執行。
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let session = runtime.block_on(
        OnvifSession::builder("http://192.168.1.100/onvif/device_service")
            .with_credentials("admin", "password")
            .build(),
    )?;
    let info = runtime.block_on(session.get_device_info())?;
    println!("{} {}", info.manufacturer, info.model);
    Ok(())
}
```

- Runtime 的存續期間應與 session 相同，且該 session 的每個呼叫都在同一個 runtime
  上執行。Session 的 HTTP 連線隸屬於開啟它們的 runtime；從其他 runtime 使用，或在
  該 runtime 釋放後使用，可能失敗或停滯。
- 若有工作必須在兩次呼叫之間持續進行，請使用 multi-thread runtime。在
  current-thread runtime 上，背景工作（例如受管理事件訂閱的續租）只在 `block_on`
  執行期間運作。
- 不要在非同步程式碼中呼叫 `block_on`，Tokio 會 panic。

本專案不提供阻塞式 API：阻塞式 API 內部仍需要 runtime，而且每個方法都得多維護、
多測試一份。使用 `block_on` 可讓程式碼維持在同一套實作上。同一段範例也是 crate
首頁上會被編譯的 doctest。

---

## 命令列介面

Workspace 內另有可獨立發布的 `oxvif-cli` package，安裝後的 executable 名稱為 `oxvif`。它是同時服務 terminal user 與 Agent 的唯讀 ONVIF 診斷及 fleet 工具：named device、discovery snapshot、Group 與 View、原生 OS credential storage、deterministic JSON/JSONL、typed error 與穩定 exit code，全部使用同一套命令介面。

安裝、命令、安全行為、自動化契約與 exit code，請先從 **[完整 CLI 指南](docs/oxvif-cli_zh.md)** 開始閱讀。

從 crates.io 安裝 CLI：

```sh
cargo install oxvif-cli --locked
oxvif --version
```

Repository contributor 可改為安裝目前的 checkout：

```sh
cargo install --path crates/oxvif-cli --locked
oxvif --help
oxvif agent guide --output json
oxvif setup front-door 192.168.1.100 --name "Front Door" --tag entrance
oxvif --device front-door device info --output json --non-interactive
oxvif --group taipei-f1 --jobs 16 health check --output jsonl --non-interactive
```

Registry 不儲存密碼。原生持久化使用 Windows Credential Manager、macOS Keychain，或經由 D-Bus 的 Linux Secret Service；自動化可使用 `--password-stdin` 或受信任的 process environment 注入，不做持久化。私有 HTTPS 裝置可重複指定 `--ca-certificate <FILE>` PEM bundle，且不會停用 certificate-chain 或 hostname verification。

APT 與 Homebrew package 只透過專案 README 明確列出、且已完成獨立安裝驗證的 channel 發布。原生 package channel 尚未列出前，請使用 crates.io 或對應 GitHub Release 所附、可核對 checksum 的 portable artifact。詳見 [0.17.0 驗證與限制](docs/releases/0.17.0-changelog_zh.md#驗證與限制)。

---

## Serde 支援（`serde` feature）

啟用 `serde` feature 後，`oxvif::types` 的所有 response type，以及 `discovery::probe` 等 API 回傳的 WS-Discovery 結果型別（`DiscoveredDevice`、`DiscoveryEvent`），都會 derive `Serialize` 與 `Deserialize`。因此可直接透過 REST API 對外提供這些型別（或以 JSON 持久化），不必手動複製一套平行的 struct。

```toml
[dependencies]
oxvif = { version = "0.19", features = ["serde"] }
```

```rust
// 任何 response type 都可直接轉成 JSON，不需要影子 struct。
let profiles = session.get_profiles().await?;
println!("{}", serde_json::to_string_pretty(&profiles)?);

// ……也能轉回來，因此同樣可作為 request body。
let round_tripped: Vec<oxvif::MediaProfile> = serde_json::from_str(&json)?;
```

在 web handler 中，這代表 response type 本身*就是* API type：

```rust
use std::sync::Arc;
use axum::{Json, extract::State, http::StatusCode};

async fn presets(
    State(session): State<Arc<oxvif::OnvifSession>>,
) -> Result<Json<Vec<oxvif::PtzPreset>>, StatusCode> {
    session.ptz_get_presets("Profile_1").await
        .map(Json)
        .map_err(|_| StatusCode::BAD_GATEWAY)
}
```

Field name 使用 Rust 原生 `snake_case` identifier（未設定 `rename_all`），且同時 derive `Deserialize`，因此這些型別也可作為 request body。此 feature 為 opt-in：不引入新的 dependency，停用時沒有任何成本。

---

## `OnvifSession`

`OnvifSession` 建立時呼叫一次 `GetCapabilities`，在內部快取所有 service URL，並將每個 operation 暴露為一行即可完成的呼叫，任何地方都不需要 URL 參數。

### 建立 session

```rust
use oxvif::{OnvifSession, OnvifError};

#[tokio::main]
async fn main() -> Result<(), OnvifError> {
    let session = OnvifSession::builder("http://192.168.1.100/onvif/device_service")
        .with_credentials("admin", "password")
        .with_clock_sync()   // 讓 WS-Security timestamp 與裝置時鐘同步
        .build()
        .await?;

    // Capabilities 已經快取，不需額外的 round-trip
    let caps = session.capabilities();

    let profiles = session.get_profiles().await?;
    let uri      = session.get_stream_uri(&profiles[0].token).await?;
    println!("RTSP: {}", uri.uri);

    let status = session.ptz_get_status(&profiles[0].token).await?;
    println!("Pan: {:?}  Tilt: {:?}", status.pan, status.tilt);

    Ok(())
}
```

### Builder 方法

| 方法 | 說明 |
|---|---|
| `OnvifSession::builder(device_url)` | 開始建立 session |
| `.with_credentials(username, password)` | 啟用 WS-Security `UsernameToken` 驗證 |
| `.with_clock_sync()` | 先呼叫 `GetSystemDateAndTime` 並套用 UTC offset，避免裝置 clock skew 導致驗證失敗 |
| `.with_transport(transport)` | 替換 HTTP transport（供單元測試使用） |
| `.build().await` | 建立連線、同步時間（若有設定）、呼叫 `GetCapabilities`，回傳 `OnvifSession` |
| `.build_with_report().await` | 相同初始化；回傳 `(OnvifSession, SessionBuildReport)`，失敗時回傳 boxed `SessionBuildFailure`，內含原始 error 與 report |

`build_with_report` 依序記錄 `clock_read`、`capabilities`、`services_fallback`，
包含耗時毫秒、受控 error class、可取得的 clock offset，以及 service URL 來源
（`configured`、`capabilities`、`services_fallback`、`missing`）。Report 不保留
URL／body／Fault 文字。成功的 String transport result 無法得知 HTTP status；
已知的 HTTP error status 則可記錄。Clock 與 capabilities 失敗仍會中止；選用的
GetServices 失敗會出現在 report 中，但初始化仍然成功。既有 URL 不會被覆蓋。

```rust,no_run
# use oxvif::OnvifSession;
# async fn example() {
match OnvifSession::builder("http://camera/onvif/device_service")
    .with_clock_sync().build_with_report().await
{
    Ok((session, report)) => { println!("{:?}", report); let _ = session; }
    Err(failure) => println!("{:?}", failure.report),
}
# }
```

此獨立 report 在 `serde` feature 下可序列化。需要原始 typed cause 時，請明確檢查
`failure.error`；其中可能包含敏感的 wire 資料。`HealthCheck::run_with_session_report`
同樣回傳 `(HealthReport, SessionBuildReport)`，不增加流量，也不改變既有 HealthReport
的 shape。HealthReport／capture 仍保留原有的診斷細節。

Client trace 現在只記錄固定的 operation Action、耗時、serialized request／returned
text 的 byte count，以及受控的 transport error class。收到 String 不代表 SOAP 成功
或特定 HTTP status；這些計數的單位是 SOAP exchange，不是 Digest HTTP request。
明確啟用的 capture API 仍保留 wire 證據。選定 credential 的去敏並不是通用的
secret／PII sanitizer；分享前請先審查 capture，原始實機 capture 請放在 checkout 之外。

### Session accessor

| 方法 | 說明 |
|---|---|
| `session.capabilities()` | 回傳快取的 `&Capabilities`，不執行網路呼叫 |
| `session.client()` | 直接存取底層 `&OnvifClient`（例如使用 custom transport 或細緻的 URL 路由） |

`OnvifSession` 委派每個 `OnvifClient` 方法，完整方法清單見以下各章節（Device、Media、PTZ、Imaging、OSD、Events、Recording、Search、Replay）。

---

## `OnvifClient`

`OnvifClient` 為 stateless 且 clone 成本低，可安全地包在 `Arc` 中跨 thread 共用。
Service URL 由呼叫端管理（透過 `get_capabilities()` 或 `get_services()` 取得），
因此可完整控制每次呼叫的路由。

參數應傳 literal string，不要預先 escape XML。共用序列化會 escape markup，並以
character reference 表示 CR、LF、tab 資料，使這些字元在 XML text／attribute
normalization 後仍得以保留。各欄位的有效性與裝置端檢查仍然適用。包含這些資料字元的
既有 bytewise fixture 需改用新的 reference 寫法；公開 signature 與一般值不變。
此修正不處理仍略過共用 serializer 或使用 legacy token extraction 的 mock 路徑。

### Constructor 與 builder 方法

| 方法 | 說明 |
|---|---|
| `OnvifClient::new(device_url)` | 連線至 `device_url` 的裝置（例如 `http://192.168.1.100/onvif/device_service`） |
| `.with_credentials(username, password)` | 啟用 WS-Security `UsernameToken` 驗證 |
| `.with_utc_offset(offset_secs: i64)` | 裝置時鐘與本機 UTC 不同時，調整 WS-Security timestamp |
| `.with_transport(Arc<dyn Transport>)` | 替換預設 HTTP transport（用於單元測試） |

```rust
// 送出需要驗證的請求前，先同步裝置時鐘
let client = OnvifClient::new("http://192.168.1.100/onvif/device_service");
let dt = client.get_system_date_and_time().await?;
let client = client
    .with_credentials("admin", "secret")
    .with_utc_offset(dt.utc_offset_secs());
```

---

## WS-Discovery

不需事先知道 IP 位址，即可找出本機網路上的 ONVIF 攝影機。

```rust
use std::time::Duration;
use oxvif::discovery;

let devices = discovery::probe(Duration::from_secs(3)).await;

for d in &devices {
    println!("Found: {}", d.endpoint);
    for addr in &d.xaddrs {
        println!("  XAddr: {addr}");          // 以此作為 device_url
    }
    for scope in &d.scopes {
        println!("  Scope: {scope}");         // 例如 "onvif://www.onvif.org/name/Camera1"
    }
}
```

**`DiscoveredDevice` 欄位：**

| 欄位 | 型別 | 說明 |
|---|---|---|
| `endpoint` | `String` | 唯一的 endpoint URN（例如 `uuid:...`） |
| `types` | `Vec<String>` | WS-Discovery type（例如 `NetworkVideoTransmitter`） |
| `scopes` | `Vec<String>` | ONVIF scope（name、location、hardware 等） |
| `xaddrs` | `Vec<String>` | Device service URL；將第一個傳入 `OnvifClient::new` |

`probe` 發生 I/O error 時回傳空 `Vec`，不會 panic。

### Unicast probe

Multicast 無法跨越路由器。若已知裝置位址，可直接對其送出 probe：

```rust
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;
use oxvif::discovery::{self, UnicastProbeOptions};

// 單一位址。`probe_unicast` 發生 I/O error 時回傳空 Vec；
// `probe_unicast_result` 則回傳該 error。
let ip: IpAddr = "192.168.1.100".parse()?;
let devices = discovery::probe_unicast_result(ip, Duration::from_secs(2)).await?;

// 一組位址，以受限的送出速率及總期限進行。
// 預設：每 20 ms 一個位址，最後一批回覆等待 2 s，總計 30 s。
let targets = (1..=254).map(|host| IpAddr::V4(Ipv4Addr::new(192, 168, 1, host)));
let options = UnicastProbeOptions::default().with_deadline(Duration::from_secs(15));
let report = discovery::probe_unicast_targets(targets, &options).await?;
for found in &report.devices {
    println!("{} answered from {:?}", found.device.endpoint, found.responders);
}
```

`probe_unicast_targets` 僅對呼叫端列出的位址送出 probe，不會依本機網路介面推導子網路。每個位址族各綁定一個 socket，回覆依 endpoint 合併（規則與 `probe` 相同），並於 `responders` 記錄每則回覆的來源位址。期限內未及送出的位址列於 `report.not_probed`。系統拒絕送出的位址（例如廣播位址）列於 `report.send_failures`，掃描會繼續進行。socket 無法綁定或接收失敗時回傳 `Err`。

### Multicast discovery 找不到裝置時

`probe` 或 `probe_rounds` 回傳空結果，或 `probe_result` 回傳 `Ok` 且清單為空，並不代表沒有攝影機回應。以下兩種情況已在 WSL2 下的 Ubuntu 20.04 實測；第一種的對象是放在獨立 network namespace 中的替身攝影機（oxvif 的 mock discovery responder）：

- **主機防火牆預設拒絕新的入站流量。** 啟用 ufw 且維持其預設的 `deny incoming` 時，`probe_result` 回傳 `Ok`，但沒有任何裝置。替身攝影機其實有回應：回覆已抵達主機，kernel 也為它記錄了一行來源埠為 3702 的 `UFW BLOCK`。Multicast probe 的回覆來自攝影機本身的位址，connection tracking 無法將其對應到送往 multicast 群組的封包，因此防火牆將其視為新的入站流量。允許來自攝影機子網路、來源埠 3702 的 UDP 後即恢復正常。請以 root 執行，並將 `10.77.0.0/24` 換成攝影機所在的子網路：

  ```sh
  ufw allow proto udp from 10.77.0.0/24 port 3702
  ```

  未加上該規則時，`probe_unicast_targets`（見上節）仍能找到替身攝影機，因為 unicast probe 的回覆來自 probe 送達的位址，connection tracking 能夠對應。
- **WSL2 的預設 NAT 模式。** 在 WSL 內呼叫 `probe_result` 回傳 `Ok`，但沒有任何裝置；在同一區網的 Windows 主機上執行相同呼叫則找到 181 台。請改在 Windows 主機上執行 discovery。Unicast probe 能否穿過 WSL2 的 NAT 尚未實測。

Docker 網路、firewalld 及自行撰寫的 nftables 規則均未實測。

---

## Device Service 方法

### `get_capabilities() -> Result<Capabilities, OnvifError>`

取得所有 service endpoint URL 與 feature flag。**務必最先呼叫此方法。**

```rust
let caps = client.get_capabilities().await?;

let _ = caps.device.url;        // Device management service
let _ = caps.media.url;         // Media service（profile / stream URI）
let _ = caps.ptz.url;           // PTZ service
let _ = caps.events.url;        // Events service
let _ = caps.imaging.url;       // Imaging service
let _ = caps.analytics.url;     // Analytics service
let _ = caps.media2.url;        // Media2 service（許多攝影機為 None，請改用 GetServices）

let _ = caps.device.system.firmware_upgrade;
let _ = caps.device.security.tls_1_2;
let _ = caps.device.security.dot1x;          // 來自 Security/Extension/Extension
let _ = caps.media.streaming.rtp_rtsp_tcp;
let _ = caps.events.ws_pull_point;
```

`SecurityCapabilities` 完整對應 `tt:SecurityCapabilities` 在三個層級中宣告的全部十二個成員。`username_token` **不在**其中，已於 0.15.0 移除：ONVIF 只在 *service* 層級的型別宣告這個名稱，因此請從 `device_get_service_capabilities().security` 讀取。

### 各 service 的 capabilities：`*_get_service_capabilities()`

`get_capabilities()` 回答的是**有哪些 service，以及其 URL**。每個 service 另有自己的 `GetServiceCapabilities`，回答**該 service 能做什麼**；十個都已實作：

| 方法 | 回傳型別 |
|---|---|
| `device_get_service_capabilities()` | `DeviceServiceCapabilities` |
| `media_get_service_capabilities(media_url)` | `MediaServiceCapabilities` |
| `media2_get_service_capabilities(media2_url)` | `Media2ServiceCapabilities` |
| `ptz_get_service_capabilities(ptz_url)` | `PtzServiceCapabilities` |
| `imaging_get_service_capabilities(imaging_url)` | `ImagingServiceCapabilities` |
| `events_get_service_capabilities(events_url)` | `EventsServiceCapabilities` |
| `recording_get_service_capabilities(recording_url)` | `RecordingServiceCapabilities` |
| `search_get_service_capabilities(search_url)` | `SearchServiceCapabilities` |
| `replay_get_service_capabilities(replay_url)` | `ReplayServiceCapabilities` |
| `analytics(analytics_url)?.capabilities()` | `analytics::AnalyticsSupport` |

Analytics 並非透過 `OnvifClient` 的 `*_get_service_capabilities` 方法取得，而是經由 `analytics` module：`OnvifClient::analytics(url)` 或 `OnvifSession::analytics().await` 回傳 `analytics::AnalyticsService`，再由其 `capabilities()` 送出 `GetServiceCapabilities`。

```rust
let caps = client.device_get_service_capabilities().await?;

let _ = caps.security.tls1_2;                 // Option<bool>
let _ = caps.security.max_users;              // Option<u32>
let _ = caps.system.user_config_not_supported;
let _ = caps.misc.map(|m| m.auxiliary_commands);  // SendAuxiliaryCommand 接受哪些命令
```

**每個 flag 都是 `Option<bool>`，而不是 `bool`。** `None` 表示裝置沒有提到該 attribute；`Some(false)` 表示裝置明確回答「否」。兩者是不同的答案，若合併處理，就失去詢問的意義：韌體從未描述的功能，與韌體明確拒絕的功能並不相同。`get_capabilities()` 回傳的裝置層級 `Capabilities` 使用單純的 `bool`，無法做此區分，因此兩組 capabilities 是不同的型別。

List-valued attribute 是刻意的例外：它們是 `Vec<_>`，缺少時為空，因為對 list 而言，「缺少」與「存在但為空」都代表*沒有任何項目*。

有幾個欄位型別看起來不對，實際上是正確的：

- `RecordingServiceCapabilities::max_recordings` 是 `f32`：雖然看起來像計數，但 schema 中是 `xs:float`。
- `Media2ServiceCapabilities::webrtc` 是 `Option<u32>`，代表 **session 數量**。`Some(0)` 表示裝置描述了 WebRTC，但不提供任何並行 session。
- `RecordingServiceCapabilities::onboard_storage` 的 schema 預設值為 `true`，但 oxvif **不會**套用此預設。若要採用 schema 的行為，而不是裝置未回答的狀態，請讀取 `onboard_storage.unwrap_or(true)`。

### `get_services() -> Result<Vec<OnvifService>, OnvifError>`

當 `caps.media2.url` 為 `None` 時作為 fallback：

```rust
let caps = client.get_capabilities().await?;
let media2_url = match caps.media2.url.clone() {
    Some(url) => Some(url),
    None => client
        .get_services()
        .await?
        .into_iter()
        .find(|s| s.is_media2())
        .map(|s| s.url),
};
```

> **對 Profile G 而言，`OnvifSession` 會替你完成這件事。** 部分攝影機只透過
> `GetServices` 公告 recording / search / replay service，而不在 `GetCapabilities`
> 的 extension 中公告。`OnvifSession::build` 會自動從 `GetServices` 補齊缺少的
> service，因此 `get_recordings` / `search_recordings` / `get_replay_uri` 在這類
> 裝置上不需手動 fallback 即可運作。

### `get_system_date_and_time() -> Result<SystemDateTime, OnvifError>`

取得裝置時鐘。計算 offset 以保持 WS-Security timestamp 同步。

```rust
let dt = client.get_system_date_and_time().await?;
let offset = dt.utc_offset_secs();   // device_utc − local_utc
```

### `get_device_info() -> Result<DeviceInfo, OnvifError>`

```rust
let info = client.get_device_info().await?;
// info.manufacturer、info.model、info.firmware_version、info.serial_number
```

### Hostname 方法

| 方法 | 說明 |
|---|---|
| `get_hostname()` | 回傳 `Hostname { from_dhcp: bool, name: Option<String> }` |
| `set_hostname(name: &str)` | 設定靜態 hostname |

### NTP 方法

| 方法 | 說明 |
|---|---|
| `get_ntp()` | 回傳 `NtpInfo { from_dhcp: bool, servers: Vec<String> }` |
| `set_ntp(from_dhcp: bool, servers: &[&str])` | 設定 NTP server |

### `system_reboot() -> Result<String, OnvifError>`

啟動裝置重新開機，並回傳裝置的資訊訊息。

### `get_scopes() -> Result<Vec<String>, OnvifError>`

回傳裝置的 scope URI，也就是描述裝置名稱、位置、硬體型號與能力的字串
（例如 `"onvif://www.onvif.org/name/Camera1"`）。補齊 Profile S 的涵蓋範圍。

```rust
let scopes = client.get_scopes().await?;
for s in &scopes {
    println!("{s}");
}
```

### `set_scopes(scopes) -> Result<(), OnvifError>`

以 `scopes: &[&str]` 取代裝置中*可設定*的 scope。裝置回報為不可設定的 fixed scope 不受影響。

### `set_system_date_and_time(req) -> Result<(), OnvifError>`

設定時鐘：手動或 NTP，並可指定 timezone 與 DST。參數為 `SetDateTimeRequest`；請搭配 `get_system_date_and_time()` 使用。

### 使用者管理

| 方法 | 說明 |
|---|---|
| `get_users()` | 列出所有已設定的使用者帳號（username 與 access level） |
| `create_users(users)` | 建立帳號；`users` 為 `&[(&str, &str, &str)]`（username、password、level） |
| `delete_users(usernames)` | 依 username 刪除帳號 |
| `set_user(username, password, level)` | 修改既有帳號；`password = None` 時維持原密碼 |

### 網路設定

| 方法 | 說明 |
|---|---|
| `get_network_interfaces()` | 列出網路介面及其 IP/MAC/MTU 資訊 → `Vec<NetworkInterface>` |
| `set_network_interfaces(token, config)` | 以 `&NetworkInterfaceConfig` 更新 IPv4 和／或 IPv6 設定；回傳 `bool`（是否需要重新開機） |
| `get_network_protocols()` | 列出已啟用的 protocol（HTTP/HTTPS/RTSP 與 port）→ `Vec<NetworkProtocol>` |
| `set_network_protocols(protocols)` | 啟用／停用 protocol；`protocols` 為 `&[(&str, bool, &[u32])]` |
| `get_dns()` | DNS server 與 DHCP flag → `DnsInformation` |
| `set_dns(from_dhcp, servers)` | 設定 DNS server |
| `get_network_default_gateway()` | Default gateway 位址 → `NetworkGateway` |
| `set_network_default_gateway(ipv4_addresses)` | 取代 IPv4 default gateway 清單 |
| `get_discovery_mode()` | 目前的 WS-Discovery mode（`"Discoverable"` / `"NonDiscoverable"`） |
| `set_discovery_mode(mode)` | 變更 WS-Discovery mode |

### 系統與 I/O

| 方法 | 說明 |
|---|---|
| `get_system_log(log_type)` | 取得裝置 log（`"System"` 或 `"Access"`）→ `SystemLog` |
| `get_system_uris()` | Syslog / support-info / system-backup 的下載 URI → `SystemUris` |
| `set_system_factory_default(default_type)` | 回復原廠設定：`"Hard"`（完整）或 `"Soft"`（保留網路設定） |
| `start_firmware_upgrade()` | 開始韌體更新（upload-URI 流程）→ `FirmwareUpgradeStart`（upload URI 與時間資訊） |
| `start_system_restore()` | 開始系統還原（upload-URI 流程）→ `SystemRestoreStart` |
| `get_relay_outputs()` | 列出 relay output port → `Vec<RelayOutput>` |
| `set_relay_output_state(token, state)` | 設定 relay 電氣狀態（`"active"` / `"inactive"`） |
| `set_relay_output_settings(token, mode, delay, idle)` | 設定 relay 的 mode／delay／idle state |
| `get_digital_inputs(deviceio_url)` | 列出 digital input port → `Vec<DigitalInput>`；**使用 DeviceIO endpoint**，見下文 |
| `get_storage_configurations()` | 列出 SD/NAS 儲存位置 → `Vec<StorageConfiguration>` |
| `set_storage_configuration(token, ...)` | 建立或更新一筆 storage configuration |

`get_digital_inputs` 是此表中唯一**不**送往 device service 的方法。Digital input 位於 DeviceIO，因此它接受 DeviceIO endpoint：

```rust
let caps = client.get_capabilities().await?;
let deviceio = caps.device_io.url.as_deref().unwrap();
for input in client.get_digital_inputs(deviceio).await? {
    println!("{} idle={}", input.token, input.idle_state);
}
```

沒有公告 DeviceIO endpoint 的裝置並未實作此 operation。若 `caps.device_io.url` 為 `None`，請改用 `get_services()` 尋找 `OnvifService::is_device_io()`：部分韌體只在該處列出 DeviceIO，而不在 `GetCapabilities` 中列出。`OnvifSession::get_digital_inputs()` 會替你完成這兩個步驟。

上表的三個 relay-output 方法確實是 device service 的 operation，即使 DeviceIO 也提供它們：`deviceio.wsdl` 以 device service 自身的 element 定義這些 message。

---

## Media Service（Media1）方法

`media_set_synchronization_point(url, profile_token)`（亦提供 `OnvifSession`
wrapper）請求所選 profile 的關聯串流同步。Service 選擇、Mock 僅收件確認政策及
真實串流驗證限制，詳見 [Media synchronization 指南](docs/media-synchronization_zh.md)。

所有 Media1 方法均使用 `caps.media.url` 的 `media_url`。

### Profile 管理

| 方法 | 回傳 | 說明 |
|---|---|---|
| `get_profiles(media_url)` | `Vec<MediaProfile>` | 列出全部 profile |
| `get_profile(media_url, token)` | `MediaProfile` | 取得單一 profile |
| `create_profile(media_url, name, token)` | `MediaProfile` | 建立新的空 profile |
| `delete_profile(media_url, token)` | `()` | 刪除非 fixed 的 profile |
| `add_video_encoder_configuration(media_url, profile_token, config_token)` | `()` | 將 encoder configuration 綁定至 profile |
| `remove_video_encoder_configuration(media_url, profile_token)` | `()` | 解除 encoder configuration 綁定 |
| `add_video_source_configuration(media_url, profile_token, config_token)` | `()` | 將 video source 綁定至 profile |
| `remove_video_source_configuration(media_url, profile_token)` | `()` | 解除 video source 綁定 |

### 串流

```rust
let profiles = client.get_profiles(&media_url).await?;

let rtsp = client.get_stream_uri(&media_url, &profiles[0].token).await?;
println!("RTSP: {}", rtsp.uri);

let snap = client.get_snapshot_uri(&media_url, &profiles[0].token).await?;
println!("Snapshot: {}", snap.uri);
```

### Video source 與 encoder configuration

| 方法 | 說明 |
|---|---|
| `get_video_sources(media_url)` | 實體 video input |
| `get_video_source_configurations(media_url)` | Crop/position 視窗設定 |
| `get_video_source_configuration(media_url, token)` | 依 token 取得單一 VSC |
| `set_video_source_configuration(media_url, config)` | 將 VSC 寫回裝置 |
| `get_video_source_configuration_options(media_url, token)` | 有效的 bounds range |
| `get_video_encoder_configurations(media_url)` | Codec / resolution / bitrate 設定 |
| `get_video_encoder_configuration(media_url, token)` | 依 token 取得單一 VEC |
| `set_video_encoder_configuration(media_url, config)` | 將 VEC 寫回裝置 |
| `get_video_encoder_configuration_options(media_url, token)` | 有效的 resolution/bitrate/fps range |

```rust
let mut enc = client.get_video_encoder_configuration(media_url, &token).await?;
if let Some(rc) = enc.rate_control.as_mut() {
    rc.bitrate_limit = 2048;   // 2 Mbps
}
client.set_video_encoder_configuration(media_url, &enc).await?;
```

---

## Media2 方法

`set_synchronization_point_media2(url, profile_token)` 提供對應的 Media2 請求，
並有 session wrapper 與獨立的 Mock opt-in。它不是 Events subscription 的同步操作；
參閱 [Media synchronization 指南](docs/media-synchronization_zh.md)。

Media2（`ver20/media/wsdl`）是 Media1 的後繼介面，原生支援 H.265，且 encoder configuration 結構較為簡化。所有 Media2 方法使用 `media2_url`。

0.17 起：Media2 幀率限制改用 `f32`，保留小數；已提供但格式錯誤的 rate control 會回傳錯誤。
詳見 [Rust／JSON 遷移與 Media1 mock 政策](docs/media2-frame-rate_zh.md)。
Mock 現在以原子方式驗證完整的 encoder 寫入，並共用 options／write 限制；capacity
依 source configuration 選擇。詳見 [encoder 契約](docs/mock-server_zh.md#622-encoder-configuration-契約)。

### Media1 與 Media2 的主要差異

| 特性 | Media1 | Media2 |
|---|---|---|
| H.265 | 讀取為 `VideoEncoding::H265`；`set_video_encoder_configuration` 拒絕寫入 | 原生 `VideoEncoding::H265` |
| Encoder config | Nested `H264`/`H265` sub-struct | 扁平：`gov_length` 與 `profile` 是 top-level field，wire 上為 XML **attribute** |
| `GetStreamUri` response | `<MediaUri>` wrapper | 只有 `<Uri>` string |
| 寫入操作 | 需要 `<ForcePersistence>true` | 無 `ForcePersistence` |

### Media2 方法參考

| 方法 | 回傳 | 說明 |
|---|---|---|
| `get_profiles_media2(url)` | `Vec<MediaProfile2>` | 列出 profile 與其關聯 configuration（`Type=All`） |
| `get_stream_uri_media2(url, token)` | `String` | RTSP URI |
| `get_snapshot_uri_media2(url, token)` | `String` | HTTP snapshot URI |
| `get_video_source_configurations_media2(url)` | `Vec<VideoSourceConfiguration>` | |
| `set_video_source_configuration_media2(url, config)` | `()` | |
| `get_video_source_configuration_options_media2(url, token)` | `VideoSourceConfigurationOptions` | |
| `get_video_encoder_configurations_media2(url)` | `Vec<VideoEncoderConfiguration2>` | 扁平、支援 H.265 的 configuration |
| `get_video_encoder_configuration_media2(url, token)` | `VideoEncoderConfiguration2` | |
| `set_video_encoder_configuration_media2(url, config)` | `()` | |
| `get_video_encoder_configuration_options_media2(url, token)` | `VideoEncoderConfigurationOptions2` | |
| `get_video_encoder_instances_media2(url, config_token)` | `VideoEncoderInstances` | Encoder capacity |
| `create_profile_media2(url, name)` | `String` | 建立 profile，回傳新 token |
| `delete_profile_media2(url, token)` | `()` | |
| `add_configuration_media2(url, profile, kind, token)` | `()` | 將 configuration 綁定至 profile |
| `remove_configuration_media2(url, profile, kind, token)` | `()` | 解除綁定 |
| `get_metadata_configurations_media2(url, config_token, profile_token)` | `Vec<MetadataConfiguration>` | |
| `set_metadata_configuration_media2(url, config)` | `()` | |
| `get_metadata_configuration_options_media2(url, config_token, profile_token)` | `MetadataConfigurationOptions` | |
| `get_audio_source_configurations_media2(url)` | `Vec<AudioSourceConfiguration>` | |
| `get_audio_encoder_configurations_media2(url)` | `Vec<AudioEncoderConfiguration>` | |
| `get_audio_encoder_configuration_options_media2(url, config_token)` | `AudioEncoderConfigurationOptions` | |
| `set_audio_encoder_configuration_media2(url, config)` | `()` | |
| `get_audio_output_configurations_media2(url)` | `Vec<AudioOutputConfiguration>` | |
| `get_audio_decoder_configurations_media2(url)` | `Vec<AudioDecoderConfiguration>` | |
| `get_video_source_modes_media2(url, video_source_token)` | `Vec<VideoSourceMode>` | Sensor mode |
| `set_video_source_mode_media2(url, source_token, mode_token)` | `bool` | 裝置需要重新開機時為 `true` |

---

### 依服務識別的媒體讀取

使用 `OnvifSession::media_catalogue`，搭配 `MediaSelection::Media1`、`Media2`
或 `Auto`。Auto 先嘗試已公告的 Media2 endpoint；缺少 endpoint，或收到具正確
namespace 的 unsupported-action Fault 時，再嘗試 Media1。Catalogue 會記錄每次嘗試，
以及所選 URL 的來源。驗證、transport、endpoint 政策及回應格式錯誤會中止選擇。

```rust
use oxvif::media_workflow::{MediaSelection, StreamRequest};

let catalogue = session.media_catalogue(MediaSelection::Auto).await?;
let profile = catalogue.select(Some(profile_token))?;
let stream = session.media_stream_uri(&profile, StreamRequest::Rtsp).await?;
let snapshot = session.media_snapshot_uri(&profile).await?;
let encoders = session.media_compatible_video_encoders(&profile).await?;
```

Profile handle 保留所選的 service 與 opaque token。各服務原生的 profile 與 encoder
型別保留來源及 configuration 的身分。`profiles_for_source` 依底層 source token
篩選。未提供 token 的選擇必須恰好只有一個 profile。URI 請求支援 RTSP interleaving、
UDP unicast、UDP multicast 與 HTTP tunneling。使用 `media_stream_uri_with_capabilities`
可依所選 service 回報的 capabilities，拒絕明確不可用的傳輸方式。取得 URI 只能確認
裝置對該請求的回應；能否播放需另行觀測。

依服務識別的讀取使用已設定的裝置 origin。若裝置的 media service 位於其他 origin，
請使用 `OnvifSessionBuilder::with_endpoint_policy` 並明確列出受信任的 origin。

## PTZ 方法

所有 PTZ 方法使用 `caps.ptz.url` 的 `ptz_url`。座標採用 ONVIF 正規化範圍：pan/tilt `[-1.0, 1.0]`、zoom `[0.0, 1.0]`。

| 方法 | 說明 |
|---|---|
| `ptz_absolute_move(ptz_url, profile_token, pan, tilt, zoom)` | 移動至絕對位置 |
| `ptz_relative_move(ptz_url, profile_token, pan, tilt, zoom)` | 依 offset 相對移動 |
| `ptz_continuous_move(ptz_url, profile_token, pan, tilt, zoom)` | 開始連續移動 |
| `ptz_stop(ptz_url, profile_token)` | 停止所有移動 |
| `ptz_get_presets(ptz_url, profile_token)` | 列出所有已儲存的 preset 位置 |
| `ptz_goto_preset(ptz_url, profile_token, preset_token)` | 移動至已儲存的 preset |
| `ptz_set_preset(ptz_url, profile_token, name, token)` | 將目前位置儲存為 preset |
| `ptz_remove_preset(ptz_url, profile_token, preset_token)` | 刪除 preset |
| `ptz_get_status(ptz_url, profile_token)` | 目前的 pan/tilt/zoom 位置與移動狀態 |
| `ptz_get_configurations(ptz_url)` | 列出所有 PTZ configuration |
| `ptz_get_configuration(ptz_url, token)` | 依 token 取得單一 PTZ configuration |
| `ptz_set_configuration(ptz_url, config, force_persist)` | 將 PTZ configuration 寫回裝置 |
| `ptz_get_configuration_options(ptz_url, token)` | PTZ configuration 的有效 timeout range |
| `ptz_get_nodes(ptz_url)` | 列出 PTZ node（capabilities、preset 數量、是否支援 home） |
| `ptz_get_compatible_configurations(ptz_url, profile_token)` | 裝置對此 profile 可接受的 configuration |
| `ptz_goto_home_position(ptz_url, profile_token, speed)` | 移動至已設定的 home position |
| `ptz_set_home_position(ptz_url, profile_token)` | 將目前位置儲存為 home |
| `ptz_get_service_capabilities(ptz_url)` | PTZ service 支援哪些功能 |
| `ptz_get_preset_tours(ptz_url, profile_token)` | 列出已儲存的 guard tour |
| `ptz_get_preset_tour(ptz_url, profile_token, tour_token)` | 依 token 取得單一 tour |
| `ptz_get_preset_tour_options(ptz_url, profile_token, tour_token)` | 裝置可接受哪些 tour |
| `ptz_create_preset_tour(ptz_url, profile_token)` | 建立空 tour，回傳其 token |
| `ptz_modify_preset_tour(ptz_url, profile_token, tour)` | 將 tour 寫回裝置 |
| `ptz_operate_preset_tour(ptz_url, profile_token, tour_token, op)` | 啟動／停止／暫停 tour |
| `ptz_remove_preset_tour(ptz_url, profile_token, tour_token)` | 刪除 tour |
| `ptz_send_auxiliary_command(ptz_url, profile_token, data)` | 依 profile 控制 wiper / washer / IR lamp |

```rust
// 儲存目前位置
let token = client.ptz_set_preset(ptz_url, &profile, Some("Entrance"), None).await?;

// 查詢位置
let status = client.ptz_get_status(ptz_url, &profile).await?;
println!("pan={:?} tilt={:?} zoom={:?} state={}",
    status.pan, status.tilt, status.zoom, status.pan_tilt_status);
```

**`PtzStatus` 欄位：** `pan`、`tilt`、`zoom`（`Option<f32>`）、`pan_tilt_status`、`zoom_status`（`String`，`"IDLE"` 或 `"MOVING"`）、`utc_time`（`Option<String>`）、`error`（`Option<String>`，裝置的 fault 描述，若有）。

### 音訊設定與對講

`session.audio_configurations(service)` 選擇一個 Media binding。提交明確的替換值之前，
請先讀取 source、output 與 decoder 的 configuration 及 options。Configuration、profile
與硬體 token 彼此分開。Output level 使用裝置回傳的有號範圍。Decoder codec options
描述裝置可接收的格式，並不會在 SOAP decoder configuration 中選定 codec。寫入會保留
觀察到的 use count，並回傳獨立的讀回結果。

啟用選用的 `talkback` feature 後，`stream_probe::talkback::Talkback::channel` 會建立
一個 owner 與 16 幀的輸入佇列。請送入 8 kHz、單聲道、每幀 20 ms 的 PCM。PLAY 成功後，
owner 會選擇 PCMU 送出軌道，並依時序為每一幀送出一個 RTP packet。它使用一條已驗證的
RTSP(S) 連線，預設上限為 1,500 幀或 30 秒，另有獨立的一秒 TEARDOWN 預算。首次提供的
功能是單一送出軌道的按鍵對講（push-to-talk）。

### Analytics 與錄影媒體

`session.analytics().await` 提供 capabilities，以及已安裝或支援的規則／模組。
QName 型別身分與參數順序會被保留，schema location 以資料形式回傳。
`analytics::MetadataDocument::parse` 接受完整且有界的 MetadataStream 文件，並保留
內容豐富的事件。

`session.recording_timeline()` 提供摘要、錄影資訊、指定時刻的 attribute，以及
自行擁有的事件搜尋。請使用帶時區的 `RecordingTimestamp` 值。事件搜尋沿用錄影搜尋的
預算與 EndSearch 清理，包含部分結果與明確取消。

`session.recording_exports()` 會將匯出啟動到裝置既有的 storage configuration，並持有
其 operation token。進度查詢與取消是各自獨立的呼叫。選用的 `recording-download`
feature 接受另行信任的 HTTP(S) 檔案 URL，限制傳輸的位元組數與時間，且只在呼叫端的
本機目的地可用時才發佈檔案。SOAP 中的檔名是遠端資料，絕不會被當作本機路徑或下載 URL。

### Media2 疊加與隱私遮罩

`session.media2_overlays(video_source_configuration_token)` 將 OSD 與遮罩操作綁定至
已解析的 Media2 endpoint 與單一 video-source configuration。提供編輯功能前，請先讀取
`capabilities`、`osd_options` 或 `mask_options`。文字 OSD 支援標準的純文字／日期／時間
欄位。影像可以讀取與移除。遮罩設定使用正規化多邊形，以及裝置回報的效果與色彩選項。

建立、設定與刪除會先對所選 configuration 進行預檢，並回傳裝置的確認回應及獨立的讀回
結果。回覆遺失或無效時回傳 `OutcomeUnknown`；再次寫入前，請先讀取 configuration 以
確認現況。共用同一 source configuration 的 profile 可能顯示相同的 overlay。在回報
`SingleColorOnly` 的裝置上，設定某個遮罩的顏色可能會一併更新共用該 video source 的
其他遮罩。

### 型別化 PTZ 移動

使用 `ptz_motion_capabilities` 讀取 configuration 預設值，以及該 configuration 回報的
操作空間與 timeout 限制。將所選 profile 取得的這些證據傳給 `ptz_move`。`PtzMotion`
支援絕對、相對與連續移動，以及分軸 Stop。`PtzVector` 包含可省略的 pan/tilt 與 zoom
群組，只有提供的群組會被序列化。呼叫端可指定座標空間、速度覆寫或連續移動 timeout。

Client 在送出請求前會檢查數值是否有限，以及是否在回報的限制內。未回報的限制維持未知。
未回報的空間中的座標由裝置驗證。實體移動由明確的 Stop 與裝置的 operation timeout 控制。

### Preset tour

Preset tour 是儲存在裝置上的 guard tour：攝影機在無人操作下依序走過的一串命名停留點。
先建立空 tour，填入內容，再啟動它。

```rust
use oxvif::{
    PtzPresetTour, PtzPresetTourDirection, PtzPresetTourOperation,
    PtzPresetTourPresetDetail, PtzPresetTourSpot, PtzPresetTourStartingCondition,
    PtzPresetTourState, PtzPresetTourStatus,
};

// 此裝置可接受的範圍：超出範圍的停留點會收到 fault，
// 而不會被自動限縮到範圍內。
let opts = client.ptz_get_preset_tour_options(ptz_url, &profile, None).await?;
println!("directions: {:?}", opts.starting_condition.directions);
println!("stay time:  {:?}", opts.tour_spot.stay_time);

let token = client.ptz_create_preset_tour(ptz_url, &profile).await?;

let tour = PtzPresetTour {
    token: Some(token.clone()),
    name: Some("Night sweep".into()),
    status: PtzPresetTourStatus {
        state: PtzPresetTourState::Idle,
        current_tour_spot: None,
    },
    auto_start: true,
    starting_condition: PtzPresetTourStartingCondition {
        random_preset_order: Some(false),
        recurring_time: Some(2),
        recurring_duration: None,
        direction: Some(PtzPresetTourDirection::Forward),
    },
    tour_spots: vec![PtzPresetTourSpot {
        preset_detail: PtzPresetTourPresetDetail::PresetToken("Preset_1".into()),
        speed: None,
        stay_time: Some("PT15S".into()),
    }],
};
client.ptz_modify_preset_tour(ptz_url, &profile, &tour).await?;

client
    .ptz_operate_preset_tour(ptz_url, &profile, &token, PtzPresetTourOperation::Start)
    .await?;
```

建立 tour 之前，有兩件關於型別的事值得先知道：

- **`PtzPresetTour::token` 是 `Option<String>`。** 在 schema 中，`tt:PresetTour` 的
  `@token` 是選用的（不同於 `tt:PTZPreset/@token`），因此裝置可能回傳沒有 token 的
  tour，oxvif 不會將此視為錯誤。不過，對每個指名既有 tour 的 operation，*送出*時
  仍然需要 token。
- **`PtzPresetTourPresetDetail` 是 enum，不是 struct。** 該 schema 成員是 `xs:choice`：
  `PresetToken`、`Home` 或明確的 `Position`，恰好只能有一個。若使用三個 `Option`
  欄位，就可能同時送出兩個，只換回一個沒有幫助的 fault。

`PtzPresetTourState` 與 `PtzPresetTourDirection` 都帶有 `Unknown(String)` variant。
兩個 schema 型別的名稱都以 `Extended` 結尾，廠商確實會擴充它們；無法辨識的值會被保留，
而不會讓 `ptz_get_preset_tours` 變成 `Err`。

### Auxiliary command：其實有兩個

`ptz_send_auxiliary_command(ptz_url, profile_token, data)` 與
`send_auxiliary_command(command)` 是**不同的 ONVIF operation**，只是名稱相同。前者屬於
PTZ service，以 media profile 為範圍，並回傳裝置的回答；後者屬於 Device service，
不具備上述特性。實作 wiper 的攝影機通常實作的是 PTZ 版本，因此請優先嘗試前者。

各攝影機接受的值帶有廠商 namespace，因此 oxvif 不將其建模為 enum，而是讓它們**可被探索**：

```rust
let advertised = client
    .device_get_service_capabilities()
    .await?
    .misc
    .map(|m| m.auxiliary_commands)
    .unwrap_or_default();
// 例如 ["tt:Wiper|On", "tt:Wiper|Off", "tt:IRLamp|On", "tt:IRLamp|Off", "tt:IRLamp|Auto"]

let answer = client
    .ptz_send_auxiliary_command(ptz_url, &profile, "tt:Wiper|On")
    .await?;
```

`tt:AuxiliaryData` 在 schema 中的 `maxLength` 為 128，但 oxvif 不強制檢查：裝置會以
fault 拒絕過長的值，而 client 端的檢查會成為第二個真相來源，並逐漸與韌體脫節。


---

## Audio Service 方法

所有 audio 方法使用 `caps.media.url` 的 `media_url`。

| 方法 | 回傳 | 說明 |
|---|---|---|
| `get_audio_sources(media_url)` | `Vec<AudioSource>` | 實體 audio input（麥克風） |
| `get_audio_source_configurations(media_url)` | `Vec<AudioSourceConfiguration>` | Audio source 設定 |
| `get_audio_encoder_configurations(media_url)` | `Vec<AudioEncoderConfiguration>` | Codec / bitrate / sample rate 設定 |
| `get_audio_encoder_configuration(media_url, token)` | `AudioEncoderConfiguration` | 依 token 取得單一設定 |
| `set_audio_encoder_configuration(media_url, config)` | `()` | 將設定寫回裝置 |
| `get_audio_encoder_configuration_options(media_url, token)` | `AudioEncoderConfigurationOptions` | 有效的 encoding / bitrate / sample rate 選項 |

```rust
let sources = client.get_audio_sources(&media_url).await?;
println!("Audio inputs: {}", sources.len());

let mut enc = client.get_audio_encoder_configuration(&media_url, &token).await?;
enc.bitrate = 128;
client.set_audio_encoder_configuration(&media_url, &enc).await?;
```

**`AudioEncoderConfiguration` 欄位：** `token`、`name`、`use_count`、`encoding`（`AudioEncoding`）、`bitrate`（kbps）、`sample_rate`（kHz）、`multicast`（`Option<MulticastConfiguration>`）、`session_timeout`（`Option<String>`）、`channels`（`Option<u32>`）。

**`AudioEncoding` variant：** `G711`、`G726`、`Aac`、`Other(String)`。

0.17 起：請向目標 Media service 查詢 codec options；不同 service 的字串不可互換。
音訊 options 保留全部重複的 Items。Metadata 改用結構化的 multicast 與必要的
session timeout；舊的 Rust／JSON 欄位需要明確遷移。詳見[音訊／metadata 遷移](docs/audio-metadata_zh.md)。

---

## Imaging Service 方法

所有 imaging 方法使用 `caps.imaging.url` 的 `imaging_url`，並需要 `video_source_token`。

| 方法 | 說明 |
|---|---|
| `get_imaging_settings(imaging_url, source_token)` | 目前的 brightness、contrast、IR cut、white balance、exposure |
| `set_imaging_settings(imaging_url, source_token, settings)` | 將修改後的設定寫回 |
| `get_imaging_options(imaging_url, source_token)` | 各設定的有效範圍 |
| `imaging_get_status(imaging_url, source_token)` | 目前的 focus 位置與移動狀態 |
| `imaging_get_move_options(imaging_url, source_token)` | 有效的 focus 移動範圍 |
| `imaging_move(imaging_url, source_token, focus)` | 移動 focus：`FocusMove::Absolute`、`Relative` 或 `Continuous` |
| `imaging_stop(imaging_url, source_token)` | 停止進行中的 focus 移動 |

```rust
let mut s = client.get_imaging_settings(&imaging_url, &source_token).await?;
s.brightness = Some(70.0);
s.ir_cut_filter = Some("AUTO".into());
client.set_imaging_settings(&imaging_url, &source_token, &s).await?;
```

**`ImagingSettings` 欄位：** `brightness`、`color_saturation`、`contrast`、`sharpness`、`wb_cr_gain`、`wb_cb_gain`、`exposure_time`、`exposure_gain`、`exposure_iris`、`focus_default_speed`、`focus_near_limit`、`focus_far_limit`、`wide_dynamic_range_level`（`Option<f32>`）；`ir_cut_filter`、`white_balance_mode`、`exposure_mode`、`exposure_priority`、`backlight_compensation`、`focus_mode`、`wide_dynamic_range_mode`、`image_stabilization_mode`、`tone_compensation_mode`（`Option<String>`）。

```rust
// 將 focus 移動至絕對位置
client.imaging_move(&imaging_url, &source_token,
    &FocusMove::Absolute { position: 0.5, speed: None }).await?;

// 開始連續 autofocus 掃描
client.imaging_move(&imaging_url, &source_token,
    &FocusMove::Continuous { speed: 0.3 }).await?;
client.imaging_stop(&imaging_url, &source_token).await?;

// 查詢 focus 狀態
let status = client.imaging_get_status(&imaging_url, &source_token).await?;
println!("focus={:?}  state={}", status.focus_position, status.focus_move_status);
```

---

## OSD Service 方法

On-screen display（OSD）element 用於在 video stream 上疊加文字或影像。所有 OSD 方法使用 `caps.media.url` 的 `media_url`。

| 方法 | 回傳 | 說明 |
|---|---|---|
| `get_osds(media_url, config_token)` | `Vec<OsdConfiguration>` | 列出所有 OSD element（傳入 `None` 表示全部） |
| `get_osd(media_url, osd_token)` | `OsdConfiguration` | 依 token 取得單一 OSD |
| `set_osd(media_url, osd)` | `()` | 更新既有 OSD |
| `create_osd(media_url, osd)` | `String` | 建立新 OSD，回傳其 token |
| `delete_osd(media_url, osd_token)` | `()` | 刪除 OSD element |
| `get_osd_options(media_url, config_token)` | `OsdOptions` | 有效的 OSD type 與 position 選項 |

```rust
use oxvif::{OsdConfiguration, OsdPosition, OsdTextString};

// 在左上角建立日期／時間 overlay
let osd = OsdConfiguration {
    token: String::new(),                           // 空字串 = 由裝置指派 token
    video_source_config_token: vsc_token.clone(),
    type_: "Text".into(),
    position: OsdPosition { type_: "UpperLeft".into(), x: None, y: None },
    text_string: Some(OsdTextString {
        type_: "DateAndTime".into(),
        date_format: Some("MM/DD/YYYY".into()),
        time_format: Some("HH:mm:ss".into()),
        plain_text: None,
        font_size: Some(28),
        font_color: None,
        background_color: None,
        is_persistent_text: None,
    }),
    image_path: None,
};
let token = client.create_osd(&media_url, &osd).await?;
println!("Created OSD token: {token}");

// 列出所有 OSD
let osds = client.get_osds(&media_url, None).await?;
for o in &osds {
    println!("[{}] type={} position={}", o.token, o.type_, o.position.type_);
}
```

**`OsdConfiguration` 欄位：** `token`、`video_source_config_token`、`type_`（`"Text"` 或 `"Image"`）、`position`（`OsdPosition`）、`text_string`（`Option<OsdTextString>`）、`image_path`（`Option<String>`）。

OSD 序列化依序輸出文字成員，並使用 color／persistence attribute；自訂位置座標可完整讀回。標準的總量／各類型配額 attribute 可直接經由 `OnvifClient` 取得，`OnvifSession` 亦同。舊的 child 形式仍可讀取。

**`OsdTextString` 欄位：** `type_`、`plain_text`、`date_format`、`time_format`（`Option<String>`）、`font_size`（`Option<u32>`）、`font_color`、`background_color`（`Option<OsdColor>`）、`is_persistent_text`（`Option<bool>`）。`OsdColor` 帶有 `x`/`y`/`z` channel 值、選用的 `colorspace` URI，以及 `transparent` 程度。

**`OsdOptions` 欄位：** `max_osd`（`u32`）、`max_per_text_type`（`HashMap<String, u32>`）、`types`（`Vec<String>`）、`position_types`（`Vec<String>`）、`text_types`（`Vec<String>`）、`date_formats`（`Vec<String>`）、`time_formats`（`Vec<String>`）、`font_size_range`（`Option<(u32, u32)>`）。

---

## Events Service 方法

### 推播通知來源

使用 `notification_listener_with_peer(bind_addr).await?`，可先完成 bind 再訂閱，
並接收 `ReceivedNotification { message, peer }`。Bind 錯誤直接回傳；`message` 仍是
一般的 `NotificationMessage`。同步的 `notification_listener` 仍可使用，保留原本的
payload 與 signature。

```rust
use futures::StreamExt as _;
let mut notifications = oxvif::notification_listener_with_peer(
    "127.0.0.1:8080".parse()?
).await?;
while let Some(received) = notifications.next().await {
    println!("{}: {}", received.peer, received.message.topic);
}
```

Peer 來自 TCP socket，而非 ONVIF XML 或 proxy header。其 port 是此連線的來源 port，
不是攝影機的 service port。NAT／proxy 可能隱藏原始裝置，因此這不是經過驗證的攝影機
身分。包裝型別不 derive serde，讓位址匯出維持明確的選擇，既有的事件 JSON 也維持不變。
Drop stream 會取消其擁有的連線；裝置端的訂閱仍須另外取消。
兩種 listener 均允許最多 32 條活動連線，讀取請求與回覆 HTTP 確認共用 10 秒期限；
header 上限為 128 KiB，UTF-8 body 上限為 1 MiB。HTTP/1.0 與 HTTP/1.1 POST
必須有唯一的十進位 `Content-Length`；重複的長度及 `Transfer-Encoding` 均會被拒絕。
無效的 framing 會盡力回傳 HTTP 400，且不產生事件；超量或期限到期則關閉 socket。
佇列 backpressure 會保留連線配額，直到事件被消費；佇列交付不計入請求期限。
此最小 listener 不提供 TLS／驗證，也不具備完整 HTTP server 的安全強化。

### Pull-point 訂閱

ONVIF Events 使用 pull-point subscription model。所有 operation 都從 `caps.events.url` 的 `events_url` 開始。

```rust
// 1. 探索可用的 topic
let props = client.get_event_properties(&events_url).await?;
for topic in &props.topics {
    println!("Topic: {topic}");    // 例如 "VideoSource/MotionAlarm"
}

// 2. 訂閱
let sub = client.create_pull_point_subscription(
    &events_url,
    None,           // filter：None = 所有 topic
    Some("PT60S"),  // 60 秒後到期
).await?;
println!("Subscription URL: {}", sub.reference_url);

// 3. 輪詢事件
let msgs = client.pull_messages(&sub.reference_url, "PT5S", 50).await?;
for m in &msgs {
    println!("[{}] {} — data={:?}", m.utc_time, m.topic, m.data);
}

// 4. 延長訂閱
let new_time = client.renew_subscription(&sub.reference_url, "PT60S").await?;

// 5. 取消
client.unsubscribe(&sub.reference_url).await?;
```

`set_synchronization_point(subscription_url)` 要求裝置重新傳送此訂閱上每個 property
topic 的目前狀態，讓剛連線的 client 不必等到下一次變化才能得知狀態。

### 連續事件串流

`event_stream` 將輪詢迴圈包裝成無限的 async `Stream`，每個 item 是一個
`NotificationMessage`。請以 `futures::StreamExt::take` 或 `select!` 區塊限制其範圍，
結束時呼叫 `unsubscribe`。

```rust
use futures::StreamExt as _;

let sub = client.create_pull_point_subscription(&events_url, None, Some("PT60S")).await?;
let mut stream = client.event_stream(&sub.reference_url, "PT5S", 10);

while let Some(Ok(msg)) = stream.next().await {
    println!("[{}] {} {:?}", msg.utc_time, msg.topic, msg.data);
}
```

**`PullPointSubscription` 欄位：**

| 欄位 | 型別 | 說明 |
|---|---|---|
| `reference_url` | `String` | `pull_messages`、`renew_subscription`、`unsubscribe` 使用的 endpoint |
| `termination_time` | `String` | 訂閱到期的 ISO-8601 timestamp |

**`NotificationMessage` 欄位：**

| 欄位 | 型別 | 說明 |
|---|---|---|
| `topic` | `String` | 事件 topic 路徑（例如 `tns1:VideoSource/MotionAlarm`） |
| `utc_time` | `String` | 來自 `Message/@UtcTime` 的事件 timestamp |
| `property_operation` | `String` | `Message/@PropertyOperation`（例如 `Initialized`、`Changed`、`Deleted`）；省略時為空字串 |
| `source` | `HashMap<String, String>` | Source 的 `SimpleItem` 配對（例如 `VideoSourceToken = "VideoSource_1"`） |
| `data` | `HashMap<String, String>` | Data 的 `SimpleItem` 配對（例如 `IsMotion = "true"`） |

**`EventProperties` 欄位：**

| 欄位 | 型別 | 說明 |
|---|---|---|
| `topics` | `Vec<String>` | 攤平後的 topic 路徑（例如 `"VideoSource/MotionAlarm"`、`"RuleEngine/Cell/Motion"`） |

---

### 保留端點引用的 pull point 與受管理訂閱

`create_referenced_pull_point` 回傳位址、依序排列的 reference parameter 與原始 lease
時間。對應的 referenced pull、renew 與 unsubscribe 方法會將每個 parameter 序列化為
具 namespace 的 SOAP header，並送出該 operation 的 WS-Addressing Action 與 MessageID。
具 namespace 的通知保留 topic binding 與 dialect、依序排列的 Source、Key 與 Data，
以及 XML 值的項目。`to_legacy` 投影至舊有結構，重複的 simple item 採最後一筆的值；
此投影會丟棄 reference parameter、Key 與 XML 項目。

```rust
use oxvif::events::{ManagedEvent, ManagedEventOptions};

let mut subscription = session.managed_events(ManagedEventOptions::default()).await?;
if let Some(Ok(ManagedEvent::Notification(event))) = subscription.next().await {
    let message = event.to_legacy();
}
let outcome = subscription.close().await;
```

Worker 同時進行輪詢與 lease 續租。建立時需要可用的裝置時鐘與到期 timestamp；worker
依核發結果推導本機單調時鐘的期限。Renew 可省略 CurrentTime，並使用最近一次配對的
時鐘樣本。恢復時會送出 Gap，因為事件的連續性已無法確定。佇列溢位時，會在送出已緩衝
的事件後回傳終止錯誤。明確呼叫 `close().await` 會停止 worker，並有界地嘗試
unsubscribe。Owner 被 drop 時會中止本機工作，遠端 lease 則留待到期。

預設值為：要求 60 秒 lease、裝置 pull 等待 15 秒、單次交換期限 20 秒、清理 2 秒、
輪詢間隔 100 ms、每頁 32 則通知、佇列 128 項、1 MiB 計量佇列 bytes，以及最多兩次
替換訂閱、每次 12 秒。Reference parameter 與每頁事件各有 256 KiB 的序列化保留上限。
展開 namespace 後的 XML 依 production 的 byte、深度與 element 數量限制解析。佇列 bytes
以序列化後的事件計量；解析中的回應與佇列管理各有其成本。`EndpointPolicy` 允許裝置
origin 及明確信任的 origin。內建的 addressed HTTP 路徑直接送往驗證後的 URL。自訂
transport 自行控制其 HTTP 路由與驗證。

### 中斷後仍持續的事件監看

`managed_events` 會續租並替換遺失的訂閱，但不會嘗試找回中斷期間發生的事件。
`managed_events_recovering` 會在裝置允許的範圍內嘗試找回。兩者都回傳
`ManagedEventSubscription`。

| | `managed_events` | `managed_events_recovering` |
|---|---|---|
| 何時替換訂閱 | 逾時、HTTP 408、429、502、503 或 504，或 `ResourceUnknown` fault | 同左，另加連線失敗，例如攝影機重新開機 |
| 中斷的標示 | `Gap` | `RecoveryGap { since }`，接著 `RecoveryResumed { through }` |
| 中斷期間漏掉的事件 | 不找回 | 若裝置保留通知歷史並接受 `Seek`，以 `Recovered` 事件送出；否則以 `Snapshot` 事件送出各 property 的目前狀態 |
| 佇列已滿時 | 以 `QueueFull` 停止 | 暫停拉取直到消費端跟上，期間持續續租 |
| 篩選 | 透過 `managed_events_with_policy` 指定一個確切 topic | ONVIF ConcreteSet 表示式 |

```rust
use oxvif::OnvifSession;
use oxvif::events::{ManagedEvent, ManagedEventOptions, ManagedEventStop};

async fn monitor(session: &OnvifSession) -> Result<(), Box<dyn std::error::Error>> {
    let mut events = session
        .managed_events_recovering(
            ManagedEventOptions::default(),
            Some("tns1:VideoSource/MotionAlarm"),
        )
        .await?;
    while let Some(item) = events.next().await {
        match item {
            Ok(ManagedEvent::Notification(event) | ManagedEvent::Recovered(event)) => {
                let message = event.to_legacy();
                println!("{} {}", message.utc_time, message.topic);
            }
            Ok(ManagedEvent::Snapshot(event)) => {
                // Property 的目前狀態，例如移動偵測是否正在觸發。
                let message = event.to_legacy();
                println!("state of {}: {:?}", message.topic, message.data);
            }
            Ok(ManagedEvent::RecoveryGap { since }) => {
                // `since` 之後的事件可能遺失或重複。由較早事件
                // 推導出的狀態應視為過時。
                println!("gap since {since}");
            }
            Ok(_) => {}      // RecoveryResumed，以及日後新增的 variant
            Err(_) => break, // 終止；原因見 report
        }
    }
    let report = events.close().await;
    if report.stop == ManagedEventStop::RecoveryExhausted {
        // 退避等待後建立新的訂閱，並將此視為另一個 gap。
    }
    if let Some(error) = &report.cleanup_error {
        println!("unsubscribe failed, the lease expires on its own: {error}");
    }
    Ok(())
}
```

**Gap 的意義。** 每次恢復一定先送出 `RecoveryGap`，即使之後找回了歷史事件也一樣。
`since` 是最後一次完成 pull 的裝置時間，或原始訂閱的時間。替換訂閱建立後會送出
`RecoveryResumed`；`through` 是替換訂閱的裝置時間，若裝置回報的時間沒有晚於
`since` 則為 `None`。

- `Recovered` 事件來自裝置保留的歷史中 `since` 之後的部分，可能有缺漏或重複，
  不保證涵蓋整段區間。
- 若裝置不保留歷史，oxvif 改為要求目前狀態，以 `Snapshot` 事件送出。移動偵測或
  數位輸入這類 property 事件會因此呈現目前的值；中斷期間的瞬時事件則會遺失。

**停止。** `close().await` 停止 worker、取消訂閱，並回傳 `ManagedEventReport`：
`stop`、`cause`、`cleanup_error`、`recoveries` 與 `recovery_cleanup_failures`。
即使 `next()` 已回傳錯誤也應呼叫；重複呼叫會回傳同一份報告。`cancellation()` 提供
一個 handle，可在某個 task 正於 `next()` 等待時，從另一個 task 停止訂閱。未呼叫
`close` 就 drop 訂閱只會停止本機工作：裝置端的訂閱會保留到 lease 到期（預設
60 秒），而許多攝影機只允許同時存在少數幾個訂閱。

**長時間監看。** `max_recoveries`（預設 2）計算訂閱存續期間每一次建立替換訂閱的
嘗試，無論成功與否；每次恢復都必須在 `recovery_timeout`（預設 12 秒）內完成。
攝影機重新開機通常需要更久。當報告的 `stop` 為 `RecoveryExhausted` 時，請在
退避等待後建立新的訂閱，並把這次重建也視為一個 gap。調高這兩個上限只能延後、
無法消除這種情況。

這段範例同時也是 `OnvifSession::managed_events_recovering` 上會被編譯的 doctest。

## Recording Service 方法

存取與管理儲存在裝置（NVR/DVR）上的錄影。`recording_url` 由 `get_services()` 取得，
namespace 為 `http://www.onvif.org/ver10/recording/wsdl`。

### 讀取操作

| 方法 | 回傳 | 說明 |
|---|---|---|
| `get_recordings(recording_url)` | `Vec<RecordingItem>` | 列出所有已儲存的錄影 |
| `get_recording_jobs(recording_url)` | `Vec<RecordingJob>` | 列出所有 recording job |
| `get_recording_job_state(recording_url, job_token)` | `RecordingJobState` | Job 目前的 active state |

### 寫入操作

| 方法 | 回傳 | 說明 |
|---|---|---|
| `create_recording(recording_url, config)` | `String` | 建立新的錄影項目（`config: &RecordingConfiguration`），回傳 token |
| `delete_recording(recording_url, recording_token)` | `()` | 刪除錄影及其所有 track |
| `create_track(recording_url, recording_token, track_type, description)` | `String` | 在錄影中新增 track，回傳 track token |
| `delete_track(recording_url, recording_token, track_token)` | `()` | 從錄影中移除 track |
| `create_recording_job(recording_url, config)` | `String` | 建立新的 recording job（`config: &RecordingJobConfiguration`），回傳 job token |
| `set_recording_job_mode(recording_url, job_token, mode)` | `()` | 設定 job mode（`"Active"` 或 `"Idle"`） |
| `delete_recording_job(recording_url, job_token)` | `()` | 刪除 recording job |

```rust
// 建立錄影並啟動 job
let config = RecordingConfiguration {
    source_name: "Camera1".into(),
    source_id: "src1".into(),
    location: "Front door".into(),
    description: "Front door camera".into(),
    content: String::new(),
    maximum_retention_time: "PT0S".into(),
};
let rec_token = client.create_recording(&recording_url, &config).await?;

let track_token = client.create_track(
    &recording_url, &rec_token, "Video", "Main stream"
).await?;

let job_config = RecordingJobConfiguration {
    recording_token: rec_token.clone(),
    mode: "Active".into(),
    priority: 1,
    source_token: "VideoSourceToken_0".into(),
};
let job_token = client.create_recording_job(&recording_url, &job_config).await?;
println!("Job token: {job_token}");

// 檢查 job 狀態
let state = client.get_recording_job_state(&recording_url, &job_token).await?;
println!("Active state: {}", state.active_state);
```

**`RecordingItem` 欄位：** `token`、`source`（`RecordingSourceInformation`）、`content`、`tracks`（`Vec<RecordingTrack>`）。

**`RecordingSourceInformation` 欄位：** `source_id`、`name`、`location`、`description`（`String`）、`address`（`Option<String>`，來源裝置的網路位址）。

**`RecordingTrack` 欄位：** `token`、`track_type`（`"Video"`、`"Audio"`、`"Metadata"`）、`description`（`String`）、`data_from`、`data_to`（`Option<String>` ISO-8601，此 track 中已錄製資料的時間範圍）。

**`RecordingJob` 欄位：** `token`、`recording_token`、`mode`、`priority`（`u32`）、`source_token`。

**`RecordingJobState` 欄位：** `recording_token`、`active_state`（`"Active"`、`"Idle"` 或裝置自訂字串）。

---

<a id="search-與-replay-service-方法"></a>

## Search Service 方法

搜尋已儲存的錄影。`search_url` 由 `get_services()` 取得，namespace 為
`http://www.onvif.org/ver10/search/wsdl`。

| 方法 | 回傳 | 說明 |
|---|---|---|
| `find_recordings(search_url, max_matches, keep_alive)` | `String`（search token） | 啟動非同步錄影搜尋 |
| `get_recording_search_results(search_url, token, max_results, wait_time)` | `FindRecordingResults` | 輪詢結果（持續呼叫至 `search_state == "Completed"`） |
| `end_search(search_url, token)` | `()` | 釋放裝置上的 search session |
| `recording_search(search_url, options)` | `RecordingSearch` | 不執行 I/O，建立單次使用的 owner |
| `search_recordings_with_report(search_url, options)` | `RecordingSearchReport` | 有界流程；失敗時保留部分結果與清理結果 |
| `search_recordings(search_url, max_matches)` | `Vec<RecordingInformation>` | 使用預設預算；只有 Completed 才算成功 |

```rust
use oxvif::RecordingSearchOptions;

match client.search_recordings_with_report(search_url, RecordingSearchOptions::default()).await {
    Ok(report) => {
        assert_eq!(report.stop_reason(), oxvif::RecordingSearchStopReason::Completed);
        // 消耗結果前，獨立檢視 report.cleanup()。
        let recordings = report.into_recordings();
    }
    Err(failure) => {
        // 安全的受控摘要；report/cause 可能包含裝置私有資料。
        eprintln!("{failure}");
        let (partial_report, original_cause) = failure.into_parts();
    }
}
```

以上三個 helper 也在 `OnvifSession` 上提供，且不需 URL 參數。Report 分別計算已解析
的頁數與已接受的 record。未知狀態，或加入後將超過 item/byte 限制的頁面，會失敗且不保留
該頁；先前已接受的頁面仍可從 `RecordingSearchFailure::report()` 取得。Record 順序與
重複的 opaque recording token 皆會保留。只有 Completed 回傳 Ok；即使完成，清理失敗／
逾時仍會分開記錄。EndSearch 的選用 `Endpoint` 值會原樣保留。不會自動重試任何 RPC。

| 資源 | 預設值／邊界 |
| --- | --- |
| Find 與 polling | 總計 120 秒；transport 本身可能有更短的 timeout |
| 已解析頁數／保留項目 | 20／2,000；選用的 MaxMatches 也會限制項目數 |
| 保留結果 bytes | 16 MiB，以 record struct 大小加上解碼後 UTF-8 欄位長度計算 |
| Poll request | 100 筆結果、PT5S wait；每次非終態回覆後延遲 100 ms |
| 遠端 lease／清理 | 要求 PT60S keepalive／另計兩秒 EndSearch deadline |
| 同時工作／重試 | 每個 owner 一次一個 RPC，不建立 task／零次重試 |
| 回應／送出 XML | 沿用 production 的 4 MiB／depth 64／65,536 element 限制；送出的序列化沿用既有 RPC 契約與 escape 後的 token |

`RecordingSearchOptions` 為這些流程預算提供 builder/getter；無效的正值限制與 xs:int
範圍會在 I/O 前失敗。計量的保留 bytes 不包含 vector 的額外容量、search token 及目前
正在解碼的 response，因此不是 peak-memory 保證。直接的 Find/Poll/End RPC 仍可使用，
由呼叫端自行負責生命週期與預算。

需要協作式取消時，請保留 owner，並在 await `owner.run()` 之前 clone
`owner.cancellation()`。對該 handle 發出訊號會停止 polling，並執行一次有界的清理。
若 timeout/select/abort 從外部 drop 了 `run`，請保留 owner 並呼叫
`owner.cancel_and_close().await`。`close` 具冪等性，最多嘗試一次 EndSearch；若其
pending future 被 drop，會快取 Interrupted，因為遠端結果未知。Drop owner 只會在本機
取消，不執行網路 I/O，也不建立 task。Find 回覆遺失時沒有已知的 token，只能依賴裝置
lease 到期。若同時需要部分結果與清理證據，請等待 report 正常回傳。

相容性：`search_recordings` 維持原本的 signature，保留原始的 Find/poll 錯誤，並仍然
丟棄清理結果。它現在會以 `OnvifError::RecordingSearchIncomplete { reason }` 拒絕未完成的
結果。請在下游的 exhaustive match 中加入此分支，需要部分結果時改用 report API。這個新的
error variant 對 exhaustive consumer 是 source-breaking 變更，已於 0.18.0 發佈。CLI
structured envelope schema v3 不變；maintenance 的錯誤分類使用 SEARCH_INCOMPLETE，
不會重試，也不會偽造 SOAP fault。

**`FindRecordingResults` 欄位：** `search_state`（`"Queued"`、`"Searching"`、`"Completed"`）、`recording_information`（`Vec<RecordingInformation>`）。

**`RecordingInformation` 欄位：** `recording_token`、`source_name`、`earliest_recording`、`latest_recording`、`content`、`recording_status`。

---

## Replay Service 方法

透過 RTSP 串流播放已儲存的錄影。`replay_url` 由 `get_services()` 取得，namespace 為
`http://www.onvif.org/ver10/replay/wsdl`。

| 方法 | 回傳 | 說明 |
|---|---|---|
| `get_replay_uri(replay_url, recording_token, stream_type, protocol)` | `String` | 播放用的 RTSP URI |

```rust
let uri = client.get_replay_uri(
    &replay_url,
    &rec.recording_token,
    "RTP-Unicast",
    "RTSP",
).await?;
println!("Playback: {uri}");
// 以 VLC 開啟：vlc "{uri}"
```

---

## 健康檢查（`health` feature）

將它指向一台攝影機，即可取得帶有 Profile S/T/G verdict 的 Pass/Warn/Fail/Skip 報告。
這是官方 ONVIF Device Test Tool 之外、更易於閱讀的替代方案，完全是建立在
`OnvifSession` 之上的 library 程式碼。此 feature 會加入選用的 `serde`、`serde_json`
與 `digest_auth` dependency，並啟用 `stream-probe`，後者會帶入自己的 RTSP、SDP 與
TLS dependency。

### 立即試用：不需要攝影機

```bash
cargo run --example healthcheck --features health,mock-server -- --mock
```

這會在 process 內啟動一台用完即丟的 mock 攝影機並對其進行檢查。你會看到真實的報告
格式，也可以用同樣方式試用 `--json` 與 `--baseline`：

```text
ONVIF health check — http://127.0.0.1:27365/onvif/device
  31 pass · 0 warn · 0 fail · 1 skip   (20 ms total)

  [Connectivity]
    PASS connect                          5ms  GetCapabilities ok
    PASS get_device_info                  3ms  oxvif-mock MockCam-1080p fw 1.0.0

  [Time]
    PASS system_date_time                 3ms  skew 0s

  [Services]
    PASS get_services                     5ms  9 service(s)
    PASS service_caps_self_consistent     0ms  24 fact(s) cross-checked, no contradiction
    …
```

接著將它指向你自己的攝影機：

```bash
cargo run --example healthcheck --features health -- \
    http://192.168.1.100/onvif/device_service admin password
```

### 在自己的程式碼中使用

```toml
[dependencies]
oxvif = { version = "0.19", features = ["health"] }
```

```rust
use oxvif::health::HealthCheck;

#[tokio::main]
async fn main() {
    let report = HealthCheck::new("http://192.168.1.100/onvif/device_service")
        .with_credentials("admin", "password")
        .run()
        .await;

    // 人類可讀格式：各項 check 的狀態、耗時與 profile verdict。
    println!("{report}");

    // 或以程式方式檢視。
    for c in &report.checks {
        println!("{:?} {} — {}", c.status, c.id, c.detail);
    }
    println!("Profile S: {:?}", report.profiles.profile_s.verdict);

    if !report.ok() {
        std::process::exit(1);   // 確實有項目失敗
    }
}
```

`HealthCheck::run()` 永遠不會回傳錯誤：無法連線的裝置會成為一個帶有結構化 `CheckError`
的失敗 `connect` check，而不是 `Err`，因此對整個 fleet 的批次執行不會因單一故障攝影機而
中斷。各項 check 並行執行，且除非依下文選擇啟用，否則皆為唯讀。

### 常用選項

| Builder 呼叫 | 增加的內容 |
|---|---|
| `.with_credentials(user, pass)` | WS-Security 與 HTTP Digest |
| `.with_clock_sync(true)` | 先與裝置時鐘同步，修正無謂的驗證失敗 |
| `.with_liveness_probes(true)` | 實際抓取 snapshot／連上 RTSP port／執行 Profile G |
| `.with_write_checks(true)` | 一次非破壞性的寫入往返 |
| `.with_force_unsupported(true)` | 找出裝置未公告的 service |
| `.with_capture(true)` | 保留每個*失敗*呼叫的原始 SOAP，並清除 credential |

CI 可使用 `report.to_json()` / `to_json_pretty()`；`report.diff(&previous)` 可回答
「自上次執行後有什麼改變」。

> **想要 GUI 版本嗎？** [**OxDM**](https://github.com/smiti1642/oxdm)（建立在此 crate
> 之上的 ONVIF 裝置管理工具）會從 **Diagnostics** 分頁執行同一個 `HealthCheck`：各
> service 的 Pass/Warn/Fail/Skip、Profile S/T/G verdict、「儲存為 baseline」並於下次
> 執行時自動比較差異，以及對整個 fleet 的批次執行，可匯出為 JSON 或 JUnit XML 供 CI
> 使用。以下所述的一切就是它底層的 library，因此兩者回報的內容相同。

[![OxDM 中的 fleet 健康檢查：每台攝影機一列，顯示 pass/warn/fail/skip 數量、Profile S/T/G 標章，以及即時串流與錄影探測結果](https://raw.githubusercontent.com/smiti1642/oxdm/main/docs/health-check.png)](https://github.com/smiti1642/oxdm)

<sub>對整個 fleet 的批次執行，示範於 **[OxDM](https://github.com/smiti1642/oxdm)**，它執行的正是此 crate 的 `HealthCheck`。`snapshot 291 KB` / `RTSP OK` / `replay URI OK` 標章就是下文的 liveness probe：實際抓取到的 bytes，而不只是回傳公告的 URL。</sub>

---

### 參考：各選項實際的作用

以下皆為細節；上方內容已足以開始使用。

**主動 liveness 探測（選擇啟用）。** 預設情況下，檢查只確認裝置*有回應*每個 SOAP
呼叫。啟用 `with_liveness_probes(true)` 後，還會驗證這些結果實際可用：

```rust
let report = HealthCheck::new(url)
    .with_credentials("admin", "password")
    .with_liveness_probes(true)   // RTSP description、snapshot 與錄影呼叫
    .run()
    .await;
```

啟用後，stream check 會分別回報 OPTIONS、經驗證的 DESCRIBE 與 SDP video codec。
使用 `with_stream_options` 可選擇觀察第一個封包。Snapshot check 會抓取有界的 bytes
並檢查影像簽章（不做完整解碼），`recording` / `search` / `replay` check 則會實際
執行 Profile G（recording search 與 replay-URI resolution），而不只回報公告的存在。
預設關閉，因為這些探測會開啟額外的 RTSP/HTTP 連線，而唯讀 SOAP check 從不觸及這些連線。

Snapshot 使用與 CLI 共用的 `health::snapshot` 核心：限同一裝置主機，不重新導向、
不使用 proxy、不降級 HTTPS，上限 16 MiB，並有單一的總期限。Digest 失敗絕不改用
Basic。HTTP/1.1 首字母大寫的 field name 改善韌體相容性，但不改變標準的 Digest 值。
可透過 `with_snapshot_options` 設定 snapshot 期限與額外的 CA 根憑證；SOAP transport
的設定另行處理。PNG/BMP 辨識是額外的相容性功能，不代表符合 ONVIF JPEG 規範，也不代表
解碼成功。

**強制驗證未宣告的 service（選擇啟用）。** `with_force_unsupported(true)` 處理的是
*相反*的問題：裝置宣告不足。對於裝置未公告的每個 profile 判定所需 service（Media2、
recording / search / replay），它會嘗試幾個慣用的 service URL（以及 device endpoint
本身）並呼叫該 operation；有回應者會被標示為**宣告不足（under-declared）**，而不會被
計為不支援。這是盡力而為的做法：廠商會使用非標準路徑，所以找不到並不代表不存在。

**原始 SOAP 擷取（選擇啟用，0.13+）。** `with_capture(true)` 會將每個**失敗**的 SOAP
呼叫（transport error 或 SOAP Fault）的原始 request/response 記錄到
`HealthReport::captured`，作為某品牌*為何*拒絕呼叫的原始證據，可與結構化的
`CheckError` 對照。預設關閉；成功（帶有 credential）的請求絕不儲存，已儲存的請求會清除
WS-Security 的 `Password`/`Nonce`，以及 body 中任何明文帳號密碼（`create_users`、
`set_user`），因此 capture 不含任何密碼或可推導 credential 的資料。每個
`CapturedExchange` 以 SOAP action 為鍵。

**結構化事實（0.11+）。** 為了建立跨品牌的 conformance 語料，報告除了人類可讀的字串，
還帶有機器可讀的事實：

- `CheckResult::error`：失敗 check 上選用的 `CheckError`，含 `class`
  （`ErrorClass::SoapFault` / `Precondition` / `Parse` / `Http` /
  `InvalidArgument`）、ONVIF `subcode`（例如 `ter:NotAuthorized`）、`fault_code`、
  `reason`，以及原樣的 `detail`。如此即可依 subcode 將各廠商的*同一種* fault 歸類，
  不必重新解析自由文字的 reason，也能把真正的裝置 fault 與 client 端前置條件區分開來。
- `HealthReport::clock_skew_s`：裝置與本機時鐘差的數值，這通常是無謂的 WS-Security
  驗證失敗的原因。
- `HealthReport::declared_profiles`：裝置透過 scope *自行宣告*的 profile（例如
  `["S", "T", "G"]`），讀取自 `GetScopes`。可與*評估後*的 `profiles` verdict 比較，
  標示出「宣告支援 Profile G，但 replay/search 失敗」。
- `ProfileAssessment::profile_{s,t,g}`：每一項都是 `ProfileState { verdict, missing,
  unverified }`。`verdict` 為 `conformant` / `partial` / `unsupported` /
  **`inconclusive`**；最後一項表示必要的 check 無法測試（驗證被擋／被略過），且沒有
  任何已驗證的失敗。它刻意與 `partial` 區分，讓「無法驗證」永遠不會被解讀為「不符合」。
  `missing` 列出確實失敗的 id，`unverified` 列出無法測試的 id。Profile T 另外要求
  `media2`（有公告 Media2）與 `event_motion_topic`（有 motion-alarm topic），因此只支援
  Profile S 的裝置不會被解讀為接近 Profile T。
- **`Category::Security` / `auth_enforcement`**：提供 credential 時，會以不帶 credential
  的 `GetDeviceInformation` 探測，檢查裝置是否確實強制驗證。匿名即可取得裝置資訊屬於
  安全性 `Warn`；被拒絕則為 `Pass`。

**各 service 的 capabilities，以及裝置與自身的比對（0.15+）。** 九項
`service_caps_*` check 會詢問每個已公告 service 自己的 `GetServiceCapabilities`：
有回應為 `Pass`，service 未公告為 `Skip`，已公告卻拒絕則為 `Fail`。

接著，`service_caps_self_consistent` 完成任何單一呼叫都做不到的部分：**有二十四個
attribute 由裝置陳述了兩次**，一次在 device 層級的 `GetCapabilities`，另一次在某個
service 的 `GetServiceCapabilities`（Device 上二十個：網路四個、系統五個、安全性十一個；
Media streaming 三個；Events 一個）。Capability 報告中的其他內容都是無從反駁的宣稱；
這些則可能是*錯的*，而不只是未知，且當兩個來源不一致時，信任任一來源的 client 都只是
在猜測。

只會回報單一方向，而這種不對稱正是重點：

| `GetCapabilities` | `GetServiceCapabilities` | 判定 |
|---|---|---|
| `true` | `false` | **矛盾**：`Warn`，並指出該 attribute |
| `false` | `true` | 計數，但絕不警告 |
| 任意 | 缺少 | 不比較 |

Device 層級的 `Capabilities` 使用單純的 `bool`，因此**無法區分「回答否」與「沒有回答」**：
省略 `<tt:Network>` element 是合法且常見的，它會被解析為四個 `false`。`true` 不可能
來自缺少，所以只有第一列是確定的。第二列會被計數並顯示在 detail 中
（`N stated only by the service`），但不會警告。若將它視為問題，每台精簡但合規的攝影機
都會被標示；oxvif 自己的 mock 就曾觸發六次，直到其 `GetCapabilities` 被修正為會陳述
這些區塊為止。

矛盾是 `Warn`，不是 `Fail`：裝置仍可運作，而且從這裡無法得知哪個來源才正確，但這件事
必須被看見。

> **注意：** `health` 報告的 shape 在 0.12.0 有**不相容**的變更（profiles 改為 object、
> verdict／`status.kind` 改為小寫、`elapsed_ms` 可為 null）。0.11 的輸出屬於暫定格式。
> 詳見 CHANGELOG。

**Parse coverage。** 報告也包含 `Category::Coverage` 維度：對一組精選的 list operation，
比較 parser 回傳的項目數與裝置實際送出的項目 element 數，當 parser 靜默丟棄資料時發出
警告（也就是 element 名稱錯誤導致結果為空、卻沒有任何錯誤的那類 bug）。它能抓到
*list 被清空*，但抓不到 scalar 的*欄位被填入預設值*；後者請使用 **`conformance`**
範例（`mock_server` 的鏡像）對實機進行驗證：

```sh
cargo run --example conformance --features mock -- devices.txt
```

它會讓 oxvif 逐一連線清單中的實機攝影機，輸出每個原始 SOAP 回應，並印出解析後的摘要，
讓靜默解析不一致的地方在審查時一目了然。

---

## HTTP 回應限制

`AuthenticationMode` 可選擇 `Combined`、`Digest` 或 `WsSecurity`。提供 credential
時，預設同時使用 HTTP Digest 與 SOAP UsernameToken。可在 Client、Session builder 或
HealthCheck 上設定模式。自行提供的 Transport 負責 HTTP 驗證。使用 UsernameToken
credential 時，Session 的 `with_auto_clock_sync` 會讀取裝置時鐘。

`Transport::soap_post_with_options` 接受明確的整次交換期限。內建實作將其套用於整個
Digest challenge、重送與 body 讀取，並使用已設定的信任根憑證與回應上限。只實作
`soap_post` 的自訂 transport 會繼承外層期限，並保留其自身較短的 timeout。請在
exhaustive match 中處理新增的 `TransportError::Deadline` 分支。

`HttpTransport::new()` 對每個 HTTP request（包含 body 讀取）使用十秒 deadline，
並將累積的回應 bytes 限制為 4 MiB。Digest 驗證可能發出多個 HTTP request；外層的
operation timeout 可以限制整個交換。此上限涵蓋 HTTP 200／400／500 與其他 status 的
body，包括 chunked 與長度未知的回應，且在 UTF-8 replacement decoding 之前計算。

```rust,no_run
use oxvif::transport::{HttpTransport, HttpTransportOptions};
use std::time::Duration;

let transport = HttpTransport::from_options(HttpTransportOptions {
    timeout: Duration::from_secs(30),
    max_response_bytes: 8 * 1024 * 1024,
})?;
# Ok::<(), oxvif::transport::HttpTransportBuildError>(())
```

兩項設定都必須大於零。`with_options`、credential 與 private CA bundle 不論設定順序，
都會保留彼此的設定。超過上限時回傳 `TransportError::ResponseTooLarge { limit }`，
不保留 body，也不應自動重試。下游對公開 error enum 的 exhaustive match 必須處理新增的
resource 與 invalid-option variant。此上限是工作量設定，不是實測的裝置最大值，也不是
總記憶體保證；custom `Transport` 實作仍須自行負責其網路讀取。

Production SOAP 解析也會在建構 DOM 前檢查完整輸入：UTF-8 text 上限 4 MiB（包含
markup／attribute）、depth 64、65,536 個 element。即使使用 custom transport 或較大的
HTTP byte 上限，`parse_soap_body` 仍會執行這些限制。`SoapError::ResourceLimit {
resource, limit }` 表示本機拒絕，不會重試；exhaustive error match 必須包含它。
格式錯誤／不完整／多個 root 的文件、DTD，以及無效的 attribute 或 reference，現在都會
回傳 `XmlParse`。XML declaration 必須指定 version 1.0，且 encoding 若存在必須為 UTF-8。
這些檢查不構成 namespace／XSD conformance 驗證。合法的 Unicode、entity 與 CDATA 內容，
以及去除 namespace 的型別化解析仍受支援。`XmlNode::parse_complete` 提供同一個有界的
入口；直接使用 `XmlNode::parse` 則保留沒有資源上限的舊有寬鬆行為，包括深層巢狀輸入下
遞迴消費／解構的風險。

## 日誌與隱私

oxvif 透過 `tracing` crate 記錄日誌；應用程式未安裝 subscriber 時不會記錄任何內容。

**0.18 起記錄的內容。** 每次 SOAP 交換記錄一筆 `trace` 層級事件，target 為
`oxvif::client`，欄位為 `action`、`request_bytes`、`response_bytes`、
`elapsed_ms` 與 `error_class`。不記錄任何訊息本體、header、URL、憑證或裝置回應。
除 mock 之外，這是函式庫中唯一的日誌或輸出敘述。`tests/soap_trace_privacy.rs`
同時檢查這兩點：事件內容，以及沒有其他日誌或輸出敘述。若你因為舊版寫入的內容而
關閉了 oxvif 的日誌，現在可以重新開啟。

**0.9.4 至 0.17.1 記錄的內容。** 這些版本在 `trace` 層級、target
`oxvif::client` 下，完整寫入每個 SOAP 請求及其 URL，以及每個回應。只有為 oxvif
開啟 `trace` 的應用程式會記錄這些內容；`oxvif` CLI 從未開啟。這類日誌可能包含：

- 每個請求的 WS-Security header：使用者名稱、nonce、建立時間與 password digest。
  在裝置仍接受其時間戳記的期間內，digest 可被重放。
- 請求本體，包括透過 `create_users` 或 `set_user` 建立或修改之帳號的明文密碼。
- 裝置回應的所有內容，例如串流 URI（有些帶有憑證）、使用者名稱與網路設定。

若保留了這類日誌，請限制存取或刪除。若可能已被他人讀取，請變更其中涉及之帳號的
密碼。

**檢視實際傳輸內容。** 需要訊息內容時，請使用明確的擷取機制，並在分享前檢查。
`CapturingTransport`（`mock` feature）把每次交換寫入磁碟；
`HealthCheck::with_capture`（`health` feature）保留失敗檢查的交換內容。兩者都會
清除 WS-Security 的 password 與 nonce，以及 `create_users` 與 `set_user` 在請求
本體中送出的明文密碼；0.18.0 及更早版本會保留該本體密碼。兩者都不會移除序號、
MAC 位址或主機名稱。

Mock（`mock` 與 `mock-server` feature）會把自身的狀態變化輸出到 stderr。

## 錯誤處理

無狀態 ONVIF RPC 回傳 `Result<T, OnvifError>`；具 owner 的錄影 report API 回傳
`Result<RecordingSearchReport, Box<RecordingSearchFailure>>`：

```rust
#[non_exhaustive]
pub enum OnvifError {
    Transport(TransportError),  // 網路 / TLS / 非預期的 HTTP status
    Soap(SoapError),            // 解析失敗、缺少欄位或 SOAP Fault
    InvalidArgument(String),   // 在網路 I/O 前即被拒絕
    RecordingSearchIncomplete { reason: oxvif::RecordingSearchStopReason },
}
```

```rust
use oxvif::error::OnvifError;
use oxvif::soap::SoapError;
use oxvif::transport::TransportError;

match client.get_capabilities().await {
    Ok(caps) => { /* 使用 caps */ }
    Err(OnvifError::Transport(TransportError::Http(e))) => eprintln!("Network: {e}"),
    Err(OnvifError::Transport(TransportError::HttpStatus { status, body })) => {
        eprintln!("HTTP {status}: {body}");
    }
    Err(OnvifError::Soap(SoapError::Fault { code, reason, .. })) => {
        eprintln!("SOAP Fault [{code}]: {reason}");
    }
    Err(e) => eprintln!("Other: {e}"),
}
```

自 0.19 起，`OnvifError`、`SoapError`、`TransportError`、`HttpTransportBuildError`
與 `health::ErrorClass` 皆為 `#[non_exhaustive]`：minor 版本可能新增 variant，因此在
crate 外對它們的每個 `match` 都必須有 wildcard 分支，如上例最後一個分支。

> HTTP 500 會被視為 `Ok`，讓 SOAP layer 能解析 `<s:Fault>` 的詳細內容。

---

## 不使用實機進行測試

內建的 mock ONVIF 裝置可路由 205 個 SOAP action。已建模的寫入會保留下來，並由對應的
getter 反映；路由覆蓋不代表每項效果都已建模。已分類的 reset、auxiliary、maintenance、
subscription／synchronization 及結束搜尋的 stub，若流程只需確認收到請求，必須逐項明確
opt-in acknowledgment-only；詳見 [mock fidelity 政策](docs/mock-server_zh.md#135-明確的-acknowledgment-only-政策)。

Profile 建立遵守公告的容量。Media2 的初始 binding、改名及 All 選擇以原子方式提交；
受影響的引用計數與相依的 replay 讀取會跟隨提交更新。匯入的 fixture 不會被截斷。詳見
[profile 組裝及限制](docs/mock-server_zh.md#63-profile)。

Source configuration 寫入會以原子方式驗證完整的已建模值；options 使用 sensor 範圍，
而不是目前的 crop。非零的 crop 原點與未建模的 extension 會明確拒絕。詳見
[source 設定與 selector](docs/mock-server_zh.md#621-source-configuration-契約)。

### 立即試用：不需要任何東西的測試

```toml
[dev-dependencies]
oxvif = { version = "0.19", features = ["mock"] }
```

```rust
use std::sync::Arc;
use oxvif::{OnvifClient, mock::MockTransport};

#[tokio::test]
async fn my_code_handles_a_camera() {
    let client = OnvifClient::new("http://mock")
        .with_transport(Arc::new(MockTransport::new()));

    // 真正的 Set → Get 往返。不需要網路、socket 或硬體。
    client.set_hostname("lab-cam").await.unwrap();
    assert_eq!(
        client.get_hostname().await.unwrap().name.as_deref(),
        Some("lab-cam"),
    );
}
```

執行 `cargo test` 即可。不需要啟動任何東西，也不需要清理。

### 該用哪一種？

|  | `MockTransport`（`mock`） | `MockServer`（`mock-server`） |
|---|---|---|
| 接線方式 | 注入 client | 連線至實際的 bound port |
| 驗證範圍 | 你的程式碼與 parser | ……**另外加上** HTTP transport 與 WS-Security |
| 需要 | 無 | `axum`、一個 ephemeral port |
| 適用情境 | 單元測試 | Integration test，以及從*其他*工具操作 oxvif |

先從 `MockTransport` 開始。當你希望真正的 transport 參與測試，或測試之外的某個工具
（OxDM、Frigate、ONVIF Device Manager）需要一台可對話的 ONVIF 裝置時，再改用
`MockServer`。

```rust
use oxvif::{OnvifSession, mock::MockServer};

#[tokio::test]
async fn over_real_http() -> Result<(), oxvif::OnvifError> {
    let server = MockServer::start().await.unwrap();   // ephemeral 的 127.0.0.1 port

    // 一般的 session：沒有注入任何東西，執行的是真正的 HTTP stack。
    let session = OnvifSession::builder(server.device_url()).build().await?;
    assert_eq!(session.get_device_info().await?.manufacturer, "oxvif-mock");
    Ok(())
}   // server 在被 drop 時關閉
```

### 讓它出狀況

Mock 的價值在於那些真實攝影機無法隨時重現的情境：

```rust
let mock = MockTransport::new();

// 將裝置設定為你需要的狀態：
mock.device().modify(|s| s.hostname = "seeded-cam".into());

// 為下一個符合的呼叫設定一次性 fault：
mock.inject_fault("GetProfiles", "ter:NotAuthorized", "denied");

let client = OnvifClient::new("http://mock").with_transport(Arc::new(mock.clone()));
assert!(client.get_profiles("http://mock/media").await.is_err());  // 消耗該 fault

// 接著斷言你的程式碼對裝置做了什麼：
client.set_hostname("after").await.unwrap();
assert_eq!(mock.device().read().hostname, "after");
```

`MockTransport` 實作 `Clone`，所有 clone 共用同一份裝置狀態，因此你保留的 handle 與
client 持有的 handle 是同一台裝置。`MockServer` 也有相同的三個方法（`.device()`、
`.inject_fault()`、`.clear_faults()`）。

兩者預設都**不要求驗證**，讓測試保持簡單；呼叫 `.with_auth()`（`MockTransport`）或
`.enforce_auth(true)`（`MockServer::builder()`）即可測試 WS-Security。

---

### 參考

以下皆為細節；上方內容已足以開始使用。

**1. `MockTransport`：內嵌於 client**（in-process，不使用 socket，不需要 axum）：

```rust
use std::sync::Arc;
use oxvif::{OnvifClient, mock::MockTransport};

#[tokio::test]
async fn embedded_mock() {
    let client = OnvifClient::new("http://mock")
        .with_transport(Arc::new(MockTransport::new()));

    client.set_hostname("lab-cam").await.unwrap();
    let h = client.get_hostname().await.unwrap();   // Set → Get 可往返讀回
    assert_eq!(h.name.as_deref(), Some("lab-cam"));
}
```

也可以將 `MockTransport` 保留為獨立命名的 handle，而不在行內建構；如此即可直接在它上面
設定／檢視狀態並設定 fault。它實作 `Clone`，所有 clone 共用同一份裝置狀態，因此只要把
一個 clone 交給 client：

```rust
use std::sync::Arc;
use oxvif::OnvifClient;
use oxvif::mock::MockTransport;

#[tokio::test]
async fn standalone_transport_handle() {
    let mock = MockTransport::new();                 // 一個獨立的物件

    // 直接操作 mock，不需要 client：
    mock.device().modify(|s| s.hostname = "seeded-cam".into());      // 設定狀態
    mock.inject_fault("GetProfiles", "ter:NotAuthorized", "denied"); // 設定一次錯誤

    // 與 client 共用（clone：雙方看到同一份狀態）：
    let client = OnvifClient::new("http://mock").with_transport(Arc::new(mock.clone()));

    assert_eq!(
        client.get_hostname().await.unwrap().name.as_deref(),
        Some("seeded-cam"),
    );
    assert!(client.get_profiles("http://mock/media").await.is_err()); // 消耗該 fault

    // 從 handle 檢視 client 改變了什麼：
    client.set_hostname("after").await.unwrap();
    assert_eq!(mock.device().read().hostname, "after");
}
```

**2. `MockServer`：透過真正的 HTTP 連線的獨立 server**（需要 `mock-server` feature）。
在它自己的 port 上啟動，並將*一般的* `OnvifClient` / `OnvifSession` 指向它；client
中沒有注入任何東西，因此真正的 HTTP transport（以及選用的 WS-Security）會被端對端地測試：

```rust
use oxvif::{OnvifSession, mock::MockServer};

#[tokio::test]
async fn standalone_server() -> Result<(), oxvif::OnvifError> {
    let server = MockServer::start().await.unwrap();   // ephemeral 的 127.0.0.1 port

    // 一般的 session 透過 HTTP 與 mock 對話，不替換 transport。
    let session = OnvifSession::builder(server.device_url()).build().await?;
    assert_eq!(session.get_device_info().await?.manufacturer, "oxvif-mock");

    // 為下一個 GetProfiles 設定錯誤，以測試你的錯誤處理。
    server.inject_fault("GetProfiles", "ter:NotAuthorized", "denied");
    assert!(session.get_profiles().await.is_err());
    Ok(())
}   // server 在被 drop 時關閉
```

兩者預設都**不要求驗證**（讓測試保持簡單）；呼叫 `.with_auth()`（`MockTransport`）／
`.enforce_auth(true)`（`MockServer::builder()`）即可測試 WS-Security。狀態保存在記憶體中；
可透過 `MockState::set_on_change` 選擇啟用持久化。

> **完整參考：[`docs/mock-server_zh.md`](docs/mock-server_zh.md)。** 內容包括 mock 對已
> 路由 operation 的回應、哪些以狀態支撐、哪些是靜態的、完整的預設 fixture、request/response
> 實例、fault 目錄，以及刻意不建模的部分。若要從非 Rust 的 ONVIF client 操作 mock，這是
> 必讀文件。

### `oxvif::mock` API 參考

**`MockTransport`**（`mock` feature）：in-process 的 `Transport`；實作 `Clone` 與 `Default`；
透過 `OnvifClient::with_transport(Arc::new(..))` 傳入：

| 方法 | 說明 |
|---|---|
| `MockTransport::new()` | 預設裝置，不要求驗證 |
| `MockTransport::with_state(MockState)` | 從預先設定的狀態建立 |
| `.with_auth()` | 強制 WS-Security（builder 形式，消耗 `self`） |
| `.device() -> &MockState` | 設定／檢視裝置狀態 |
| `.inject_fault(suffix, code, reason)` | 為下一個符合的 action 設定一次性的 SOAP Fault |
| `.clear_faults()` | 清除所有排隊中的 fault |

**`MockServer`**（`mock-server` feature）：bound port 的 HTTP server；被 drop 時關閉：

| 方法 | 說明 |
|---|---|
| `MockServer::start().await` | 在 ephemeral port 上啟動（不要求驗證）→ `io::Result<MockServer>` |
| `MockServer::builder()` | `.port(u16)` · `.initial_state(DeviceState)` · `.on_change(hook)` · `.enforce_auth(bool)` · `.start().await` |
| `.device_url()` / `.base_url()` / `.port()` | 供 `OnvifClient` / `OnvifSession` 使用的連線資訊 |
| `.device()` / `.inject_fault(..)` / `.clear_faults()` | 與 `MockTransport` 相同 |

HTTP 額外端點：`GET /mock/snapshot.jpg`、`POST /admin/inject_fault?action=&code=&subcode=&reason=`、`POST /admin/clear_faults`。

**`MockState`**：共用的裝置狀態（設定／斷言／持久化）：

| 方法 | 說明 |
|---|---|
| `MockState::new()` / `::with_state(DeviceState)` | 建立 |
| `.read()` | `DeviceState` 的 read guard，供斷言使用 |
| `.modify(\|s\| ..)` / `.modify_returning(\|s\| ..)` | 修改狀態 |
| `.set_on_change(hook)` | 每次修改後觸發 callback，即持久化的接合點 |

`DeviceState` 可透過 `serde` 序列化，用於快照／還原；library 本身從不寫入磁碟。

#### Mock 是一台雙鏡頭攝影機

自 0.15 起，mock 呈現的是**兩個鏡頭**而非一個：`VS_1` 與 `VS_2`，source configuration
為 `VSC_1`/`VSC_2`，encoder configuration 為 `VEC_1`…`VEC_4`（每個 sensor 各有主串流與
子串流），以及四個 profile。這些數值來自一台真實的雙 sensor 裝置。

兩個 sensor 刻意**互不相同**：`VS_1` 最高可達 2592x1944，並在 Media2 上提供 H.265；
`VS_2` 最高只到 1280x720，且只提供 H.264。這正是此 fixture 的價值所在：單一 sensor 的
mock 對每個 channel 都給出相同的回答，因此無法分辨有傳 configuration token 的 client
與漏傳的 client，兩者看起來都正確。

基於同樣的理由，mock 對沒有 `ConfigurationToken` 的各 channel `Get…Options` 會回傳
**fault**，而不是以預設 channel 回答。真實裝置通常會回答；這台 mock 則拒絕，因為不帶
token 的呼叫是 client 的 bug，而寬鬆的裝置會將它隱藏起來。

**Imaging** 也是如此，其每個 operation 都以 `VideoSourceToken` 為單位。`VS_1` 是電動
鏡頭，回報 0–100 的數值；`VS_2` 是定焦鏡頭，數值範圍為 0–255，且對 `GetMoveOptions` /
`Move` / `Stop` 回傳 **fault**。如此即可針對「這個 *channel* 沒有 focus」進行測試，而不
只是「這台裝置沒有 focus」。

### 獨立 mock server（`cargo run`）

`examples/mock_server` binary 包裝 `oxvif::mock::MockServer`，並加上 TOML 檔案持久化
（狀態在重新啟動後仍保留），適合手動測試與 OxDM：

```sh
# Terminal 1：啟動 mock server（預設 port 18080）；需要此 feature
cargo run --example mock_server --features mock-server

# Terminal 2：對它執行任一範例（不需要 credential）
ONVIF_URL=http://127.0.0.1:18080/onvif/device \
cargo run --example camera -- full-workflow
```

它提供 `GET /mock/snapshot.jpg`（測試圖樣影像），並將 Set operation 持久化至
`~/.oxvif/mock_device.toml`。Mock engine 的單元測試以 `cargo test --features mock-server`
執行。

#### 搭配 OxDM 使用

Mock server 設計為可與 [OxDM](https://github.com/smiti1642/oxdm)（以 Dioxus 開發的
ONVIF Device Manager）搭配使用：

```sh
# Terminal 1：啟動 mock server
cd oxvif && cargo run --example mock_server --features mock-server

# Terminal 2：啟動 OxDM
cd oxdm && dx serve --platform desktop
```

在 OxDM 中：
1. 點選裝置清單中的 **Manual** 分頁
2. 點選 **Add** 並輸入 `127.0.0.1:18080`（會自動補全為完整的 ONVIF URL）
3. Mock server 不需要 credential，留白即可
4. 裝置出現後，snapshot 縮圖每 3 秒更新一次
5. 設定分頁（Identification、Network、Time、Users、Maintenance）會顯示 mock server
   具狀態 device service 的即時資料

或將 `.env.example` 複製為 `.env`，並設定 `ONVIF_URL=http://127.0.0.1:18080/onvif/device`，
讓範例透過 `dotenvy` 自動讀取。

### 單元測試用的 transport mock

實作 `Transport` trait，即可注入任意回應：

```rust
use oxvif::transport::{Transport, TransportError};
use async_trait::async_trait;
use std::sync::Arc;

struct MockTransport { xml: String }

#[async_trait]
impl Transport for MockTransport {
    async fn soap_post(&self, _url: &str, _action: &str, _body: String)
        -> Result<String, TransportError>
    {
        Ok(self.xml.clone())
    }
}

let client = OnvifClient::new("http://ignored")
    .with_transport(Arc::new(MockTransport { xml: MY_FIXTURE_XML.into() }));
```

```sh
cargo test
```

---

## Metamorph（`metamorph` / `metamorph-server` feature）

*Metamorph* 讓 oxvif 的 mock 裝置成為**變形者**：clone 一台實機並逐字重播、為非 ONVIF
裝置套上 ONVIF 外皮（skin），或將 clone 的 response shape 與 oxvif 自己的 reference mock
比較差異，全部離線完成，不需要硬體。`metamorph` 是 `mock` 的超集（建立在同一條 responder
chain 與 `DeviceState` 之上）；此處所有功能都是 opt-in 且受 feature 控制，而
`metamorph-server` 只是在其上加入 `mock-server`，以透過 HTTP 提供 clone。

```toml
[dev-dependencies]
oxvif = { version = "0.19", features = ["metamorph"] }         # 在 process 內錄製／重播
# oxvif = { version = "0.19", features = ["metamorph-server"] } # 另加：透過真正的 HTTP 提供 clone
```

### 最短的實用流程

借一次攝影機，永久保留它。三個步驟：

```rust
use std::sync::Arc;
use oxvif::OnvifClient;
use oxvif::metamorph::{FixtureStore, MetamorphTransport, record_standard_surface};

// 1. Clone 它。這是唯一需要攝影機的步驟。
let clone = record_standard_surface(
    "http://192.168.1.100/onvif/device_service",
    Some(("admin", "password")),
    "hikvision-ds2cd",
).await?;
clone.save("clones/hikvision-ds2cd")?;

// 2. 之後在任何機器上，完全不需要攝影機：
let store  = FixtureStore::load("clones/hikvision-ds2cd")?;
let client = OnvifClient::new("http://replay")
    .with_transport(Arc::new(MetamorphTransport::new(store)));

// 3. 實機錄下的回應，逐 byte 相同。
let info = client.get_device_info().await?;

// 另外：oxvif 能否正確解析這台裝置？
let report = FixtureStore::load("clones/hikvision-ds2cd")?.verify_parsing().await;
for v in report.failures() {
    println!("cannot parse {}: {}", v.action, v.error.as_deref().unwrap_or(""));
}
```

錄製資料會清除支援格式的 WS-Security `Password`／`Nonce` 欄位、`CreateUsers`／`SetUser`
本體中的 `tt:Password`，以及 literal URL 中的 `user:pass@`。Canonical key 也會在 entity
decoding 後清除 URL 帳密；replay 使用相同的去憑證 key。載入舊有 key 時只會在記憶體中清理；
需明確呼叫 save 才會保存清理結果。只有同一 key 群組內等價的請求，才會使用最後儲存的那一筆。
分享前請檢查 capture 與舊副本：這些針對特定格式的轉換，無法偵測自訂欄位中的任意秘密。

即使 legacy key 發生碰撞，儲存層仍會保留不同的請求。Replay 從群組中選出唯一的 scoped XML
身分；沒有匹配時才轉入 synthetic。完全相同的 raw recording 仍可 replay；非同一原文的
malformed XML、mixed content 與未解析的 `xsi:type` 不會被視為等價。支援一般的 namespace
別名、解碼後的 scalar text，以及選定的 qualified SOAP-header ephemera。這不是完整的
protocol validation，也無法恢復被舊版覆蓋的錄製。JSON 格式不變，但降版後舊的讀取器可能
合併資料。僅提供 key 的 `lookup` 在群組有歧義時回傳 `None`；請改用 `lookup_request`。
詳見[錄製儲存與報告遷移](docs/replay-storage_zh.md)。

也可以從命令列操作，完全不必寫程式：

```bash
# Clone 你手上的攝影機
cargo run --example metamorph_record --features metamorph -- \
    http://192.168.1.100/onvif/device_service admin password clones/mycam

# 在真正的 port 上提供 clone，並印出它與 oxvif reference mock 的差異
cargo run --example metamorph_serve --features metamorph-server -- clones/mycam

# 完全沒有攝影機：為一個固定的 RTSP stream 套上 ONVIF 外皮
cargo run --example metamorph_adapter --features metamorph
```

### 該用哪一種 persona？

| 我想要… | 使用 | 需要攝影機嗎？ |
|---|---|---|
| 離線針對*我的*攝影機的真實 quirk 進行測試 | `record_standard_surface` → `MetamorphTransport` | 只需一次，用於 clone |
| 讓**其他**工具操作 clone（OxDM、Frigate、ODM） | `MockServer::builder().replay(store)` | 只需一次，用於 clone |
| 了解 oxvif 能否正確解析某台裝置 | `store.verify_parsing()` | 只需一次，用於 clone |
| 看出裝置*如何*偏離規格上的理想形式 | `store.diff_against_synthetic()` | 只需一次，用於 clone |
| 讓非 ONVIF 裝置（僅 RTSP）看起來像 ONVIF | `DeviceAdapter` + `AdapterTransport` | **不需要** |

---

### 參考

以下皆為細節；上方內容已足以開始使用。

### Clone 與 replay（Persona B）

`record_standard_surface` 對攝影機的標準 read surface 執行一次，並回傳一個
`FixtureStore`：錄下的 SOAP exchange 以*正規化、遮蔽 ephemera 後的 request* 為鍵，因此
`GetProfile(token=A)` 與 `(token=B)` 會分開保存，而每個請求各自的 nonce / MessageID /
timestamp 不會讓鍵分裂。錄下的請求會清除支援格式的 WS-Security `Password`/`Nonce` 欄位
與 body 中任何 `tt:Password`，兩個 envelope 中 literal URL 的 `user:pass@` 也會移除。
Canonical projection 也會清除解碼後的 URL 帳密。這是針對性的去敏，並不保證任意錄下的裝置
資料或 malformed XML 不含秘密。

```rust
use oxvif::metamorph::record_standard_surface;

// Clone 攝影機一次：只有這裡需要裝置。
let clone = record_standard_surface(
    "http://192.168.1.100/onvif/device_service",
    Some(("admin", "password")),   // 開放裝置傳入 None
    "hikvision-ds2cd",             // store 的標籤
).await?;
clone.save("clones/hikvision-ds2cd")?;   // → clones/hikvision-ds2cd/fixtures.json
```

`record_standard_surface` 會掃過**完整的非破壞性 `Get*` surface**（各 profile 的
stream/snapshot URI、encoder/source configuration、OSD、audio、PTZ、imaging、events，
以及有公告時的 Media2）。若只想擷取其中一部分（整個區域，或用來重現特定型號 quirk 的
單一命令），請搭配 `SurfaceSelection` 使用 `record_surface`；它回傳一份 `SweepReport`，
說明哪些 operation 已錄製、哪些在裝置上出錯，以及哪些因缺少前置條件而被略過。需要 token
的 operation 透過 `SurfaceOp::requires()` 宣告其 token 來源，因此 UI 可將 surface 呈現為
相依樹，driver 也會自動納入前置條件：

```rust
use oxvif::metamorph::{SurfaceGroup, SurfaceSelection, record_surface};

// 只錄製 media 區域，加上單一的 GetStreamUri 命令。
let selection = SurfaceSelection::from_groups(&[SurfaceGroup::Media]);
let (clone, report) = record_surface(
    "http://192.168.1.100/onvif/device_service",
    Some(("admin", "password")),
    "hikvision-ds2cd",
    &selection,
).await?;
for op in report.skipped() {
    eprintln!("skipped {}: {:?}", op.action_name(), report.outcome(op));
}
```

將一般的 `OnvifClient` 指向 `MetamorphTransport`（可由 client 操作、對應 `MockTransport`
的版本），即可在 **process 內**重播。讀取會逐字重現錄下的裝置；寫入則轉入 synthetic
`DeviceState`，因此 `Set → Get` 仍可往返。Profile 的建立與刪除、Media binding，以及
video source、encoder、audio encoder、metadata、OSD 與 mask 的寫入，只會在寫入提交後才
淘汰其影響的錄製讀取，因此被拒絕的寫入會保留原有錄製。其他寫入會在執行前淘汰整個
operation family（粗粒度的 copy-on-write），而只回應確認（ack-only）的 operation 不淘汰
任何內容：

```rust
use std::sync::Arc;
use oxvif::OnvifClient;
use oxvif::metamorph::{FixtureStore, MetamorphTransport};

let store  = FixtureStore::load("clones/hikvision-ds2cd")?;
let client = OnvifClient::new("http://replay")
    .with_transport(Arc::new(MetamorphTransport::new(store)));

let info = client.get_device_info().await?;   // 實機錄下的回應
```

重播前，`store.summary()` 回傳可序列化的 `FixtureSummary` 總數，以及依 Action 排序的
`FixtureActionSummary` 計數。計數描述 upsert 後實際保存的 exchange，包含碰撞下保留的
請求；`collision_buckets` 計算有歧義的 Action/key 群組。`faults` 使用既有的 local-name
SOAP parser，計算已解析、位於 Body 下的直接 Fault 子元素；`unreadable` 計算 XML／缺少
Body 的錯誤。兩者都不是 schema 驗證，也不是 typed operation 的成功檢查。Transport 失敗
不會存入 store；錄製結果請參考 `SweepReport`。摘要不含 raw XML、key、標籤與 Fault
reason，但保留呼叫端提供的 Action 字串，分享前應先檢查。此呼叫不存取網路，也不寫入磁碟。

或者，從**真正的 bound port（「容器」）**提供 clone（需要 `metamorph-server` feature）。
`MockServer::builder().replay(store)` 將 replay responder 接入 HTTP mock server，因此
*任何* ONVIF client（oxdm、ONVIF Device Manager、Frigate），或 oxvif 自己的
`HealthCheck`，都能透過網路操作這台被 clone 的攝影機：

```rust
use oxvif::metamorph::FixtureStore;
use oxvif::mock::MockServer;

let store  = FixtureStore::load("clones/hikvision-ds2cd")?;
let server = MockServer::builder().replay(store).start().await?;
println!("cloned camera at {}", server.device_url());
// 將任何 HTTP ONVIF client 指向這裡；server 在被 drop 時關閉。
```

若要使用你已持有的 session 錄製，而不是一次性的 helper，請以 `RecordingTransport` 截取
即時 transport，並呼叫 `drive_standard_surface(&session)`，它只執行標準 read surface 的
operation 清單。

### Quirk diff：clone 如何偏離 reference mock

`FixtureStore::diff_against_synthetic()` 將每個錄下的請求送入 oxvif 的 synthetic mock
重播，比較兩個回應的 **element-path set**，並回傳可透過 serde 序列化的 `QuirkReport`。
對每個有差異的 operation，`OperationQuirk` 列出 `only_in_clone`（oxvif mock 不會輸出的
額外廠商 element）與 `only_in_synthetic`（clone 省略的區塊）的 element path。

```rust
let store  = FixtureStore::load("clones/hikvision-ds2cd")?;
let report = store.diff_against_synthetic();
if report.is_empty() {
    println!("no structural drift vs the reference mock");
}
for q in &report.quirks {
    println!("{}: +{:?} -{:?}", q.action, q.only_in_clone, q.only_in_synthetic);
}
```

> **範圍。** 這是**結構性**的 diff：比較*存在哪些 element path*，而不是其值（不同的
> `Manufacturer` 字串是預期中的，不算 quirk）；比較基準是 **oxvif 自己的 reference mock，
> 而不是 ONVIF WSDL/XSD schema。** 偏離代表「clone 的 shape 與 oxvif 輸出／預期的不同」
> （這是判斷 oxvif 能否正確解析該裝置的有用指標），**而不是** schema conformance 的判定。
> 若要並排檢視，`diff_details() -> Vec<OperationDiff>` 會將每個 operation 的基準回應與
> clone 回應呈現為對齊、格式化的 XML（IP 與 token 等實例值已正規化），可直接進行 git
> 風格的逐行 diff。

[![依 service 區域分組的 quirk 報告，每個 operation 顯示新增與移除的 element 數量；上方註明裝置以 SOAP Fault 拒絕的 operation 屬於正確的裝置行為，而非 client 問題](https://raw.githubusercontent.com/smiti1642/oxdm/main/docs/quirks.png)](https://github.com/smiti1642/oxdm)

[![單一 operation 的 git 風格並排 diff：左側為 oxvif 的 reference 回應，右側為被 clone 攝影機的回應，對不同的值做逐字標示，並顯示 reference 不會輸出的額外廠商區塊](https://raw.githubusercontent.com/smiti1642/oxdm/main/docs/quirks-diff.png)](https://github.com/smiti1642/oxdm)

<sub>`QuirkReport` 呈現後的樣子，示範於 **[OxDM](https://github.com/smiti1642/oxdm)**。上：依 service 區域分組的報告。下：以 git 風格並排呈現的 `diff_details()`，左側為 oxvif 的 reference，右側為被 clone 的攝影機。注意其中的 `__MASKED__` token：canonicaliser 會將實例值正規化，使 diff 只呈現 *shape* 的偏移，且儲存的 clone 不含任何 credential。</sub>

### 解析驗證：oxvif 能否正確解析這台裝置

`FixtureStore::verify_parsing().await` 以 oxvif **自己的 typed parser** 處理每個錄下的
回應，並回傳由 `ParseVerdict` 組成的 `ParseReport`：`Parsed`（附上擷取出的 JSON 值）、
`Failed`（附上 parser 錯誤）、`Faulted`（裝置回傳 SOAP Fault，也就是拒絕，這是正確的
行為，不是 oxvif 的問題），或 `Unverified`（沒有接上 parser，即 sweep 從不錄製的
write/event operation）。這是值／型別層級的檢查，能抓到結構性 diff 看不到的 quirk，例如
裝置在 oxvif 預期整數的地方回傳 `<Width>1080p</Width>`：element path 相同（沒有結構偏移），
但 parser 會拒絕它。

`failures()` 代表「oxvif 解析失敗」，刻意**排除** `Faulted`，`all_parsed()` 亦同；請用
`faulted()` 列出裝置拒絕的 operation。以權限受限的帳號進行 sweep 時，這一點很重要，否則
每個被拒絕的 operation 都會偽裝成互通性 bug。

```rust
let store  = FixtureStore::load("clones/hikvision-ds2cd")?;
let report = store.verify_parsing().await;
for v in report.failures() {
    println!("oxvif cannot parse {}: {}", v.action, v.error.as_deref().unwrap_or(""));
}
```

這兩種 diff **相輔相成，而非二擇一**。解析驗證帶有 oxvif 的觀點（判定：能不能用？）；
結構性 SOAP diff 則是與 oxvif 無關的線上事實（證據：裝置實際送出了什麼？）。兩者都帶有
非唯一的分組鍵 `(action, key_canon)`。來自同一個未變更 store 的完整報告，可依插入順序
（ordinal）對齊，而不能只靠這組鍵；經過篩選的報告則需要另外建立對應關係。解析判定可作為
狀態標章，並排的 SOAP diff 則作為深入檢視。

兩種報告都可序列化：兩者皆提供 `to_json()` / `to_json_pretty()`。將 `QuirkReport` 儲存
為 baseline 後，`report.diff(&baseline)` 會回傳只包含變動部分的 `QuirkDiff`：
`appeared`、`resolved` 與 `changed`（仍有 quirk，但偏離的路徑改變了）。完整 sweep 涵蓋
52 個 operation，人工比較兩份報告並不可行；「韌體更新後有三項改變」才可行。輸出順序是
確定的，因此儲存的 JSON baseline 也能用一般的文字工具乾淨地比較。

對於發生碰撞的群組，`QuirkDiff` 會將各列保留為未配對的觀察結果，而不會自行編造配對。
因此 `resolved` 不能證明缺陷已修正，即使兩份相同且有歧義的報告也可能產生非空的 diff。
詳見[報告身分的限制](docs/replay-storage_zh.md#報告)。

### 離線 reference 比較

`compare_corpora` 在不存取網路的情況下比較兩份凍結的 `FixtureCorpus` 輸入。它與結構性
quirk diff、`verify_parsing` 及 CLI `config.diff` 彼此獨立。配對需要完全相同的完整
Action，以及經有界解碼證明的 request 身分；canonical key 只是候選提示。不同的 channel
token 維持不同，Media1／Media2 絕不合併，重複的候選（包括只存在於單側的重複）維持為
`Ambiguous`。Raw replay 對 malformed request 的完全相符例外仍然相容，但不能證明兩者可比較。
比較只涵蓋保留下來的列；無法推斷失敗／省略的讀取，也無法推斷兩份輸入都缺少的 Action。
Capture 的涵蓋範圍請使用 CorpusManifest 回歸驗證。

支援範圍限定於 16 個完整 Action，涵蓋 Device、Media1／Media2、PTZ、Analytics、Search
與 Replay。

| Projection | 選定的值 |
| --- | --- |
| DeviceInformation | Manufacturer、model、firmware、serial 與 hardware ID |
| Hostname | 名稱與 DHCP 選擇 |
| Profiles | 唯一的 profile token、名稱，以及所有已建模的 configuration／source token binding |
| EncoderCore | 唯一的 configuration token、名稱、encoding、resolution、選用的 bitrate 與 multicast destination |
| StreamUriScheme | RTSP 或 RTSPS。URI 的 authority、path、query 與 userinfo 維持私密／不檢查 |
| OsdOptions／MaskOptions | 選定的配額、效果、位置與幾何 flag |
| AudioOutputOptions | 回報的 output token 與有號 level 範圍 |
| AnalyticsSupport | 規則、模組、選項與 metadata capability flag |
| RecordingSummary／PtzSpaces | 錄影數量，以及限定名稱的 PTZ space 數量 |

回應須通過完整 XML 檢查，以及針對 SOAP 1.2 身分與選定 expanded name 的有界 `NsReader`
guard。Device、profile 與 encoder 的投影也會沿用 typed parse routing。支援 prefix 別名
與 namespace character reference；選定項目的 namespace 錯誤時，不會因 local-name parser
而變成 Equal。必要的選定 scalar 與 token binding 必須存在且沒有歧義；此支援政策可能比
Library 的相容性解析更嚴格。QName 值的 `xsi:type` 維持 Unsupported。Encoder 的 multicast
destination 另外從經過 namespace 檢查的 address 欄位投影，包括 Media2 目前未建模的
destination。其 type/address 原樣保留，不做顯示用的正規化。

搜尋、pull-point 與匯出的生命週期需要有順序的流程證據。`compare_event_windows` 在兩段
明確提供的觀察視窗內，比較具體的 expanded topic 身分、PropertyOperation 與相對時間。
Source、Key、Data 與 extension 值維持不檢查。

`Equal` 只代表這個宣告的投影相等。Profile 的 fixed flag、其他 encoder 設定（例如
quality、frame rate、GOP/profile 與 multicast port/TTL）、廠商 extension 及其他未檢查的
wire 欄位都會明確列出；它們並未經過完整驗證。唯一 token 可對齊重新排序的清單；缺少
token 為 Unparseable，重複則為 Ambiguous。這不是獨立的 schema 或裝置 conformance 判定，
使用同一個 parser 的比較也無法建立這種判定。

預設 mask 為空。Firmware、語意 token 與 destination 的差異都會保持可見。明確的
`ComparisonMask` 欄位，例如 `/name`、`/firmware_version`、`/profiles/*/name` 或
`/configurations/*/multicast_address`，以 Action 為範圍，並記錄在輸出中。具語意的
list/token 身分不能被遮罩；無效的 mask 會明確失敗。

```rust,no_run
use oxvif::metamorph::{ComparisonOptions, FixtureCorpus, compare_corpora};
# async fn compare() -> Result<(), Box<dyn std::error::Error>> {
let options = ComparisonOptions::default();
let left = FixtureCorpus::load("/private/oxvif-captures/reference", options.limits.input)?;
let right = FixtureCorpus::load("/private/oxvif-captures/candidate", options.limits.input)?;
let report = compare_corpora(&left, &right, &options).await?;
for row in &report.rows { println!("{:?}: {:?}", row.outcome, row.changed_fields); }
# Ok(()) }
```

結果分為 Equal、Different、MissingLeft、MissingRight、Ambiguous、Unparseable、Unsupported
與 DeviceFault。每一列保留輸入 ordinal、受控的 reason、projection、mask，以及有差異／未
檢查的欄位路徑；不複製 request／response body、選定的裝置值或任意的 Fault reason。
Action 與路徑 metadata 仍可能屬於私密資料；分享報告前請先審查。

除了 CorpusLimits 之外，預設上限為 1,024 個 request group、16,384 次身分檢查、4,096 個
保留的欄位路徑，以及 256 KiB 的 compact JSON。Request 身分限制為 2 MiB／depth 64／16,384
個 node。回應投影另外限制 16,384 個 node／attribute、256 個 namespace 宣告、256 byte 的
名稱，以及 1,024 byte 的 raw namespace URI 值；production XML 上限仍然適用。超過上限時
回傳明確的錯誤，絕不會截斷後回報 Equal。`compare_corpora_with_progress` 計算已完成的
request group；在最終結果出現前，進度都只是暫定的。

執行 `cargo run --features metamorph --example reference_compare -- <left_dir>
<right_dir>` 可取得 deterministic 的 compact JSON，進度輸出至 stderr。Exit 0 表示選定項目
相等且非空；1 表示 request 不同或缺少；2 表示未解決／Fault／證據為空；3 表示用法／輸入／
資源上限被拒絕。載入時會保留磁碟上的重複項目；舊 store 中已被覆蓋的列無法恢復。

### 凍結 corpus 回歸驗證

搭配 `SurfaceSelection` 使用 `record_surface_with_evidence`，可在 param-aware 的 store 中
保留所有選定 profile／source 的請求、逐 operation 的 `SweepReport`，以及另外記錄最終
transport 失敗的有界 `RecordingEvidence`。既有 `record_surface_with_progress` 的回傳
形狀不變。Sweep 的 `Failed` 也可能代表 SOAP／parser／service 失敗；不要將它改標為
transport 失敗。Evidence 最多擷取 512 次 transport 失敗與 4 MiB 的 Action／request 資料；
被省略或無法取得的 evidence 會明確標示。Request 的去敏仍是針對特定欄位。

在 capture 旁凍結一份 `CorpusManifest`：假名、可分享的 vendor／model／firmware、錄製
revision、來源（provenance）、允許的分享範圍、選定的完整 Action、sweep 觀察結果、transport
evidence，以及每個 fixture ordinal 一筆 `ExpectedExchange`。每筆預期都提供凍結後、已去敏
的完整 request，以及經審查的 JSON Pointer／值斷言，例如 `/brightness: 45.0`。請保留有意義
的 source／profile／configuration token。不要直接複製 parser 目前的結果來產生預期值；請
獨立審查選定的值。

```rust,no_run
use oxvif::metamorph::{CorpusLimits, CorpusManifest, FixtureCorpus, verify_corpus};
# async fn check() -> Result<(), Box<dyn std::error::Error>> {
let limits = CorpusLimits::default();
let corpus = FixtureCorpus::load("/private/oxvif-captures/camera-a", limits)?;
let manifest = CorpusManifest::load("/private/oxvif-captures/camera-a/manifest.json", limits.file_bytes)?;
let report = verify_corpus(&corpus, &manifest).await?;
assert!(report.passed(), "inspect retained dispositions before accepting this corpus");
# Ok(()) }
```

`FixtureCorpus` 保留重複的列與 ordinal；有界載入的預設值為每檔 32 MiB、512 個 fixture，
以及每個 request／response 4 MiB。既有的 `FixtureStore::load` 維持原本的 upsert 行為。
`verify_corpus` 檢查完整的 Action／fixture 涵蓋範圍、完全相符的 request 身分，以及明確
指定的 typed 值。Faulted、Failed、Unverified、缺少斷言、不完整的 sweep 或 transport
evidence，都會使嚴格驗收無法通過。只用 `ParseReport::all_parsed()` 並不足夠。這是 parser
的回歸證據，不是獨立的 conformance 驗證。

離線執行 `cargo run --features metamorph --example corpus_regression -- <corpus_dir>
<manifest.json>`。它輸出 deterministic JSON；嚴格驗收通過時 exit 0，保留了失敗／不完整
證據時為 1，輸入無效／缺失／過大時為 2。明確選定的 capture 若缺少，必定失敗。原始 capture
與官方 schema 請放在 checkout 之外；分享經針對性去敏的副本前，請先審查。實機驗收仍需要另外
提供的 vendor／firmware capture。

### 進度回報：操作實機需要一段時間

完整 sweep 包含 52 個 operation，HTTP request 數還會更多（需要 token 的讀取會對每個 token
各執行一次），因此單純 await 它的 UI 看起來會像當掉。每個耗時的呼叫都有一個 `_with_progress`
variant，接受 `Fn(..) + Send + Sync` callback；在 async UI 中可透過 channel 傳遞進度來使用。
原本的版本維持不變。

```rust
use oxvif::metamorph::{SurfaceSelection, record_surface_with_progress};

let (clone, sweep) = record_surface_with_progress(
    "http://192.168.1.100/onvif/device_service",
    Some(("admin", "password")),
    "hikvision-ds2cd",
    &SurfaceSelection::all(),
    |p| println!("{}/{}  {}", p.done, p.total, p.op.action_name()),
)
.await?;
```

`SweepProgress::total` 計算的是**展開前置條件後的選定 operation 數**，而不是 HTTP request
數：不論攝影機回傳多少 token，需要 token 的 operation 都只推進一次，且在 list 讀取回應之前
無法得知 request 數。每個選定的 operation 不論實際執行或被判定為略過，都恰好推進一次。
`verify_parsing_with_progress` 與 `diff_against_synthetic_with_progress` 以相同方式，針對
錄下的 fixture 回報 `FixtureProgress`。

### Adapter／skin（Persona C）

實作 `DeviceAdapter` trait，即可為**非 ONVIF** 裝置（例如只支援 RTSP 的攝影機）套上
ONVIF 外皮。只需實作 `identity` 與 `stream_uri`，就足以讓標準 NVR / Frigate 將它當作
ONVIF 攝影機接入；其餘部分（profile、capabilities、service）都交由 synthetic mock 處理。
`continuous_move` 與 `snapshot` 是選用的 hook，預設為不支援。

Typed hook 要求完全相符且受支援的 Action，以及對應的 qualified operation；profile 身分
解碼後不裁切空白。缺少、重複、巢狀或路由不一致的身分欄位不會進入 typed hook。
ContinuousMove 只接受同時具備兩組座標軸、座標為有限值，且沒有明確 space 或 Timeout 的
請求；目前的 `PtzVector` 無法保留省略的軸或這些選項。其他形式會原封不動地交給
`respond_raw`，再交由 synthetic fallback 處理。Raw adapter 自行負責這些請求的驗證。這是
typed API 的限制，不是 ONVIF 無效性的判定。此處並未驗證完整的 StreamSetup／Protocol
處理或實體效果。

```rust
use std::sync::Arc;
use oxvif::OnvifClient;
use oxvif::metamorph::{AdapterTransport, DeviceAdapter, DeviceIdentity};

struct RtspCam { rtsp: String }

#[async_trait::async_trait]
impl DeviceAdapter for RtspCam {
    fn identity(&self) -> DeviceIdentity {
        DeviceIdentity {
            manufacturer: "Acme".into(),
            model: "RTSP-Skin".into(),
            firmware_version: "1.0".into(),
            serial_number: "SN-0001".into(),
            hardware_id: "HW-0001".into(),
        }
    }
    fn stream_uri(&self, _profile: &str) -> Option<String> {
        Some(self.rtsp.clone())
    }
}

let adapter = Arc::new(RtspCam {
    rtsp: "rtsp://192.168.1.77:554/Streaming/Channels/101".into(),
});
let client = OnvifClient::new("http://adapter")
    .with_transport(Arc::new(AdapterTransport::new(adapter)));

let info = client.get_device_info().await?;   // identity 來自 adapter
// GetStreamUri 回傳真正的 RTSP URL；profile 來自 synthetic 骨架。
```

各功能的可執行版本請參閱 `examples/metamorph_record.rs`、`metamorph_serve.rs` 與
`metamorph_adapter.rs`。

---

## 執行內建範例

```sh
cp .env.example .env   # 填入 ONVIF_URL、ONVIF_USERNAME、ONVIF_PASSWORD
```

```sh
cargo run --example camera -- full-workflow          # 端對端：所有已實作的 operation
cargo run --example camera -- session                # 以 OnvifSession API 執行同一流程
cargo run --example camera -- device-info            # manufacturer、model、firmware
cargo run --example camera -- device-management      # hostname、NTP、GetServices
cargo run --example camera -- stream-uris            # 以表格列出 RTSP URI
cargo run --example camera -- snapshot-uris          # 以表格列出 HTTP snapshot URI
cargo run --example camera -- media-sync --profile Profile_1 # 對單一 profile 送出 SetSynchronizationPoint（Media1）
cargo run --example camera -- media-sync-media2 --profile Profile_1 # 經由 Media2 送出相同請求
cargo run --example camera -- system-datetime        # 裝置時鐘與 UTC offset
cargo run --example camera -- ptz-presets            # 列出所有 PTZ preset
cargo run --example camera -- ptz-status             # 目前的 pan/tilt/zoom 位置
cargo run --example camera -- ptz-config             # PTZ configuration 與 node
cargo run --example camera -- ptz-home               # 前往／設定 PTZ home position
cargo run --example camera -- ptz-tours            # preset tour：列出、options、建立／修改／執行／刪除
cargo run --example camera -- ptz-aux              # PTZ 與 Device 的 SendAuxiliaryCommand，含探索
cargo run --example camera -- service-capabilities # 對全部九個 service 呼叫 GetServiceCapabilities
cargo run --example camera -- audio                  # audio source 與 encoder configuration
cargo run --example camera -- imaging-focus          # focus 狀態、移動選項、移動／停止
cargo run --example camera -- osd                    # on-screen display element（列出、建立、刪除）
cargo run --example camera -- video-config           # video source、encoder configuration（Media1）
cargo run --example camera -- video-config-media2    # H.265 encoder configuration（Media2）
cargo run --example camera -- imaging                # brightness、contrast、exposure 設定
cargo run --example camera -- events                 # 訂閱、pull、續租、取消訂閱
cargo run --example camera -- event-stream           # 透過 event_stream() 的連續事件串流
cargo run --example camera -- push-subscribe       # WS-BaseNotification push 訂閱（監聽 :8899，60 秒）
cargo run --example camera -- recording              # 列出錄影、搜尋、取得 replay URI
cargo run --example camera -- recording-jobs         # recording job：列出、建立、設定 mode、刪除
cargo run --example camera -- users                  # 列出、建立、刪除裝置使用者帳號
cargo run --example camera -- network-config         # 網路介面、protocol、DNS、gateway
cargo run --example camera -- relay-outputs          # 列出 relay output 並觸發狀態變更
cargo run --example camera -- storage                # 列出 storage configuration（SD/NAS）
cargo run --example camera -- discovery-mode         # 顯示並切換 WS-Discovery mode
cargo run --example camera -- discovery              # WS-Discovery UDP multicast probe
cargo run --example camera -- discovery-listen     # 被動監聽 Hello/Bye 公告（30 秒）
cargo run --example camera -- error-handling         # 型別化 error variant 比對示範
cargo run --example camera -- healthcheck            # 快速檢查可達性與驗證
```

#### 以 `--ip` 與 `--auth` 直接指定裝置

不使用 `.env` 檔案時，可以直接在命令列傳入裝置位址與 credential：

```sh
cargo run --example camera -- --ip 192.168.1.100 --auth admin/password device-info
cargo run --example camera -- --ip 192.168.1.100 healthcheck
```

若要在沒有實機的情況下執行，請先啟動 mock server，詳見
[不使用實機進行測試](#不使用實機進行測試)。

### Mock server

```sh
# 預設 port 18080；傳入 port 號碼可覆寫（需要此 feature）
cargo run --example mock_server --features mock-server
cargo run --example mock_server --features mock-server -- 19090

# 執行 mock engine 的單元測試
cargo test --features mock-server
```

### Conformance 檢查（實機）

```sh
# 以一組實機攝影機驗證 parser；標示出靜默解析的缺漏。
# 裝置清單檔（以 | 分隔：name | url | user | pass）含有
# credential，請勿將它納入版本控制。
cargo run --example conformance --features mock -- devices.txt
```

### Metamorph（clone / serve / skin）

```sh
# 將實機的 read surface clone 至 clones/<vendor-model>/fixtures.json
cargo run --example metamorph_record --features metamorph -- \
    http://192.168.1.100/onvif/device_service admin password clones/hikvision-ds2cd

# 從 bound port 提供錄下的 clone，並印出結構性 quirk diff
cargo run --example metamorph_serve --features metamorph-server -- clones/hikvision-ds2cd

# 將一個固定的 RTSP stream 包裝成 ONVIF 裝置（Persona C 範本）
cargo run --example metamorph_adapter --features metamorph
```

---

## 專案結構

```
src/
├── lib.rs               公開 API 介面與 re-export
├── client/
│   ├── mod.rs           OnvifClient：constructor 與 builder 方法
│   ├── device.rs        Device service 方法
│   ├── events.rs        Events service 方法（含 event_stream）
│   ├── imaging.rs       Imaging service 方法
│   ├── media.rs         Media1 service 方法
│   ├── media2.rs        Media2 service 方法
│   ├── ptz.rs           PTZ service 方法
│   └── recording.rs     Recording / Search / Replay service 方法
├── session.rs           OnvifSession：快取 service URL 的便利包裝
├── discovery.rs         WS-Discovery UDP multicast 與 unicast probe
├── error.rs             統一的 OnvifError 錯誤型別
├── transport.rs         Transport trait + HttpTransport（reqwest + rustls）
├── fixtures.rs          CapturingTransport / FixtureTransport：錄製與重播的測試接合點
├── redact.rs            在 recorder 寫入磁碟前移除 WS-Security digest 與 URL credential
├── recording/           具 owner、有界的錄影流程：search、timeline、export、download 與 replay
├── analytics.rs         具 namespace 的 Analytics 與 RuleEngine 讀取，以及 metadata XML 解析
├── audio_configuration.rs  依 service 識別的 audio source、output 與 decoder configuration
├── events.rs            具 namespace 的 pull-point reference 與通知資料
├── media_workflow.rs    建立在各 service 原生 media codec 之上、依 service 識別的讀取流程
├── overlays.rs          所選 video-source configuration 上的 Media2 OSD 與隱私遮罩
├── ptz_motion.rs        型別化 PTZ 移動，並依回報的 configuration options 驗證
├── stream_probe.rs      針對攝影機回傳之 stream URI 的有界 RTSP 1.0 診斷（stream-probe feature）
├── soap/
│   ├── mod.rs
│   ├── envelope.rs      SOAP 1.2 envelope builder
│   ├── security.rs      WS-Security UsernameToken / PasswordDigest
│   ├── xml.rs           去除 namespace 的 XML parser（XmlNode）
│   └── error.rs         SoapError
├── types/
│   ├── mod.rs           XML helper 函式（xml_escape、xml_str、…）
│   ├── audio.rs         AudioSource、AudioEncoderConfiguration、AudioEncoding
│   ├── capabilities.rs  Capabilities 與各 service 的子 struct
│   ├── device.rs        DeviceInfo、NetworkInterfaceConfig、SystemDateTime、Hostname、NtpInfo、StorageConfiguration
│   ├── events.rs        PullPointSubscription、NotificationMessage、EventProperties
│   ├── imaging.rs       ImagingSettings、ImagingOptions、ImagingStatus
│   ├── media.rs         MediaProfile、MediaProfile2、StreamUri、SnapshotUri
│   ├── osd.rs           OsdConfiguration、OsdTextString、OsdColor、OsdOptions
│   ├── ptz.rs           PtzPreset、PtzStatus
│   ├── ptz_config.rs    PtzConfiguration、PtzConfigurationOptions、PtzNode、PtzSpeed
│   ├── recording.rs     RecordingItem、RecordingJob、RecordingJobConfiguration、RecordingJobState
│   └── video.rs         VideoSource、VideoEncoder configuration 與 options
├── mock/                In-process mock ONVIF 裝置（mock / mock-server feature）
│   ├── mod.rs           公開介面：MockTransport、MockServer、MockState、DeviceState
│   ├── transport.rs     MockTransport：Transport 實作，零網路
│   ├── server.rs        MockServer：axum bound-port server（僅 mock-server）
│   ├── state.rs         具狀態的 DeviceState：Set 會保存，Get 會反映
│   ├── dispatch.rs      將 SOAP action 路由至各 service 的 handler
│   ├── services/        device / media / media2 / ptz / imaging / events / recording handler
│   ├── auth.rs          選用的 WS-Security 強制驗證
│   ├── fault_injection.rs  每個 action 的一次性 SOAP Fault 佇列
│   ├── helpers.rs       SOAP envelope helper
│   ├── snapshot.rs      測試圖樣 JPEG 產生器（GET /mock/snapshot.jpg）
│   ├── font.rs          snapshot 產生器使用的 5×7 點陣字型
│   └── xml_parse.rs     擷取 request body 的 tag
├── health/              唯讀的 ONVIF 健康／conformance 檢查（health feature）
│   ├── mod.rs           HealthCheck builder 與 HealthReport 公開介面
│   ├── checks.rs        各項 check 的實作（connectivity、services、…）
│   └── report.rs        HealthReport / CheckResult / ReportDiff 型別（Serde + diff）
├── metamorph/           Metamorph persona（metamorph / metamorph-server feature）
│   ├── mod.rs           公開介面：FixtureStore、MetamorphTransport、DeviceAdapter、QuirkReport
│   ├── fixture.rs       FixtureStore：param-aware 的錄製 SOAP exchange（fixtures.json）
│   ├── record.rs        RecordingTransport + record_standard_surface / drive_standard_surface
│   ├── replay.rs        MetamorphTransport / ReplayResponder：Persona B 重播（copy-on-write）
│   ├── adapter.rs       DeviceAdapter / AdapterTransport：Persona C 的 ONVIF 外皮
│   └── quirk.rs         diff_against_synthetic / diff_details：結構性 quirk diff
└── tests/
    ├── common.rs        共用的測試 transport 與 SOAP fault／空 body fixture
    ├── client/          單元測試，每個 client service module 一個檔案
    │   ├── device_tests.rs, media_tests.rs, media2_tests.rs, ptz_tests.rs
    │   └── imaging_tests.rs, events_tests.rs, recording_tests.rs
    ├── session_tests.rs OnvifSession builder 與委派方法的單元測試
    └── types_tests.rs   XML 解析單元測試
examples/
├── camera.rs            實機整合範例（所有命令）
├── mock_server/         oxvif::mock::MockServer 的精簡包裝，具 TOML 持久化
│   └── main.rs          進入點（--features mock-server）
├── healthcheck.rs       可程式化的健康／conformance 檢查 + --json + --baseline（--features health）
├── record_fixtures.rs   擷取對實機的每個 SOAP exchange 以供重播（--features mock,health）
├── conformance.rs       以一組實機驗證 parser；標示靜默解析的缺漏（--features mock）
├── metamorph_record.rs  將實機 clone 成 param-aware 的 fixtures.json（--features metamorph）
├── metamorph_serve.rs   從 bound port 提供錄下的 clone + quirk diff（--features metamorph-server）
├── metamorph_adapter.rs 將一個固定的 RTSP stream 包裝成 ONVIF 裝置（--features metamorph）
├── probe_unicast.rs     對特定主機送出一次 unicast WS-Discovery probe
├── odm_compat.rs        ODM 相容性整合測試
└── write_workflow.rs    使用內嵌 mock server 的寫入操作流程
```

---

## 已實作的 ONVIF 操作

**[OPERATIONS_zh.md](OPERATIONS_zh.md)**：十一項 service 與 WS-Discovery 的各 service
涵蓋範圍表。為了讓本文件易於瀏覽而獨立成檔；各 operation 的方法簽章與使用範例見上方
各節。

---

## Changelog

版本歷程請參閱 [CHANGELOG.md](CHANGELOG.md)。

## 貢獻、安全性與支援

本機 gate 與必須遵守的實機資料遮蔽規則請參閱 [CONTRIBUTING_zh.md](CONTRIBUTING_zh.md)；
安全性問題請依 [SECURITY.md](SECURITY.md) 進行非公開回報；在社群空間中請遵循本專案的
[行為準則](CODE_OF_CONDUCT.md)。受支援的版本、平台與相容性聲明的限制定義於
[支援政策](docs/support_zh.md)。

---

## 授權

MIT，適用於 oxvif 自有原始碼。

## 商標與 ONVIF 聲明

ONVIF® 是 ONVIF, Inc. 的商標。oxvif 是獨立的社群專案，**與 ONVIF 無隸屬、背書或認證關係**。
「ONVIF」名稱在此僅作描述用途，用以指出 oxvif 所使用的通訊協定。oxvif 未通過 ONVIF
conformance program，也不提出任何 ONVIF Profile conformance 聲明；`health` / `conformance`
功能是非官方的自我診斷工具，不是官方 ONVIF Device Test Tool。[`docs/`](docs/) 下的介面
參考資料衍生自公開發布的 ONVIF WSDL/XSD schema，用於互通性目的，詳見
[`docs/README.md`](docs/README.md)。
