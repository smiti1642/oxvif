# 遷移至 oxvif 0.20

[English](migration.md) | [繁體中文](migration_zh.md)

本指南適用於從 0.8 以後任一版本升級至 oxvif 0.20。內容依變更所涉及的 API
範圍整理，而非依版本順序，列出 0.9.0 至 0.20 的所有原始碼不相容變更，並指出哪些
自行實作的替代做法已可由 oxvif 取代。逐版紀錄請見 [changelog](../CHANGELOG.md)。

每項變更都標示其所屬版本。若目前使用 0.12，可略過所有 0.12 以前（含）的變更。
oxvif 0.20 需要 Rust 1.88 或更新版本。

| 章節 | 內容 |
| --- | --- |
| [變更總覽](#變更總覽) | 每項變更、所屬版本及說明章節 |
| [錯誤處理](#錯誤處理) | Wildcard arm、新增 variant、fault 欄位 |
| [錄影搜尋](#錄影搜尋) | 未完成的搜尋與部分結果 |
| [HTTP 傳輸與回應上限](#http-傳輸與回應上限) | 期限、body 與 XML 上限 |
| [日誌](#日誌) | `trace` 記錄的內容與擷取 |
| [媒體組態](#媒體組態) | Options token、音訊、metadata、profile |
| [Media2 幀率](#media2-幀率) | `f32` 幀率與離散清單 |
| [網路介面組態](#網路介面組態) | 以 struct 傳入的 setter |
| [裝置服務](#裝置服務) | 數位輸入、安全性能力、discovery mode |
| [PTZ](#ptz) | 組態寫入 |
| [事件與裝置探索](#事件與裝置探索) | 無不相容變更；建議改用的功能 |
| [選用功能](#選用功能) | `health`、`metamorph`、`mock`、CLI 函式庫 |
| [可由 oxvif 取代的自行實作](#可由-oxvif-取代的自行實作) | 已有內建功能可取代的做法 |

## 變更總覽

| 版本 | 變更 | 章節 |
| --- | --- | --- |
| 0.9.0 | `MediaProfile` 新增 `video_source_config_token` | [媒體組態](#媒體組態) |
| 0.9.8 | `set_network_interfaces` 改為接收 `&NetworkInterfaceConfig` | [網路介面組態](#網路介面組態) |
| 0.10.0 | `health::Category` 新增 `Coverage`，並改為 `#[non_exhaustive]` | [health 健康檢查](#health-健康檢查) |
| 0.11.0 | `SoapError::Fault` 新增 `subcode` 與 `detail` | [錯誤處理](#錯誤處理) |
| 0.12.0 | 健康檢查報告結構調整；較舊版本儲存的 JSON 無法載入 | [health 健康檢查](#health-健康檢查) |
| 0.13.0 | `HealthReport` 新增 `captured` | [health 健康檢查](#health-健康檢查) |
| 0.14.0 | `get_discovery_mode` 改為回傳 `Err`，不再回傳 `Ok("")` | [裝置服務](#裝置服務) |
| 0.14.0 | `FixtureStore::lookup` 第一個參數改為 action；`ParseStatus::Faulted`；`SweepReport::is_complete()` | [metamorph](#metamorph) |
| 0.15.0 | `OnvifClient::get_digital_inputs` 改為接收 DeviceIO URL | [裝置服務](#裝置服務) |
| 0.15.0 | 移除 `SecurityCapabilities::username_token` | [裝置服務](#裝置服務) |
| 0.15.0 | 五個 options getter 必須傳入組態 token | [媒體組態](#媒體組態) |
| 0.15.0 | `AudioEncoderConfiguration` 欄位；`set_audio_encoder_configuration` 的 request body | [媒體組態](#媒體組態) |
| 0.15.0 | 移除 `MetadataConfigurationOptions::analytics_supported` | [媒體組態](#媒體組態) |
| 0.15.0 | 移除 `VideoEncoderOptions2::frame_rate_range`；`frame_rates` 改為 `Vec<f32>` | [Media2 幀率](#media2-幀率) |
| 0.15.0 | `ptz_set_configuration` 送出的 body 改變，且可能在送出前即失敗 | [PTZ](#ptz) |
| 0.15.0 | Mock 狀態結構調整；過去會自行推測的請求改為回傳 fault | [mock 與 mock-server](#mock-與-mock-server) |
| 0.17.0 | `VideoRateControl2::frame_rate_limit` 改為 `f32` | [Media2 幀率](#media2-幀率) |
| 0.17.0 | `MetadataConfiguration` 的 multicast 改為結構化欄位 | [媒體組態](#媒體組態) |
| 0.17.0 | Mock fixture、巢狀 fault subcode、需明確選用的回執 | [mock 與 mock-server](#mock-與-mock-server) |
| 0.17.0 | `FixtureStore::lookup` 遇到 key 衝突時回傳 `None` | [metamorph](#metamorph) |
| 0.17.0 | CLI 探索清單：`g` 改為 `gg` | [oxvif-cli 函式庫](#oxvif-cli-函式庫) |
| 0.18.0 | 新增錯誤 variant | [錯誤處理](#錯誤處理) |
| 0.18.0 | `search_recordings` 未完成搜尋即回傳錯誤 | [錄影搜尋](#錄影搜尋) |
| 0.18.0 | HTTP 期限與回應上限；要求完整 XML | [HTTP 傳輸與回應上限](#http-傳輸與回應上限) |
| 0.18.0 | `trace` 日誌只記錄 metadata | [日誌](#日誌) |
| 0.18.0 | `ExecutionOptions` 新增三個欄位 | [oxvif-cli 函式庫](#oxvif-cli-函式庫) |
| 0.19.0 | 五個錯誤 enum 改為 `#[non_exhaustive]` | [錯誤處理](#錯誤處理) |
| 0.19.0 | Mock 裝置的音訊項目增加，並提供 Analytics 服務 | [mock 與 mock-server](#mock-與-mock-server) |
| 0.20.0 | Mock 的串流位址改在自己的 RTSP 伺服器上，並提供設定頁面 | [mock 與 mock-server](#mock-與-mock-server) |
| 0.20.0 | `CommandId` 新增 `Serve` | [oxvif-cli 函式庫](#oxvif-cli-函式庫) |

## 錯誤處理

**0.19：每個 `match` 都須以 wildcard arm 結尾。** `OnvifError`、`SoapError`、
`TransportError`、`HttpTransportBuildError` 與 `health::ErrorClass` 均為
`#[non_exhaustive]`。在 oxvif 以外對這些 enum 進行 `match` 時，必須以 `_` 結尾，
否則無法編譯。這是此類變更的最後一次：之後的 minor 版本新增 variant 時不會再破壞
您的程式碼。`if let`、`matches!` 與建構錯誤值不受影響。
`stream_probe::talkback::InputError` 仍維持 exhaustive。

**0.18：新增 variant。** 從 0.17 或更早版本升級時，下列 variant 為新增項目：

| Enum | 新增 variant | 回傳時機 |
| --- | --- | --- |
| `OnvifError` | `RecordingSearchIncomplete { reason }` | 錄影搜尋在 Completed 前停止；見[錄影搜尋](#錄影搜尋) |
| `TransportError` | `Deadline` | 整個 SOAP 交換超過期限 |
| `TransportError` | `ResponseTooLarge { limit }` | 回應 body 超過傳輸層的位元組上限 |
| `SoapError` | `ResourceLimit { resource, limit }` | 回應超過 XML 大小、深度或元素數上限 |
| `HttpTransportBuildError` | `InvalidTimeout`、`InvalidResponseLimit` | `HttpTransportOptions` 的 timeout 或位元組上限為零 |

Wildcard arm 已涵蓋這些 variant；只需為需要不同處理方式的 variant 明確列出分支。
重試 `ResponseTooLarge` 沒有幫助：裝置會再次送出相同的回應。

**0.11：`SoapError::Fault` 有四個欄位。** 除 `code` 與 `reason` 外，新增
`subcode` 與 `detail`。列出欄位的 pattern 需加上 `..`。

```rust
use oxvif::OnvifError;
use oxvif::soap::SoapError;
use oxvif::transport::TransportError;

fn worth_retrying(err: &OnvifError) -> bool {
    match err {
        OnvifError::Transport(TransportError::Deadline | TransportError::Http(_)) => true,
        // 裝置會再次送出同樣過大的回應。
        OnvifError::Transport(TransportError::ResponseTooLarge { .. }) => false,
        OnvifError::Transport(_) => false,
        OnvifError::Soap(_) => false,
        // 0.19 起必要：minor 版本可能新增 variant。
        _ => false,
    }
}

fn fault_subcode(err: &OnvifError) -> Option<&str> {
    match err {
        // `..` 涵蓋 `detail` 及日後新增的欄位。
        OnvifError::Soap(SoapError::Fault { subcode, .. }) => subcode.as_deref(),
        _ => None,
    }
}
```

## 錄影搜尋

**0.18。** 當搜尋在裝置回報 Completed 之前停止時，`search_recordings` 會回傳
`Err(OnvifError::RecordingSearchIncomplete { reason })`：可能是達到上限、搜尋被取消，
或裝置回報了 oxvif 不認得的狀態。過去會以 `Ok` 回傳截至當時找到的紀錄。搜尋呼叫本身
失敗時，現在會回傳該呼叫的錯誤。

如需保留搜尋停止前已找到的紀錄，請使用 `search_recordings_with_report`：

```rust,no_run
use oxvif::{OnvifSession, RecordingSearchOptions};

async fn list_recordings(session: &OnvifSession) {
    match session
        .search_recordings_with_report(RecordingSearchOptions::default())
        .await
    {
        Ok(report) => {
            let recordings = report.into_recordings();
            println!("{} recordings", recordings.len());
        }
        Err(failure) => {
            // Display 文字可安全寫入日誌；report 與 cause 可能包含裝置資料。
            eprintln!("{failure}");
            let (partial, _cause) = failure.into_parts();
            println!("{} recordings before the search stopped", partial.recordings().len());
        }
    }
}
```

Report 也會說明在裝置上結束搜尋是否成功；見函式庫指南的
[Search 與 Replay Service 方法](../LIBRARY_GUIDE_zh.md#search-與-replay-service-方法)。

## HTTP 傳輸與回應上限

**0.18。** 內建 HTTP 傳輸對每個 HTTP 請求最多等待十秒，回應 body 最多接受 4 MiB。
超過時回傳 `TransportError::ResponseTooLarge`。每個 SOAP 回應（包括您自行實作的
`Transport` 所回傳者）也必須是單一完整的 XML 文件，大小不超過 4 MiB、深度不超過
64 層、元素數不超過 65,536，且不得含 DTD。超過上限的回應會回傳
`SoapError::ResourceLimit`。這些 XML 上限是固定的：將傳輸層的位元組上限調高到
4 MiB 以上，並不會提高 XML 上限。

如需變更 timeout 或位元組上限，請自行建立傳輸層：

```rust,no_run
use std::sync::Arc;
use std::time::Duration;
use oxvif::OnvifSession;
use oxvif::transport::{HttpTransport, HttpTransportOptions};

async fn connect(url: &str) -> Result<OnvifSession, Box<dyn std::error::Error>> {
    let transport = HttpTransport::from_options(HttpTransportOptions {
        timeout: Duration::from_secs(30),
        ..HttpTransportOptions::default()
    })?
    // 自行安裝的傳輸層會自行處理 HTTP Digest，因此也要提供帳密給它。
    .with_credentials("admin", "password");
    let session = OnvifSession::builder(url)
        .with_credentials("admin", "password")
        .with_transport(Arc::new(transport))
        .build()
        .await?;
    Ok(session)
}
```

## 日誌

**0.18。** 在 `trace` 層級，oxvif 只記錄每次 SOAP 呼叫的 operation、耗時、位元組數
與錯誤類別，不再記錄 request 與 response。如需查看實際傳輸內容，請明確擷取：
`mock` feature 的 `CapturingTransport`，或 `health` feature 的
`HealthCheck::with_capture`。擷取內容會保留裝置送出的一切，分享前請先檢查。自 0.19
起，擷取也會遮蔽 `create_users` 與 `set_user` 送出的帳號密碼；以 0.18.0 或更早版本
擷取的這兩個呼叫仍含有該密碼。

oxvif 0.9.4 至 0.17.1 會在 `trace` 層級寫出每個 request 與 response，其中包括
WS-Security 密碼摘要，以及以 `create_users` 或 `set_user` 建立或修改之帳號的明文
密碼。若您曾在這些版本為 oxvif 開啟 `trace` 並保留日誌，請參閱
[SECURITY.md](../SECURITY.md) 及函式庫指南的
[日誌與隱私](../LIBRARY_GUIDE_zh.md#日誌與隱私)。

## 媒體組態

**0.15：options getter 必須傳入組態 token。** 下列方法的參數由 `Option<&str>`
改為 `&str`：`get_video_encoder_configuration_options`、
`get_video_source_configuration_options`、
`get_video_encoder_configuration_options_media2`、
`get_video_source_configuration_options_media2` 與
`get_audio_encoder_configuration_options_media2`，`OnvifClient` 與 `OnvifSession`
皆同。未帶 token 的請求，裝置會以預設通道回答；在多感測器攝影機上，這對其他鏡頭
而言都是錯誤的答案。請傳入您即將修改之組態的 token：

```rust,no_run
use oxvif::{MediaProfile, OnvifError, OnvifSession};

async fn encoder_options(session: &OnvifSession, profile: &MediaProfile) -> Result<(), OnvifError> {
    let Some(token) = profile.video_encoder_token.as_deref() else {
        return Ok(()); // 此 profile 沒有 video encoder
    };
    let options = session.get_video_encoder_configuration_options(token).await?;
    println!("{options:?}");
    Ok(())
}
```

其他媒體相關變更：

- **0.9.0。** `MediaProfile` 新增 `video_source_config_token: Option<String>`。
  Struct literal 必須列出此欄位。
- **0.15。** `AudioEncoderConfiguration` 新增 `multicast:
  Option<MulticastConfiguration>` 與 `session_timeout: Option<String>`；`channels`
  由 `u32` 改為 `Option<u32>`，過去裝置未提供時會讀成 1。此型別沒有 `Default`，
  因此 struct literal 必須列出兩個新欄位。實體聲道數請讀取 `AudioSource::channels`。
- **0.15。** `set_audio_encoder_configuration` 在 Media1 會送出 `Multicast` 與
  `SessionTimeout`，且不再送出裝置未曾回報的 `Channels` 值。實際攝影機收到的是新的
  body。請先讀取組態，再原樣傳回 `multicast` 與 `session_timeout`。
- **0.15。** 移除 `MetadataConfigurationOptions::analytics_supported`。它讀取的是
  任何 ONVIF schema 都未宣告的元素，因此一律為 `false`。請改用
  `pan_tilt_status_supported` 與 `zoom_status_supported`。
- **0.17。** `MetadataConfiguration` 以 `multicast: MulticastConfiguration` 與
  `session_timeout: String` 取代 `multicast_address` 與 `multicast_port`。舊的扁平
  JSON 已無法載入。Media1 與 Media2 的音訊 codec 名稱不可互換。兩者的範例皆見
  [音訊與 metadata 遷移指南](audio-metadata_zh.md)。

## Media2 幀率

- **0.15。** 移除 `VideoEncoderOptions2::frame_rate_range`。沒有任何 Media2 schema
  宣告它，因此一律為 `None`。`frame_rates` 為 `Vec<f32>`，即裝置提供的離散幀率清單。
- **0.17。** `VideoRateControl2::frame_rate_limit` 改為 `f32`，mock 的
  `VideoEncoderState::frame_rate_limit` 亦同。Media2 過去會將 12.5 這類幀率讀成 0。
  整數 literal 須改為浮點 literal；不要為了通過編譯而將幀率轉成整數。Media1 的
  `VideoRateControl` 未變更。

```rust
use oxvif::VideoRateControl2;

let rate = VideoRateControl2 {
    frame_rate_limit: 12.5, // 原為整數；25 請寫成 25.0
    bitrate_limit: 2048,
};
assert_eq!(rate.frame_rate_limit, 12.5);
```

[Media2 幀率遷移](media2-frame-rate_zh.md) 說明 JSON、mock 狀態，以及缺漏、無效值
與零之間的差異。

## 網路介面組態

**0.9.8。** `set_network_interfaces` 改為接收介面 token 與
`&NetworkInterfaceConfig`，後者包含 IPv4、IPv6 與 MTU。0.9.8 以前，IPv4 設定以
個別參數傳入：

```rust,ignore
// 0.9.8 以前
client.set_network_interfaces(&token, true, "192.0.2.10", 24, false).await?;
```

```rust,no_run
use oxvif::{IpStackConfig, ManualAddress, NetworkInterfaceConfig, OnvifError, OnvifSession};

async fn set_static_ipv4(session: &OnvifSession, token: &str) -> Result<bool, OnvifError> {
    let config = NetworkInterfaceConfig {
        enabled: true,
        mtu: None,
        ipv4: Some(IpStackConfig {
            enabled: true,
            from_dhcp: false,
            manual: vec![ManualAddress {
                address: "192.0.2.10".into(),
                prefix_length: 24,
            }],
        }),
        ipv6: None, // `None` 表示 request 不含 IPv6 區塊
    };
    // 回傳 `true` 表示裝置須重新開機才會套用變更。
    session.set_network_interfaces(token, &config).await
}
```

0.9.8 changelog 項目中的程式碼片段無法編譯：它使用 `v4` 與 `v6` 欄位名稱，並把
token 放在 struct 內。請改用上方範例。

## 裝置服務

- **0.15。** `OnvifClient::get_digital_inputs` 改為接收 DeviceIO 服務 URL：
  `GetDigitalInputs` 屬於 DeviceIO 服務，過去卻送往裝置服務。URL 可取自
  capabilities 的 `device_io.url`，或 `get_services` 中 namespace 為
  `http://www.onvif.org/ver10/deviceIO/wsdl` 的項目。
  `OnvifSession::get_digital_inputs` 仍不需參數；裝置未公告 DeviceIO 服務時回傳錯誤。
- **0.15。** 移除 `SecurityCapabilities::username_token`。裝置層級的
  `GetCapabilities` 回應從不包含此項目，因此它一律為 `false`。請改讀服務層級的
  capability；`None` 表示裝置未提供：

  ```rust,no_run
  use oxvif::{OnvifError, OnvifSession};

  async fn username_token(session: &OnvifSession) -> Result<Option<bool>, OnvifError> {
      Ok(session.device_get_service_capabilities().await?.security.username_token)
  }
  ```

- **0.14。** 裝置未提供 discovery mode 時，`get_discovery_mode` 回傳
  `Err(SoapError::MissingField("GetDiscoveryModeResponse/DiscoveryMode"))`，過去則
  回傳 `Ok("")`。

## PTZ

- **0.15。** `ptz_set_configuration` 改送 ONVIF 規範的拼寫
  `DefaultAbsolutePantTiltPositionSpace`，並送出過去會遺漏的 `PanTiltLimits` 與
  `ZoomLimits`。實際攝影機收到的是新的 body；任何比對完整 request body 的程式會看到
  三個新元素。
- **0.15。** 當 `pan_tilt_limits` 為 `Some` 但 `y_range: None` 時，
  `ptz_set_configuration` 會在送出前回傳 `OnvifError::InvalidArgument`：schema 要求
  必須提供 Y 範圍。

## 事件與裝置探索

0.9.0 至 0.20 之間，這兩組 API 都沒有原始碼不相容變更。可以移除的自行實作見
[可由 oxvif 取代的自行實作](#可由-oxvif-取代的自行實作)：受管理的事件訂閱（0.18）
與對位址清單進行探測（0.19）。另有兩項行為說明：

- `discovery::probe` 遇到 I/O error 時仍回傳空清單。自 0.16 起，`probe_result`
  會回傳該 error。
- 0.19 以前，`discovery::probe_unicast` 無法探測任何 IPv6 位址：它組出無效的
  socket 位址，探測結果為空清單。

## 選用功能

### health 健康檢查

- **0.10。** `health::Category` 新增 `Coverage`，並改為 `#[non_exhaustive]`。
- **0.12。** `ProfileAssessment::profile_s`、`profile_t` 與 `profile_g` 由 tuple
  改為 `ProfileState { verdict, missing, unverified }`。`ProfileVerdict` 新增
  `Inconclusive`，用於必要檢查無法執行的 profile。`ProfileVerdict` 與 `CheckStatus`
  的 `kind` 改以小寫序列化，`CheckResult::elapsed` 改為 `Option<Duration>`。0.11 或
  更早版本以 JSON 儲存的 `HealthReport` 無法載入，請重新執行檢查。
- **0.13。** `HealthReport` 新增 `captured: Vec<CapturedExchange>`。Struct literal
  必須列出此欄位；不含此欄位的 JSON 仍可載入。
- **0.19。** `health::ErrorClass` 改為 `#[non_exhaustive]`；見[錯誤處理](#錯誤處理)。

### metamorph

- **0.14。** `FixtureStore::lookup` 的第一個參數改為 SOAP action：
  `lookup(action, key_canon)`。單靠 key 無法區分 Media1 與 Media2。
- **0.14。** 含 SOAP fault 的已錄製回應歸類為 `ParseStatus::Faulted`，而非
  `Failed`。`failures()` 與 `all_parsed()` 不包含 fault；`faulted()` 會列出它們。
  計算 `Failed` 判定數量的程式碼會看到較少的數量。
- **0.14。** 空的 report 呼叫 `SweepReport::is_complete()` 時回傳 `false`。
- **0.17。** 多個 fixture 共用相同 action 與 key 時，`lookup` 回傳 `None`。若有
  request 內容，請改用 `lookup_request(action, request)`。降版前請先備份錄製資料：
  較舊的讀取程式可能把這些項目合併。

### mock 與 mock-server

對 mock 執行的測試會面對一個更嚴格、具多個通道的裝置。詳情見
[Mock 裝置參考](mock-server_zh.md)。

- **0.15。** Mock 為具兩個 PTZ 雲台的雙感測器攝影機。`Profile_4` 沒有 PTZ 組態，
  因此對它的所有 PTZ 操作都會回傳 fault。未帶 token 的單一通道請求、未知的 token，
  以及未帶 profile token 的 PTZ 請求，都會回傳 fault，而不再以預設通道回答。
  `SetVideoSourceMode` 改為回傳 fault，不再回報成功。`DeviceState` 結構改變：
  `video_encoder` 改為 `video_encoders: Vec<VideoEncoderState>`，`PtzState` 以 PTZ
  node token 為 key 保存 `channels`，並新增 `metadata`、`storage` 與 `recording`。
  預設建立兩個 metadata 組態與三個儲存項目。
- **0.17。** 原始 fixture 必須標明其 operation 與欄位，並提供完整候選值；不完整者
  會回傳 fault。部分 fault 帶有 SOAP Sender 或 Receiver code 與巢狀 subcode；client
  的 `subcode` 為第一層。Mock 未模擬其效果的 operation 會回傳
  `mock:UnmodeledEffect`，除非測試以 `with_acknowledgment_only(AckOnlyOperation::…)`
  明確選用。oxvif 不會改寫或修復 0.16 或更早版本儲存的 mock 狀態，重複使用前
  請先檢查。
- **0.19。** Mock 預設建立兩個音訊輸出（新增 `AOC_2`）與兩個音訊解碼器（新增
  `ADC_2`），`GetServices` 列出十個服務，包括 Analytics。事件 `Seek` 與錄影匯出
  只有在測試以 `AckOnlyOperation::EventsSeek` 或 `AckOnlyOperation::RecordingExport`
  明確選用時才會回應。
- **0.20。** Rust API 沒有變更；以下是測試可能斷言過的回應。`GetStreamUri` 回應
  `rtsp://<host>:<RTSP port>/mock/stream/<ProfileToken>`，不再對所有 token 回應同一個固定位址；
  不存在的 profile 會得到 `ter:NoProfile` Fault。`MockServer` 另外監聽第二個 TCP 埠供 RTSP 使用，
  `GET /` 回應設定頁面而不是 `404`。`mock-server` feature 另外啟用 `serde_json`、`rtsp-types` 與
  `digest_auth`。範例 `mock_fleet_serve` 已移除；`oxvif serve --mock` 讀取相同的 manifest，
  但裝置 ID 必須是小寫。

### oxvif-cli 函式庫

- **0.17。** 在互動式探索清單中，跳至第一筆符合項目改用 `gg`，不再是 `g`。
- **0.18。** `ExecutionOptions` 新增 `soap_auth`、`media_service` 與
  `rtsp_probe`。Struct literal 請以 `..Default::default()` 結尾。
- **0.20。** `CommandId` 新增 `Serve`。列出所有 variant 的 `match` 需要補上對應的 arm。

## 可由 oxvif 取代的自行實作

### 自行從 Media2 退回 Media1

若您自行從 Media2 讀取 profile，失敗時再退回 Media1，請改用
`media_catalogue(MediaSelection::Auto)` 與 `media_stream_uri`。Auto 會在裝置公告
Media2 時優先使用 Media2，只有在 Media2 不存在或回報該 operation 不支援時才使用
Media1；其他 Media2 失敗（例如驗證錯誤）會直接回傳。自 0.19 起，`?` 可將其錯誤
轉換為 `OnvifError`。

```rust,no_run
use oxvif::media_workflow::{MediaSelection, StreamRequest};
use oxvif::{OnvifError, OnvifSession};

async fn first_stream(session: &OnvifSession) -> Result<Option<String>, OnvifError> {
    let catalogue = session.media_catalogue(MediaSelection::Auto).await?;
    // 多感測器攝影機會列出每個鏡頭的 profile。
    let Some(profile) = catalogue.profiles.first() else {
        return Ok(None);
    };
    let uri = session
        .media_stream_uri(&profile.handle(), StreamRequest::Rtsp)
        .await?;
    Ok(Some(uri.uri().to_string()))
}
```

### 自行撰寫的事件重新連線迴圈

若您在輪詢失敗時自行重新建立 pull-point 訂閱，請改用
`managed_events_recovering`。它會續訂訂閱、改用替代的 pull point，並告知可能遺漏
事件的區間。

```rust,no_run
use oxvif::OnvifSession;
use oxvif::events::{ManagedEvent, ManagedEventOptions};

async fn watch(session: &OnvifSession) -> Result<(), Box<dyn std::error::Error>> {
    let mut events = session
        .managed_events_recovering(ManagedEventOptions::default(), None)
        .await?;
    while let Some(item) = events.next().await {
        match item {
            Ok(ManagedEvent::Notification(event) | ManagedEvent::Recovered(event)) => {
                println!("{}", event.to_legacy().topic);
            }
            Ok(ManagedEvent::RecoveryGap { since }) => println!("events after {since} may be missing"),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let report = events.close().await;
    println!("stopped: {:?}", report.stop);
    Ok(())
}
```

函式庫指南的[中斷後仍持續的事件監看](../LIBRARY_GUIDE_zh.md#中斷後仍持續的事件監看)
說明 snapshot、遺漏區間與清理。

### 逐一探測子網路中的位址

若您以迴圈呼叫 `probe_unicast`，請改用 `probe_unicast_targets`。它以受限的速率送出、
在總期限到達時停止、可探測 IPv6 位址，並回報無法送出或未能及時探測的位址。

```rust,no_run
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;
use oxvif::discovery::{self, UnicastProbeOptions};

async fn scan() -> std::io::Result<()> {
    let targets = (1..=254).map(|host| IpAddr::V4(Ipv4Addr::new(192, 168, 1, host)));
    let options = UnicastProbeOptions::default().with_deadline(Duration::from_secs(15));
    let report = discovery::probe_unicast_targets(targets, &options).await?;
    for found in &report.devices {
        println!("{} answered from {:?}", found.device.endpoint, found.responders);
    }
    println!("{} addresses not probed before the deadline", report.not_probed.len());
    Ok(())
}
```

它只探測您列出的位址，不會從本機網路介面推算子網路。
