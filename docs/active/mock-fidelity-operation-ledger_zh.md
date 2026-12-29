# Mock 可信度逐操作清冊

[English](mock-fidelity-operation-ledger.md) | [繁體中文](mock-fidelity-operation-ledger_zh.md)

## 現況校準（2026-11-11）

程式基準：`001c787`。本節是目前工作入口；下方舊日期的狀態與數量保留為歷史證據。歷史證據保留原驗證版本；本次新檢查彙整於後續清單；[後續清單](post-0.17-backlog_zh.md) 負責排程。 對應來源連結見 [英文版](mock-fidelity-operation-ledger.md#current-calibration-2026-11-11)，0.17 驗收見 [最終紀錄](../done/release-0.17-finalization_zh.md)。

| 分類 | 處置與證據 |
| --- | --- |
| 已確認 | 這是持續維護的 source inventory；checker 對照 205 路由、226 個用戶端 Action 位置（其中 0 個在 `src/mock/dispatch.rs` 宣告為 Unrouted）與 reader index。B16 兩個路由已實作。 |
| 剩餘工作 | 每列 PARTIAL 是欄位／Fault／效果等稽核覆蓋，不是功能不存在。W26 整合完成不代表模擬同步效果；更廣 Media 契約由 W10／W16／W17 負責。 |
| 下一步／完成條件 | 改路由前開啟對應 W 工作卡；完成後同步雙語 rows、checker 與精確語意測試。清冊一致不等於協定驗收。 |

初始程式碼基準：`b134f73`，2026-09-10；表列含後續具名批次。本文件是專案原始碼清冊，
不是 ONVIF schema 目錄，也不代表符合規格。它列出 **11** 個正式 sub-dispatcher
的 **205** 個 Action。同一個 match 分支涵蓋多個 Action 時，每個 Action 各列一筆。

先閱讀[施工檢查表](mock-fidelity-execution-checklist_zh.md)；
政策與歷史證據保留於[主計畫](mock-fidelity-hardening-plan_zh.md)。
修改路由前，先開啟其對應列及工作項目。

| 章節 | 用途 |
| --- | --- |
| [現況校準](#現況校準2026-11-11) | 已交付、剩餘工作與下一步 |
| [追蹤契約](#追蹤契約) | 欄位意義及完成證據 |
| [device](#device) | 38 個路由分支；W13 |
| [device_io](#device-io) | 1 個路由分支；W13 |
| [media](#media) | 48 個路由分支；W10/W26 |
| [media2](#media2) | 43 個 Action；W10/W26 |
| [ptz](#ptz) | 27 個路由分支；W11 |
| [imaging](#imaging) | 8 個路由分支；W12 |
| [events](#events) | 9 個路由分支；W15 |
| [recording](#recording) | 14 個路由分支；W14 |
| [search](#search) | 10 個完整 Action；W14 |
| [replay](#replay) | 2 個路由分支；W14 |
| [analytics](#analytics) | 5 個路由分支；R35 |
| [維護方式](#維護方式) | 程式碼差異及變更流程 |

## 追蹤契約

B16：[Media synchronization 工作卡及證據](../done/mock-fidelity-pr16-integration_zh.md)，
預設拒絕及明確選定的收件確認，不代表實際串流。

K34 指 [VE1 計畫](../done/mock-fidelity-video-encoder_zh.md) 的歷史 rate 遷移，包含相依的
encoder／profile 讀取。VE1 指後續八項操作交付：完整 candidate、selector／options、
codec view 與 capacity。跨領域計畫驗收仍獨立追蹤，詳見計畫的具日期證據。

- ID 為 `dispatcher.operation`，不只使用 Action 最後一段。保留 Events 實際的
  `Request` 後綴，不與 Media 的同步點操作混淆。
- Handler 與 arguments 取自目前 dispatch expression，用於定位呼叫位置，
  **不是行為分類**。傳入 `state` 不證明寫入有效；未傳入 `body` 是請求驗證
  的待查目標，不代表操作沒有請求欄位。
- Work 指向施工檢查表中的編號工作項目。
- C＝操作契約審查；R＝請求解析；F＝一般 Fault 映射；
  B＝行為分類與狀態語意；V＝驗證證據。
- `TODO` 表示尚未依本計畫驗收，不表示沒有既有測試。`PARTIAL` 表示僅有具名
  子範圍的證據。`DONE` 必須附 commit 與確切測試名稱的證據紀錄。
  `NA:<record>` 必須有不適用理由；未支援操作仍需拒絕測試。
- 兩個 DeleteProfile 列刻意保留部分完成狀態：scalar identity 與不存在／固定 profile
  Fault 修正不等於完整路由、全部 Fault 路徑或整個操作已驗收。P1 記錄選定巢狀
  Fault 證據。E1 指主計畫第一批實作
  `b134f73`、`tests/mock_request_identity.rs` 與 `src/mock/request.rs` 的測試。
- 每列均繼承施工檢查表的 **C01–C12 全部稽核面向**及開工／結案條件。
  施工前填妥操作工作卡；不得將空白欄位解讀為不需要處理。依 D3，規範欄位表與
  schema 衍生 corpus 保留於外部，只連結去識別化結論。
- P1 指[第一批 13 張工作卡](mock-fidelity-profile-preflight_zh.md)；部分契約審閱及
  known-gap 重現不代表驗收通過。
- 下列服務實作路徑可直接開啟；以 Handler 欄的確切 symbol 搜尋定位，不固定易失效的行號。

A2：首批收件政策及 effect 邊界，詳見 [政策檢查點](../done/mock-fidelity-ack-policy-preflight_zh.md)。

A3：額外八項 effect stub 的政策遷移，詳見 [批次紀錄](../done/mock-fidelity-ack-policy-preflight_zh.md#剩餘-effect-stub-批次)。

PA1：profile 組裝、容量及引用計數子群，詳見 [批次紀錄](../done/mock-fidelity-profile-assembly_zh.md)。完整欄位／實體相容性仍分開驗收。

VS1：八項 source 讀寫／options 子群，詳見 [批次證據與限制](../done/mock-fidelity-video-source_zh.md)。列仍為 PARTIAL，不代表完整 schema／實機契約驗收。

AM1 指 [15 操作 audio／metadata 子群](../done/mock-fidelity-audio-metadata_zh.md)。
[0.17 切點](../done/release-0.17-cut_zh.md) 的 R01–R08 選定契約驗收與全計畫 C／R／F／B／V
完成分開；不得因發布或清冊數量相等而將 TODO／PARTIAL 列升級。

R35：0.18.0 之後替出貨時沒有路由的用戶端 Action 補上的路由；在各自接上之前，
`src/mock/dispatch.rs` 將其宣告為 `Unrouted`。每個 R35 列在 `tests/mock_scoped_clients.rs`
都有測試，經 `MockServer` 驅動公開 client 並斷言解析出的值或確切的 Fault。六個音訊寫入
操作是例外：client 送出前會以最新 options 檢查寫入值，因此該檔中的拒絕測試以原始 request
送出，公開 client 的寫入與讀回則位於 `tests/mock_roundtrip.rs`。這證明了路由
與 client 讀取的結構，而非操作契約，因此 C 維持 TODO。

SV1：兩個 `GetStreamUri` 路由回覆 Mock 本身的 RTSP 伺服器位址，該伺服器提供每個 profile
的影像（見[影像計畫](mock-video-plan_zh.md)）。兩者都讀取 `ProfileToken`，回覆該 profile
的串流位址；profile 不存在，或 profile 沒有 video encoder 時回覆 Fault。
`tests/mock_video.rs` 經 `MockServer` 驅動公開 client：`what_is_not_a_stream_is_refused`
在兩個服務上斷言這兩種 Fault，`a_stream_address_plays_the_h264_its_description_announces`
播放兩個服務回覆的位址。路由不讀取 `StreamSetup`，呼叫端要求的串流類型與傳輸方式不會改變
回覆，因此 C 維持 TODO。

## device

[dispatch_device](../../src/mock/dispatch.rs) · [services/device.rs](../../src/mock/services/device.rs)

| ID | Handler | Arguments | Work | C | R | F | B | V | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `device.GetServiceCapabilities` | `device::resp_service_capabilities` | `` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetSystemDateAndTime` | `device::resp_system_date_and_time` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetSystemDateAndTime` | `device::handle_set_system_date_and_time` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetCapabilities` | `device::resp_capabilities` | `base` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetServices` | `device::resp_services` | `base` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetDeviceInformation` | `device::resp_device_info` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetHostname` | `device::resp_hostname` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetHostname` | `device::handle_set_hostname` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetNTP` | `device::resp_ntp` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetNTP` | `device::handle_set_ntp` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetDNS` | `device::resp_dns` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetDNS` | `device::handle_set_dns` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetScopes` | `device::resp_scopes` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetScopes` | `device::handle_set_scopes` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetUsers` | `device::resp_users` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.CreateUsers` | `device::handle_create_users` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.DeleteUsers` | `device::handle_delete_users` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetUser` | `device::handle_set_user` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetNetworkInterfaces` | `device::resp_network_interfaces` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetNetworkInterfaces` | `device::handle_set_network_interfaces` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetNetworkProtocols` | `device::resp_network_protocols` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetNetworkProtocols` | `device::handle_set_network_protocols` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetNetworkDefaultGateway` | `device::resp_network_default_gateway` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetNetworkDefaultGateway` | `device::handle_set_network_default_gateway` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SendAuxiliaryCommand` | `device::resp_send_auxiliary_command` | `` | W13 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | A3 |
| `device.GetSystemLog` | `device::resp_system_log` | `` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetRelayOutputs` | `device::resp_relay_outputs` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetRelayOutputState` | `device::handle_set_relay_output_state` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetRelayOutputSettings` | `device::handle_set_relay_output_settings` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetSystemFactoryDefault` | `resp_empty` | `"tds", "SetSystemFactoryDefaultResponse"` | W13 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | A2 |
| `device.GetStorageConfigurations` | `device::resp_storage_configurations` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetStorageConfiguration` | `device::handle_set_storage_configuration` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.GetSystemUris` | `device::resp_system_uris` | `base` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.StartFirmwareUpgrade` | `device::resp_start_firmware_upgrade` | `base` | W13 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | A3 |
| `device.StartSystemRestore` | `device::resp_start_system_restore` | `base` | W13 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | A3 |
| `device.GetDiscoveryMode` | `device::resp_discovery_mode` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SetDiscoveryMode` | `device::handle_set_discovery_mode` | `state, body` | W13 | TODO | TODO | TODO | TODO | TODO | - |
| `device.SystemReboot` | `device::resp_system_reboot` | `` | W13 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | A3 |

## device-io

[dispatch_device_io](../../src/mock/dispatch.rs) · [services/device.rs](../../src/mock/services/device.rs)

| ID | Handler | Arguments | Work | C | R | F | B | V | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `device_io.GetDigitalInputs` | `device::resp_digital_inputs` | `state` | W13 | TODO | TODO | TODO | TODO | TODO | - |

## media

P2 為 [profile 身分成對遷移](mock-fidelity-profile-preflight_zh.md#media-profile-身分)。
完整欄位／fault policy 與所有 configuration token 尚未結案。K30 後續提供有界的空
profile token 政策，PA1 提供模型組裝／容量行為；這些批次仍只構成部分 operation 驗收。

[dispatch_media](../../src/mock/dispatch.rs) · [services/media.rs](../../src/mock/services/media.rs)

| ID | Handler | Arguments | Work | C | R | F | B | V | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `media.GetServiceCapabilities` | `media::resp_service_capabilities` | `` | W10 | TODO | TODO | TODO | TODO | TODO | - |
| `media.GetProfiles` | `media::resp_profiles` | `state` | W10 | PARTIAL | TODO | TODO | TODO | TODO | P1 |
| `media.GetProfile` | `media::resp_profile` | `state, operation` | W10 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | P1/P2 |
| `media.CreateProfile` | `media::handle_create_profile` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | P1/P2/PA1 |
| `media.DeleteProfile` | `media::handle_delete_profile` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | E1,P1/PA1 |
| `media.GetStreamUri` | `media::resp_stream_uri` | `state, operation` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | SV1 |
| `media.GetSnapshotUri` | `media::resp_snapshot_uri` | `base` | W10 | TODO | TODO | TODO | TODO | TODO | - |
| `media.SetSynchronizationPoint` | `media::handle_set_synchronization_point` | `state, operation, false` | W26 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | B16 |
| `media.GetVideoSources` | `media::resp_video_sources` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VS1 |
| `media.GetVideoSourceConfigurations` | `media::resp_video_source_configurations` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VS1 |
| `media.GetVideoSourceConfiguration` | `media::resp_video_source_configuration` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VS1 |
| `media.SetVideoSourceConfiguration` | `media::handle_set_video_source_configuration` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VS1 |
| `media.GetVideoSourceConfigurationOptions` | `media::resp_video_source_configuration_options` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VS1 |
| `media.GetVideoEncoderConfigurations` | `media::resp_video_encoder_configurations` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VE1 |
| `media.GetVideoEncoderConfiguration` | `media::resp_video_encoder_configuration` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VE1 |
| `media.GetCompatibleVideoEncoderConfigurations` | `media::resp_compatible_video_encoder_configurations` | `state, operation` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.SetVideoEncoderConfiguration` | `media::handle_set_video_encoder_configuration` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VE1 |
| `media.GetVideoEncoderConfigurationOptions` | `media::resp_video_encoder_configuration_options` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VE1 |
| `media.AddVideoEncoderConfiguration` | `media::handle_add_video_encoder_configuration` | `state, body, operation, effect` | W10 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | P1/P2/PA1 |
| `media.RemoveVideoEncoderConfiguration` | `media::handle_remove_video_encoder_configuration` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | P1/P2/PA1 |
| `media.AddVideoSourceConfiguration` | `media::handle_add_video_source_configuration` | `state, body, operation, effect` | W10 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | P1/P2/PA1 |
| `media.RemoveVideoSourceConfiguration` | `media::handle_remove_video_source_configuration` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | P1/P2/PA1 |
| `media.GetAudioSources` | `media::resp_audio_sources` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media.GetAudioSourceConfigurations` | `media::resp_audio_source_configurations` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media.GetAudioSourceConfiguration` | `media::resp_audio_configuration` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.GetCompatibleAudioSourceConfigurations` | `media::resp_audio_configuration` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.GetAudioOutputConfiguration` | `media::resp_audio_configuration` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.GetAudioOutputConfigurations` | `media::resp_audio_configuration` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.GetCompatibleAudioOutputConfigurations` | `media::resp_audio_configuration` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.GetAudioDecoderConfiguration` | `media::resp_audio_configuration` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.GetAudioDecoderConfigurations` | `media::resp_audio_configuration` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.GetCompatibleAudioDecoderConfigurations` | `media::resp_audio_configuration` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.GetAudioSourceConfigurationOptions` | `media::resp_audio_configuration_options` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.GetAudioOutputConfigurationOptions` | `media::resp_audio_configuration_options` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.GetAudioDecoderConfigurationOptions` | `media::resp_audio_configuration_options` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.SetAudioSourceConfiguration` | `media::handle_set_audio_configuration` | `state, operation, op` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.SetAudioOutputConfiguration` | `media::handle_set_audio_configuration` | `state, operation, op` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.SetAudioDecoderConfiguration` | `media::handle_set_audio_configuration` | `state, operation, op` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media.GetAudioEncoderConfiguration` | `media::resp_audio_encoder_configuration` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media.GetAudioEncoderConfigurations` | `media::resp_audio_encoder_configurations` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media.SetAudioEncoderConfiguration` | `media::handle_set_audio_encoder_configuration` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media.GetAudioEncoderConfigurationOptions` | `media::resp_audio_encoder_configuration_options` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media.GetOSD` | `media::resp_osd` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | RS1 |
| `media.GetOSDs` | `osd::list` | `state, MEDIA1, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | OS1 |
| `media.SetOSD` | `osd::set` | `state, MEDIA1, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | OS1 |
| `media.CreateOSD` | `osd::create` | `state, MEDIA1, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | OS1 |
| `media.DeleteOSD` | `osd::delete` | `state, MEDIA1, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | OS1 |
| `media.GetOSDOptions` | `osd::options` | `state, MEDIA1, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | OS1 |

## media2

[dispatch_media2](../../src/mock/dispatch.rs) · [services/media2.rs](../../src/mock/services/media2.rs) · [I08 疊加驗收](onvif-interoperability-plan_zh.md#i07i10-交付證據)

| ID | Handler | Arguments | Work | C | R | F | B | V | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `media2.GetServiceCapabilities` | `media2::resp_service_capabilities_media2` | `` | W10 | TODO | TODO | TODO | TODO | TODO | - |
| `media2.GetProfiles` | `media2::resp_profiles_media2` | `state, operation` | W10 | PARTIAL | TODO | TODO | TODO | TODO | P1 |
| `media2.CreateProfile` | `media2::handle_create_profile_media2` | `state, operation, effect` | W10 | PARTIAL | TODO | TODO | TODO | TODO | P1/PA1 |
| `media2.DeleteProfile` | `media2::handle_delete_profile_media2` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | E1,P1/PA1 |
| `media2.AddConfiguration` | `media2::handle_add_configuration_media2` | `state, body, operation, effect` | W10 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | P1/P2/PA1 |
| `media2.RemoveConfiguration` | `media2::handle_remove_configuration_media2` | `state, body, operation, effect` | W10 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | P1/P2/PA1 |
| `media2.GetStreamUri` | `media2::resp_stream_uri_media2` | `state, operation` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | SV1 |
| `media2.GetSnapshotUri` | `media2::resp_snapshot_uri_media2` | `base` | W10 | TODO | TODO | TODO | TODO | TODO | - |
| `media2.SetSynchronizationPoint` | `media::handle_set_synchronization_point` | `state, operation, true` | W26 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | B16 |
| `media2.GetVideoSourceConfigurations` | `media2::resp_video_source_configurations_media2` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VS1 |
| `media2.SetVideoSourceConfiguration` | `media2::handle_set_video_source_configuration_media2` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VS1 |
| `media2.GetVideoSourceConfigurationOptions` | `media2::resp_video_source_configuration_options_media2` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VS1 |
| `media2.GetVideoEncoderConfigurations` | `media2::resp_video_encoder_configurations` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VE1 |
| `media2.SetVideoEncoderConfiguration` | `media2::handle_set_video_encoder_configuration` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VE1 |
| `media2.GetVideoEncoderConfigurationOptions` | `media2::resp_video_encoder_configuration_options_media2` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VE1 |
| `media2.GetVideoEncoderInstances` | `media2::resp_video_encoder_instances` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | VE1 |
| `media2.GetMetadataConfigurations` | `media2::resp_metadata_configurations` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media2.SetMetadataConfiguration` | `media2::handle_set_metadata_configuration` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media2.GetMetadataConfigurationOptions` | `media2::resp_metadata_configuration_options` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media2.GetAudioSourceConfigurations` | `media2::resp_audio_source_configurations_media2` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media2.GetAudioEncoderConfigurations` | `media2::resp_audio_encoder_configurations_media2` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media2.GetAudioEncoderConfigurationOptions` | `media2::resp_audio_encoder_configuration_options_media2` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media2.SetAudioEncoderConfiguration` | `media2::handle_set_audio_encoder_configuration_media2` | `state, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media2.GetAudioOutputConfigurations` | `media2::resp_audio_output_configurations` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media2.GetAudioDecoderConfigurations` | `media2::resp_audio_decoder_configurations` | `state, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | AM1 |
| `media2.GetAudioSourceConfigurationOptions` | `media2::resp_audio_configuration_options_media2` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media2.GetAudioOutputConfigurationOptions` | `media2::resp_audio_configuration_options_media2` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media2.GetAudioDecoderConfigurationOptions` | `media2::resp_audio_configuration_options_media2` | `state, operation, op` | W10 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media2.SetAudioSourceConfiguration` | `media2::handle_set_audio_configuration_media2` | `state, operation, op` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media2.SetAudioOutputConfiguration` | `media2::handle_set_audio_configuration_media2` | `state, operation, op` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media2.SetAudioDecoderConfiguration` | `media2::handle_set_audio_configuration_media2` | `state, operation, op` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `media2.GetVideoSourceModes` | `media2::resp_video_source_modes` | `` | W10 | TODO | TODO | TODO | TODO | TODO | - |
| `media2.SetVideoSourceMode` | `media2::resp_set_video_source_mode` | `` | W10 | TODO | TODO | TODO | TODO | TODO | - |
| `media2.GetOSDs` | `osd::list` | `state, MEDIA2, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I08 |
| `media2.SetOSD` | `osd::set` | `state, MEDIA2, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I08 |
| `media2.CreateOSD` | `osd::create` | `state, MEDIA2, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I08 |
| `media2.DeleteOSD` | `osd::delete` | `state, MEDIA2, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I08 |
| `media2.GetOSDOptions` | `osd::options` | `state, MEDIA2, operation` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I08 |
| `media2.GetMasks` | `crate::mock::services::masks::handle` | `op, state, body, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I08 |
| `media2.GetMaskOptions` | `crate::mock::services::masks::handle` | `op, state, body, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I08 |
| `media2.CreateMask` | `crate::mock::services::masks::handle` | `op, state, body, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I08 |
| `media2.SetMask` | `crate::mock::services::masks::handle` | `op, state, body, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I08 |
| `media2.DeleteMask` | `crate::mock::services::masks::handle` | `op, state, body, operation, effect` | W10 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I08 |

## ptz

[dispatch_ptz](../../src/mock/dispatch.rs) · [services/ptz.rs](../../src/mock/services/ptz.rs)

PTZ1 指向 [scoped profile 身分](mock-fidelity-profile-preflight_zh.md#ptz-profile-身分)，
不表示完整 operation 已驗收；其他欄位與完整 Fault policy 仍待完成.

| ID | Handler | Arguments | Work | C | R | F | B | V | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `ptz.GetServiceCapabilities` | `ptz::resp_ptz_service_capabilities` | `` | W11 | TODO | TODO | TODO | TODO | TODO | - |
| `ptz.GetStatus` | `ptz::resp_ptz_status` | `state, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.GetPresets` | `ptz::resp_ptz_presets` | `state, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.SetPreset` | `ptz::handle_ptz_set_preset` | `state, body, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.RemovePreset` | `ptz::handle_ptz_remove_preset` | `state, body, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.GotoPreset` | `ptz::handle_ptz_goto_preset` | `state, body, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.AbsoluteMove` | `ptz::handle_ptz_absolute_move` | `state, body, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.RelativeMove` | `ptz::handle_ptz_relative_move` | `state, body, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.ContinuousMove` | `ptz::handle_ptz_continuous_move` | `state, body, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.Stop` | `ptz::handle_ptz_stop` | `state, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.GotoHomePosition` | `ptz::handle_ptz_goto_home_position` | `state, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.SetHomePosition` | `ptz::handle_ptz_set_home_position` | `state, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.GetNodes` | `ptz::resp_ptz_nodes` | `state` | W11 | TODO | TODO | TODO | TODO | TODO | - |
| `ptz.GetNode` | `ptz::resp_ptz_node` | `state, operation` | W11 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | RS1 |
| `ptz.GetConfigurations` | `ptz::resp_ptz_configurations` | `state` | W11 | TODO | TODO | TODO | TODO | TODO | - |
| `ptz.GetCompatibleConfigurations` | `ptz::resp_ptz_compatible_configurations` | `state, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.GetConfiguration` | `ptz::resp_ptz_configuration` | `state, operation` | W11 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | RS1 |
| `ptz.SetConfiguration` | `ptz::handle_ptz_set_configuration` | `state, body` | W11 | TODO | TODO | TODO | TODO | TODO | - |
| `ptz.GetConfigurationOptions` | `ptz::resp_ptz_configuration_options` | `state, body` | W11 | TODO | TODO | TODO | TODO | TODO | - |
| `ptz.GetPresetTours` | `ptz::resp_ptz_preset_tours` | `state, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.GetPresetTour` | `ptz::resp_ptz_preset_tour` | `state, body, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.GetPresetTourOptions` | `ptz::resp_ptz_preset_tour_options` | `state, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.CreatePresetTour` | `ptz::handle_ptz_create_preset_tour` | `state, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.ModifyPresetTour` | `ptz::handle_ptz_modify_preset_tour` | `state, body, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.OperatePresetTour` | `ptz::handle_ptz_operate_preset_tour` | `state, body, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.RemovePresetTour` | `ptz::handle_ptz_remove_preset_tour` | `state, body, operation` | W11 | PARTIAL | PARTIAL | TODO | PARTIAL | PARTIAL | PTZ1 |
| `ptz.SendAuxiliaryCommand` | `ptz::handle_ptz_send_auxiliary_command` | `body` | W11 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | A3 |

## imaging

[dispatch_imaging](../../src/mock/dispatch.rs) · [services/imaging.rs](../../src/mock/services/imaging.rs)

| ID | Handler | Arguments | Work | C | R | F | B | V | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `imaging.GetServiceCapabilities` | `imaging::resp_imaging_service_capabilities` | `` | W12 | TODO | TODO | TODO | TODO | TODO | - |
| `imaging.GetImagingSettings` | `imaging::resp_imaging_settings` | `state, body` | W12 | TODO | TODO | TODO | TODO | TODO | - |
| `imaging.SetImagingSettings` | `imaging::handle_set_imaging_settings` | `state, body` | W12 | TODO | TODO | TODO | TODO | TODO | - |
| `imaging.GetOptions` | `imaging::resp_imaging_options` | `state, body` | W12 | TODO | TODO | TODO | TODO | TODO | - |
| `imaging.GetStatus` | `imaging::resp_imaging_status` | `state, body` | W12 | TODO | TODO | TODO | TODO | TODO | - |
| `imaging.GetMoveOptions` | `imaging::resp_imaging_move_options` | `state, body` | W12 | TODO | TODO | TODO | TODO | TODO | - |
| `imaging.Move` | `imaging::handle_imaging_move` | `state, body` | W12 | TODO | TODO | TODO | TODO | TODO | - |
| `imaging.Stop` | `imaging::handle_imaging_stop` | `state, body` | W12 | TODO | TODO | TODO | TODO | TODO | - |

## events

[dispatch_events](../../src/mock/dispatch.rs) · [services/events.rs](../../src/mock/services/events.rs)

| ID | Handler | Arguments | Work | C | R | F | B | V | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `events.GetServiceCapabilitiesRequest` | `events::resp_event_service_capabilities` | `` | W15 | TODO | TODO | TODO | TODO | TODO | - |
| `events.GetEventPropertiesRequest` | `events::resp_event_properties` | `` | W15 | TODO | TODO | TODO | TODO | TODO | - |
| `events.CreatePullPointSubscriptionRequest` | `events::lifecycle::create` | `base, state, operation` | W15 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | EP2 |
| `events.PullMessagesRequest` | `events::lifecycle::pull` | `base, state, operation, endpoint` | W15 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | EP2 |
| `events.SubscribeRequest` | `events::resp_subscribe` | `base` | W15 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | A3 |
| `events.RenewRequest` | `events::lifecycle::renew` | `base, state, operation, endpoint, policy` | W15 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | EP2 |
| `events.UnsubscribeRequest` | `events::lifecycle::unsubscribe` | `base, state, operation, endpoint, policy` | W15 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | EP2 |
| `events.SetSynchronizationPointRequest` | `resp_empty` | `"tev", "SetSynchronizationPointResponse"` | W15 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | A2 |
| `events.SeekRequest` | `resp_empty` | `"tev", "SeekResponse"` | W15 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |

## recording

[dispatch_recording](../../src/mock/dispatch.rs) · [services/recording.rs](../../src/mock/services/recording.rs)

| ID | Handler | Arguments | Work | C | R | F | B | V | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `recording.GetServiceCapabilities` | `recording::resp_recording_service_capabilities` | `` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `recording.GetRecordings` | `recording::resp_recordings` | `state` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `recording.CreateRecording` | `recording::handle_create_recording` | `state, body` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `recording.DeleteRecording` | `recording::handle_delete_recording` | `state, body` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `recording.CreateTrack` | `recording::handle_create_track` | `state, body` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `recording.DeleteTrack` | `recording::handle_delete_track` | `state, body` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `recording.GetRecordingJobs` | `recording::resp_recording_jobs` | `state` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `recording.CreateRecordingJob` | `recording::handle_create_recording_job` | `state, body` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `recording.SetRecordingJobMode` | `recording::handle_set_recording_job_mode` | `state, body` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `recording.DeleteRecordingJob` | `recording::handle_delete_recording_job` | `state, body` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `recording.GetRecordingJobState` | `recording::resp_recording_job_state` | `state, operation` | W14 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | RS1 |
| `recording.ExportRecordedData` | `recording::export::handle` | `op, state, operation` | W14 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `recording.GetExportRecordedDataState` | `recording::export::handle` | `op, state, operation` | W14 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `recording.StopExportRecordedData` | `recording::export::handle` | `op, state, operation` | W14 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |

## search

[dispatch_search](../../src/mock/dispatch.rs) · [search runtime](../../src/mock/services/recording/search.rs) · [I10 搜尋驗收](onvif-interoperability-plan_zh.md#i07i10-交付證據)

| ID | Handler | Arguments | Work | C | R | F | B | V | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `search.GetServiceCapabilities` | `recording::resp_search_service_capabilities` | `` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `search.FindRecordings` | `recording::search::handle` | `op, state, operation, policy` | W14 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I10 |
| `search.GetRecordingSearchResults` | `recording::search::handle` | `op, state, operation, policy` | W14 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I10 |
| `search.FindEvents` | `recording::search::handle` | `op, state, operation, policy` | W14 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `search.GetEventSearchResults` | `recording::search::handle` | `op, state, operation, policy` | W14 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `search.GetSearchState` | `recording::search::handle` | `op, state, operation, policy` | W14 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | I10 |
| `search.EndSearch` | `recording::search::handle` | `op, state, operation, policy` | W14 | PARTIAL | PARTIAL | PARTIAL | PARTIAL | PARTIAL | A3, I10 |
| `search.GetRecordingSummary` | `recording::search::handle` | `op, state, operation, policy` | W14 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `search.GetRecordingInformation` | `recording::search::handle` | `op, state, operation, policy` | W14 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `search.GetMediaAttributes` | `recording::search::handle` | `op, state, operation, policy` | W14 | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |

## replay

[dispatch_replay](../../src/mock/dispatch.rs) · [services/recording.rs](../../src/mock/services/recording.rs)

| ID | Handler | Arguments | Work | C | R | F | B | V | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `replay.GetServiceCapabilities` | `recording::resp_replay_service_capabilities` | `` | W14 | TODO | TODO | TODO | TODO | TODO | - |
| `replay.GetReplayUri` | `recording::resp_replay_uri` | `state, body` | W14 | TODO | TODO | TODO | TODO | TODO | - |

## analytics

[dispatch_analytics](../../src/mock/dispatch.rs) · [services/analytics.rs](../../src/mock/services/analytics.rs)

施工檢查表中沒有涵蓋 Analytics 服務的工作項目，因此 Work 欄為 `-`，
唯一的證據是 R35。

| ID | Handler | Arguments | Work | C | R | F | B | V | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `analytics.GetServiceCapabilities` | `analytics::resp_service_capabilities` | `` | - | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `analytics.GetRules` | `analytics::handle` | `op, operation` | - | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `analytics.GetAnalyticsModules` | `analytics::handle` | `op, operation` | - | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `analytics.GetSupportedRules` | `analytics::handle` | `op, operation` | - | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |
| `analytics.GetSupportedAnalyticsModules` | `analytics::handle` | `op, operation` | - | TODO | PARTIAL | PARTIAL | PARTIAL | PARTIAL | R35 |

## 維護方式

於 repository 根目錄執行：

```powershell
rtk powershell -NoProfile -File docs/active/check-mock-fidelity-inventory.ps1 -SelfTest
```

唯讀檢查器比對路由 key、handler symbol、arguments、雙語追蹤欄位、字面值 Action
宣告、有範圍的 Media2 疊加呼叫與來源稽核索引的五種 reader 拼法。它會拒絕重複／空清冊並偵測所支援類別的
原始碼形狀差異。記憶體內自我測試不修改原始碼，
也不使用攝影機。這是原始碼形狀檢查，不是 Rust AST、call graph 或規範驗證器。
它不稽核 handler 語意，也不證明 runtime Action URI 與 body 一致；
相關工作分別列於 W00／W02／W07。W22 的原始碼清冊子項已接入
`.github/workflows/ci.yml`，在 Windows 與 Linux 使用 PowerShell 7 執行
`-SelfTest`；`package` 依賴此檢查成功。選定 corpus 亦已接入外部 schema CI。
託管結果依 revision 記於[發布證據](../done/release-0.17-cut_zh.md#驗證紀錄)；來源形狀檢查
不代表最終候選 CI 驗收或儲存庫必要狀態檢查設定已完成。

W22 本機證據（2026-09-10）：PowerShell 7 執行與 CI 相同的命令，16 個拒絕
控制案例及實際原始碼核對均通過。暫時修改 `media.GetProfiles` 清冊的 handler
後，程序以 exit 1 結束並指出對應 route target 錯誤；還原後回到 exit 0。
另已在本機檢查 YAML 解析及 package 依賴。這不是託管 Linux 執行證據，也沒有
變更分支保護設定。

新增、移除或改接路由時，必須在同一變更更新兩份表格及對應操作工作卡。
發現新的 helper、欄位或錯誤路徑時，即使此檢查通過，也須擴充工作卡及 W02
來源對照。不得只為消除失敗而提高計數、標記 DONE 或移除操作列；
移除操作須保留理由及替代 ID。

RS1: [scoped read selectors](../done/mock-fidelity-read-selectors_zh.md).

EP1: [event pull consistency](../done/mock-fidelity-event-pull_zh.md).

OS1（2026-09-23）：[有限 OSD CRUD](../done/mock-fidelity-osd-crud_zh.md) 完成 scoped candidate、每來源原子配額、綁定拒絕及只在 commit 後通知持久化／replay。Client 座標／顏色／persistence XML 與配額解析已修正。選定外部 corpus 為 198 instance／56 operation。背景色、暫存文字及任意 write extension 明確拒絕；URI／source mode 與其餘 W10 仍未完成。

EP2: [pull-point lifecycle](../done/mock-fidelity-event-lifecycle_zh.md).

EP2（2026-09-23）：[有限 pull-point 生命週期](../done/mock-fidelity-event-lifecycle_zh.md) 完成獨立 endpoint／filter／queue、原子配置、expiry／renew／unsubscribe，保留公開 RequestCtx 建構。外部 corpus 為 216 XML／59 Actions；push、property 同步、完整 topic grammar、規範 WSNT Fault detail 仍為 W15 工作。
