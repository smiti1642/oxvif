# 下游採用計畫（候選 0.19）

[English](downstream-adoption-plan.md) | [繁體中文](downstream-adoption-plan_zh.md)

狀態：DONE — 2026-12-16 撰寫；2026-12-16 已交付：A1（`6b6f1c3`）、A2（`ae59894`）、A3（`bc6fe4d`，另含 `8a3c8d5` 與 `26dfcec`）、A4（`e5ba41e`，另含 `cc5f4cd`）、A5（`b4344a6`）與 A6（`713e64a`）；2026-12-17 已交付：A7（`e94b870`），Docker 已由維護者移出其範圍。[驗收](#驗收)中的檢查已於 2026-12-17 在 0.19.0 候選版上執行（見最後一筆交付證據），本檔隨之移至 `docs/done/`。打 tag、release staging 與發布是另外的步驟。程式走訪基準為 `master`
`13ac56efb88b4c185ba3e0ca2393b457f7f572b2`，workspace 0.18.0。本計畫不授權版本
變更、發布、push，也不授權在其他專案的 repository 留言或開 issue。

外部使用調查顯示，下游專案自行重寫的幾項功能，0.18 其實已經內建，但它們停在
0.8、0.12、0.17 等舊版而用不到。所以本版的主線是**讓現有使用者升級得上來、
用得到已交付的能力**，不新增 ONVIF 服務。

| 章節 | 用途 |
| --- | --- |
| [證據來源與限制](#證據來源與限制) | 調查來源、本計畫自行查證的範圍 |
| [下游觀察與現況](#下游觀察與現況) | 每項觀察對照 0.18 原始碼 |
| [工作包](#工作包) | A1–A7 修改方向與完成條件 |
| [交付順序](#交付順序) | 相依關係、版本號與發布條件 |
| [決策點](#決策點) | 需要維護者決定的項目 |
| [範圍外](#範圍外) | 刻意不做的事與原因 |
| [驗收](#驗收) | 品質關卡與擾動驗證 |
| [與既有計畫的關係](#與既有計畫的關係) | 不重排已交付工作 |

## 證據來源與限制

- **調查**：2026-12-16 由另一個 Agent 以 GitHub 公開程式碼搜尋完成。共找到 11 個
  外部專案在程式碼中使用 oxvif，fork 不計入；使用版本從 0.8 到 0.18。
  crates.io 下載數 13,490，近 90 天 7,386。
- **本計畫自行查證的部分**：
  - `dmm/exopticon` 的 `Cargo.toml` 與 `Cargo.lock` 都是 `oxvif` 0.17.0；
    `exopticon/src/api/cameras/onvif_probe.rs` 以 `NoSubscriber` 關閉 oxvif 日誌，
    並附註解說明理由。
  - PR #16、#17 的狀態與整合提交。
  - 下表「0.18 現況」一欄的每個 `path:line`，基準都是上述提交。
- **未查證**：其餘專案的用法細節，以及「約 7 個專案走主流程」等數字，都沿用調查原文。
- **調查本身的限制**：只看得到公開 repository 的預設分支；下載數包含 CI 與鏡像站；
  GitHub Dependents 頁面列出的專案少於實際數量。

## 下游觀察與現況

| # | 下游觀察（調查） | 0.18 現況（已查證） | 缺口 |
| --- | --- | --- | --- |
| U1 | 主流程是 `OnvifSession` → `get_profiles` → `get_stream_uri`，約 7 個專案 | README 快速上手（[README.md:73](../../README.md)、[README_zh.md:71](../../README_zh.md)）與 crate 首頁（[src/lib.rs:209](../../src/lib.rs)）都示範這條路；[session.rs:674](../../src/session.rs) 與 `:704` 只走 Media1 URL | 最多人走的路徑不經過自動選擇 |
| U2 | 自行實作「先試 Media2、失敗退回 Media1」（dmm、loren2018tw） | [media_workflow.rs:323](../../src/media_workflow.rs) `media_catalogue(MediaSelection::Auto)` 已提供。但 `:153` 的 `select(None)` 只接受「剛好一個 profile」；`:184` 的 `MediaCatalogueError` 回傳時包成 `Box`，且沒有 `From` 可轉成 `OnvifError`，無法直接用 `?` | 易用性 |
| U3 | 自行實作事件續訂與重建（nevi-me、irisd、jthope） | [events/managed.rs:328](../../src/events/managed.rs) `managed_events_recovering()` 已提供，但只寫在 [releases/0.18.0.md:110](../releases/0.18.0.md)；[LIBRARY_GUIDE.md:1221](../../LIBRARY_GUIDE.md) 只示範 `managed_events` | 文件可見度 |
| U4 | 逐一 IP 呼叫 `probe_unicast` 掃描網段（dmm、ArgusCapture、jthope） | [discovery.rs:265](../../src/discovery.rs) 一次只接受一個 IP；`:371` 每次呼叫綁一個新 socket；任何 I/O 錯誤都回傳空 `Vec` | 真正的缺口 |
| U5 | 用 `NoSubscriber` 關掉 oxvif 日誌，怕攝影機流量進到 log（dmm，0.17.0） | 將整個 SOAP 請求與回應寫入 `trace` 的程式（`cd8c6f7`）最早出現在 v0.9.4（原寫 v0.10.0，已更正，見 A4 交付證據）；0.18.0 的 `bfe82a4` 改成只記 metadata（[client/mod.rs:297](../../src/client/mod.rs)） | 已修，但下游不知道 |
| U6 | 把 `OnvifError` 的 401、HTTP 錯誤、SOAP Fault 轉成自己的錯誤型別（jthope） | `OnvifError`（[error.rs:39](../../src/error.rs)）、`SoapError`（[soap/error.rs:32](../../src/soap/error.rs)）、`TransportError`（[transport.rs:63](../../src/transport.rs)）都沒標 `#[non_exhaustive]`。0.12–0.17 變體完全沒變，0.18 一次新增 4 個：`RecordingSearchIncomplete`、`ResourceLimit`、`Deadline`、`ResponseTooLarge` | 下次新增變體仍是破壞性變更 |
| U7 | 鎖定 `=0.12.0`，理由是單人維護、bus factor = 1（TOTHTOT）；另有專案停在 0.8 | [SECURITY.md](../../SECURITY.md) 寫明 0.15 以前不再提供安全修補；[docs/releases/](../releases/) 只從 0.15.0 開始 | 沒有跨多版的遷移指南 |
| U8 | 調查認為 PR #16、#17「未合併就關閉」 | 兩者都已整合：#16（dmm）為 `f9448e5`、#17（luca-seemann）為 `563bbcf`，皆於 0.17.0 發布；但 [CHANGELOG.md:255](../../CHANGELOG.md) 只寫「保留貢獻者署名」，沒有列出名字 | 外界看到的呈現 |
| U9 | 自建 runtime 並用 `block_on` 呼叫（jthope） | 沒有同步 API | 不做，見[範圍外](#範圍外) |
| U10 | 自訂 `Transport`，加入自己的 TLS 憑證檢查（irisd） | [transport.rs:126](../../src/transport.rs) 的 `soap_post` 簽名從 0.12 到 0.18 不變，新增的方法都有預設實作 | 無；維持現狀 |
| U11 | 下游多為 NVR 與伺服器軟體，可能以 Linux 為主（維護者 2026-12-16 的觀察；調查未記錄平台，尚未查證） | 沒有任何文件提到 Docker 或防火牆；開發與實機驗證都在 Windows 上，Linux 行為只來自 x86_64 與 aarch64 的 CI 測試 | 探索功能在 Linux 上的部署既無文件也未實測 |

## 工作包

### A1 — 錯誤 enum 的最後一次破壞（必要，破壞性）

目的：之後新增錯誤種類不再破壞下游的窮舉 `match`，對應 U6。

- 為 `OnvifError`、`SoapError`、`TransportError` 加上 `#[non_exhaustive]`。
  其他目前仍是窮舉的公開 enum 列入 [D1](#決策點)：
  - `HttpTransportBuildError`（[transport.rs:156](../../src/transport.rs)，0.18 新增）
  - `health::ErrorClass`（[health/report.rs:126](../../src/health/report.rs)）
  - `stream_probe::talkback::InputError`（[talkback.rs:59](../../src/stream_probe/talkback.rs)）
- 只標 enum 本身。變體的建構方式與 crate 內部的 `match` 都不受影響。
- 修正 workspace 內因此無法編譯的窮舉 `match`，範圍包括 `crates/oxvif-cli`、`tests/`
  與 `examples/`。全部改為明確的萬用分支，並保留原本已列出的分支，不得順手改動行為。
- 每個 enum 的 `///` 註明「次版本可能新增變體」；CHANGELOG 的遷移段落提供一行範例：
  下游需新增 `_ =>` 分支。

完成條件：

- [x] 三個核心 enum 加上屬性，D1 選定的 enum 也一併加上。
- [x] 每個標記的 enum 各有一個 `compile_fail` doctest，內容為窮舉 `match`。
      doctest 以外部 crate 身分編譯，所以這是屬性確實存在的常駐證明。
- [x] 擾動驗證：移除其中一個屬性後，對應的 `compile_fail` doctest 必須變紅；還原後轉綠。
- [x] oxdm 暫時改成 path 依賴可以編譯；oxdm repository 不提交任何變更。
      已驗證：oxdm 本身需要那一行遷移，見[交付證據](#交付證據)。

### A2 — 主流程預設走自動選擇（additive）

目的：最多人走的那條路徑，預設就能用到 Media2 優先、Media1 退回，對應 U1、U2。

- 依 [D2](#決策點) 移除 `media_catalogue` 的兩個摩擦點：
  1. 讓 `Box<MediaCatalogueError>` 能用 `?` 轉成 `OnvifError`。建議做法是
     `impl From<Box<MediaCatalogueError>> for OnvifError`，取出 `cause`。
     需要嘗試紀錄的呼叫端，可以在 `?` 之前自行 match。
  2. 多 profile 時取第一個：`profiles` 與 `NativeMediaProfile::handle()` 都已公開，
     `catalogue.profiles.first().map(NativeMediaProfile::handle)` 已經可行。
     建議只寫進文件，不新增 API；若 D2 決定新增 helper，名稱必須表明「這是一個選擇」，
     遵守多鏡頭規則：不能讓呼叫端以為 profile 0 就代表整台裝置。
- 快速上手範例改用 `session.media_catalogue(MediaSelection::Auto)` 加
  `session.media_stream_uri(&profile, StreamRequest::Rtsp)`，同步修改以下各處：
  - `README.md` 與 `README_zh.md`
  - `src/lib.rs` 的 `//!` 首頁
  - `LIBRARY_GUIDE.md` 與 `LIBRARY_GUIDE_zh.md`

  直接呼叫 `OnvifClient` 的範例維持 Media1，因為那是協定層級的介面。
- 不改變 `OnvifSession::get_profiles` 與 `get_stream_uri` 的語意。改了是無聲的行為
  變更，對已經能用的程式沒有好處。

完成條件：

- [x] README 範例的內容與 `src/lib.rs` 的 `no_run` doctest 一致，因此每次都會被編譯。
- [x] 正向測試：對 mock 使用 `Auto` 選到 Media2，並斷言 `catalogue.service` 與 token。
- [x] 負向測試：Media2 未宣告時退回 Media1，斷言 `attempts` 內容；
      認證失敗時停止選擇，斷言錯誤的具體 payload，不能只斷言 `is_err()`。
      若 `tests/interoperability/media.rs` 已涵蓋其中一項，引用該處並補足缺的部分，不重寫。
- [x] `?` 轉換後的 `OnvifError` 保留原始錯誤，有測試斷言其具體 payload。

### A3 — 多主機單播探測（additive）

目的：提供一個有上限、可回報錯誤的多目標探測，取代下游各自寫的逐 IP 迴圈，對應 U4。

- 新增：
  - `discovery::probe_unicast_result(ip, timeout) -> io::Result<Vec<DiscoveredDevice>>`
  - 多目標版本，接受明確的 `IpAddr` 清單，具體形狀依 [D3](#決策點) 決定。
- 契約：
  - 只探測呼叫端明確列出的目標，**不從網卡推算網段**。掃描範圍由呼叫端決定。
  - 每個位址族共用一個 socket；送出速率有上限；有總時限。
  - 依 endpoint 去重，規則與現有的 `probe_unicast` 相同。
  - I/O 錯誤由 `_result` 版本回傳，不轉成空清單。
- 既有 `probe_unicast` 保持不變。
- 不修改 CLI；若 CLI 之後要掃描網段，另立項目處理。

完成條件：

- [x] 正向測試：loopback 上兩個 responder，兩個都被找到；同一個 endpoint 回兩次只算一台。
- [x] 負向測試：沒有回應的目標回傳空結果，且不超過總時限；綁定失敗時 `_result` 回傳
      `Err`，並斷言錯誤種類。
- [x] 速率上限有測試：以送出時間戳或計數斷言，不靠睡眠時間猜測。
- [x] [OPERATIONS.md](../../OPERATIONS.md) 及其中文版、`LIBRARY_GUIDE` 雙語都已更新。

### A4 — 把 0.18 已交付的能力寫到使用者會看的地方（文件）

目的：U3、U5、U9 不需要新程式，需要的是讓使用者看得到。

- `LIBRARY_GUIDE`（雙語）新增 `managed_events_recovering()` 小節，內容包括恢復行為、
  可能遺漏事件的回報方式，以及清理方式。
- `LIBRARY_GUIDE`（雙語）新增「日誌與隱私」小節：
  - 0.18 起 client 只記錄 operation、耗時、位元組數與錯誤類別。
  - 0.9.4–0.17.1 在 `trace` 層級會記錄完整 SOAP，內容包括 WS-Security 標頭與攝影機
    回傳的網址。
  - 需要查看線上內容時，改用明確的 capture，分享前要先人工審閱。
- 揭露方式依 [D4](#決策點) 決定。
- `LIBRARY_GUIDE`（雙語）新增「從同步程式呼叫」短範例：自建 runtime 加 `block_on`，
  說明這是建議做法，以及本專案不提供同步 API 的原因。

完成條件：

- [x] 三個小節的中英文內容同步，雙語頁首的快速導覽表都已更新。
- [x] 每段程式碼都有對應的 `no_run` doctest 或 example，能夠被編譯。

### A5 — 累積遷移指南（文件）

目的：讓停在 0.8、0.12、0.17 的專案知道升級要改什麼，以及哪些自行實作的部分
可以換掉，對應 U7。

- 新增 `docs/migration.md` 與 `docs/migration_zh.md`，屬於公開文件，會隨套件發布；
  從 README 的文件表連結過去。
- 依 API 領域編排，不依版本流水帳：
  - 錯誤處理
  - Media2 frame rate 改為 `f32`（0.17）
  - 網路介面設定
  - 事件
  - 日誌
  - 錄影搜尋
- 另設一節「你自己寫的 X，現在可以換成 Y」：
  - Media 退回 → A2
  - 事件重連 → `managed_events_recovering`
  - 網段掃描 → A3

完成條件：

- [x] 從 0.9.0 到 0.19 的 CHANGELOG，凡是寫有「source-breaking」「exhaustive」
      「migration」的項目，在指南中各有一節，或明確標註「不影響一般使用者」並附理由。
      清點方法與結果記錄在本計畫的交付證據中。
- [x] 指南中所有「升級後」的程式碼都能編譯。

### A6 — 外部貢獻的呈現（文件與流程）

目的：外部貢獻被採納這件事，在 repository 裡看得出來，對應 U8。

- CHANGELOG 0.17.0 補上貢獻者：#16 為 @dmm，#17 為 @luca-seemann，附 PR 連結。
- 0.19 起，整合的外部 PR 在 CHANGELOG 與 release notes 中列出 handle 與 PR 連結。
- `CONTRIBUTING.md` 及其中文版說明：PR 以重新實作的方式整合時會關閉，並在 PR 留言中
  附上整合提交；這不代表被拒絕。

完成條件：

- [x] CHANGELOG 0.17.0 的條目列出兩位貢獻者並附連結。
- [x] CONTRIBUTING 雙語同步。
- 是否在 GitHub 上加 label，屬於對外操作，見 [D5](#決策點)。

### A7 — 在 Linux 伺服器與容器中探索裝置（文件）

目的：在 Linux 伺服器或容器中多播探索找不到任何裝置的使用者，能知道原因與替代做法，
對應 U11。

**範圍變更（維護者，2026-12-17）：** Docker 移出 A7 範圍。下方的 Docker 項目與 Docker
情境保留原文，但未實測；指南註明 Docker 未實測。防火牆與 WSL2 情境是在 WSL2 中對替身
攝影機實測，並非在攝影機網段上的 Linux 主機，這是維護者 2026-12-16 的選擇；詳見 A7 的
交付證據。

預期的失敗情境如下，須先實測確認，才能當作事實寫入文件：

- **Docker bridge 網路**：多播 Probe 出不了容器的網路，攝影機收不到。改用
  `--network host` 可避開。
- **預設拒絕入站的主機防火牆**（ufw、firewalld）：回應從攝影機位址的 3702 埠送回
  Probe 使用的臨時埠。連線追蹤不會把它對應到送往多播群組的封包，因此當成新的入站
  流量丟棄。
- **單播探測兩者都能避開**：回應來自 Probe 送往的位址，連線追蹤對得上，NAT 也能
  轉回。要在文件中介紹的替代做法是 A3 的 `probe_unicast_targets`。

工作內容：

- 先實測，地點為維護者指定、位於攝影機網段上的 Linux 主機。修改其防火牆或在其上
  執行 Docker，須經維護者同意。單播探測只送往維護者列出的位址。在每個情境（防火牆
  關／開；Docker bridge／host 網路）下，對同一台攝影機分別執行多播 `probe` 與
  `probe_unicast_targets`，記錄各自的回傳結果。預設 NAT 模式的 WSL2 可作為額外
  資料點，不能取代實機。
- `LIBRARY_GUIDE`（雙語）：在 WS-Discovery 下新增小節，說明實測到的症狀、原因與
  解法：host 網路、放行攝影機網段來源埠 3702 之 UDP 的防火牆規則，以及
  `probe_unicast_targets`。只列出實測時實際執行過的指令。
- 多播探測函式的 `///`：註明回傳空結果可能代表回應被過濾，不一定代表沒有裝置回應。
- 範圍外：改變探索行為、偵測防火牆、修改 CLI。

完成條件：

- [x] 上述每個情境都已在 Linux 上實測，並記入交付證據：發行版、防火牆狀態、Docker
      網路模式、呼叫的函式與結果。Docker 除外，依上方的範圍變更。
- [x] 指南小節雙語同步，且只陳述實測到的行為。
- [x] 探測函式的文件註明空結果的歧義；程式碼關卡與 `RUSTDOCFLAGS="-D warnings"` 下
      的兩種 `cargo doc` 都通過。

## 交付順序

1. **A1** 先做：它是唯一的破壞性變更，其他工作包的範例都要在它之後才能定稿。
2. **A2** 在 A1 之後：新的 `From` 實作與錯誤範例要建立在 non_exhaustive 之上。
3. **A3**、**A6** 與前兩項互不相依，可以並行。
4. **A4**、**A5** 最後做：要描述的是 A1–A3 的最終 API。
5. **A7** 與其他項目互不相依，但須先有一台位於攝影機網段上的 Linux 主機。
   實際改在 WSL2 中實測；見 A7 的範圍變更。

A1 屬於破壞性變更，版本號為 **0.19.0**。每個工作包單獨成一個提交，遵守
CLAUDE.md 的提交紀律與〈Before every commit〉的規則。

**發布條件**（維護者 2026-12-16 決定）：A1–A7 全部完成後才發布 0.19.0（A7 於 2026-12-16 加入計畫，因此也納入發布條件），
不會先單獨發布 A1。實際發布仍須另行授權，如本計畫開頭所述。

## 決策點

| # | 問題 | 建議 |
| --- | --- | --- |
| D1 | 除了三個核心錯誤 enum，還有哪些加 `#[non_exhaustive]`？ | `HttpTransportBuildError` 要加：它是 0.18 新增的，日後很可能再增加驗證項目。`health::ErrorClass` 要加：它是會持續擴充的分類。`InputError` 不加：它只有 `Full`、`Closed` 兩個狀態，與 channel 語意一一對應。 |
| D2 | `media_catalogue` 的易用性要改到什麼程度？ | 只加 `From<Box<MediaCatalogueError>> for OnvifError`；取第一個 profile 寫進文件，不新增 helper。 |
| D3 | 多目標單播 API 的形狀 | 接受 `IntoIterator<Item = IpAddr>` 與一個選項結構（每個目標的時限、總時限、送出速率）。是否回傳回應者的位址？`DiscoveredDevice` 沒有標 non_exhaustive，加欄位會破壞以 struct literal 建構的下游，建議另用包裝型別回傳。 |
| D4 | 0.9.4–0.17.1 的 trace 內容要如何揭露？ | 至少在遷移指南與 LIBRARY_GUIDE 寫明。是否發 GitHub Security Advisory 由維護者判斷：內容只在使用者主動開啟 `trace` 時才會輸出，但包含可重放期間內的 WS-Security digest。 |
| D5 | 是否主動通知下游，例如告訴 exopticon trace 已修、告訴 TOTHTOT 目前的支援範圍？ | 屬於對外發言，每一則都需要維護者明確同意。本計畫不代為執行。 |

## 範圍外

- **同步 API**（U9）：多一套平行 API 就要多維護一份；`block_on` 只需三行，由 A4 的文件處理。
- **改變 `OnvifSession::get_profiles` 的語意**：無聲的行為變更，見 A2。
- **公開 struct 加 `#[non_exhaustive]`**：會讓下游無法用 struct literal 建構，例如
  `NetworkInterfaceConfig`。這需要在 1.0 前另行決定。
- **1.0 承諾**：本計畫是 1.0 的前置條件之一，但不做這個決定。
- **CLI 掃描網段**：CLI 是唯讀的診斷工具，主動掃描網段需要另外設計安全邊界。
- **Mock 保真度 F01–F07**：繼續由各自的計畫負責，但不列為 0.19 的前置條件。
  調查中，外部使用者只拿 `MockTransport` 或 `mock-server` 做簡單測試。

## 驗收

- 每個改到程式碼的提交，依 CLAUDE.md〈Before every commit〉執行 `fmt`、兩行
  `clippy` 與涵蓋該變更的測試。A1 改的是公開 enum、A2 新增公開轉換，兩者都沒有
  小範圍的對應測試，要跑完整關卡。發布 0.19.0 前再跑一次完整關卡。
  A4、A5 會新增可編譯的範例，所以要跑它們新增的 doctest 或 example。
  A6 只改文字，不跑任何 cargo 指令。A7 的指南內容屬於文字；`///` 的修改則要跑程式碼
  關卡與兩種 `cargo doc`。
- A1 影響所有 feature 組合，發布前要跑 per-feature warning sweep，每個 feature 都必須是 0。
- 新增 intra-doc link 時，`cargo doc --no-deps --all-features` 與 `cargo doc --no-deps`
  都要在 `RUSTDOCFLAGS="-D warnings"` 下通過。
- 負向測試要斷言 payload（CLAUDE.md〈No hollow tests〉），新增的斷言要先做過擾動驗證。
- 本計畫的項目完成後，在本文件末尾記錄交付證據：提交雜湊、實際執行的關卡、
  擾動結果，以及刻意未做的事。整份完成後移到 `docs/done/`。

## 與既有計畫的關係

- [ONVIF 互通性實作計畫](../active/onvif-interoperability-plan_zh.md) 的 I01–I10 已交付
  `media_catalogue`、受管事件訂閱與認證選擇。本計畫**不重做**這些功能，只處理它們的
  易用性、文件可見度與升級路徑。
- [post-0.17 backlog](../active/post-0.17-backlog_zh.md) 的 F01–F15 維持原本的處置。
  本計畫是另一條以下游使用者為中心的主線，不關閉、也不取代其中任何一項。
- [下一版實作計畫](../active/next-version-plan_zh.md) 的 P5 實機驗收仍在等待證據，與本計畫無關。

## 交付證據

### A1 — `6b6f1c3`（2026-12-16）

- `OnvifError`、`SoapError`、`TransportError`、`HttpTransportBuildError` 與
  `health::ErrorClass` 已加上 `#[non_exhaustive]`；依 D1，`InputError` 維持窮舉。
- 每個 enum 各有一個通過的 wildcard 範例，以及一個 `compile_fail,E0004` 窮舉
  `match` doctest。逐一移除各 enum 的屬性後，恰好該 enum 的 `compile_fail` doctest
  變紅（5/5）；還原後轉綠。
- 以 wildcard 分支修正窮舉 `match`，未做其他變更：`crates/oxvif-cli/src/retry.rs`
  （未知變體不重試）與 `tests/mock_action_snapshot.rs`。
- 完整關卡全部 exit 0：fmt、兩條加上 `--workspace` 的 clippy、`cargo test
  --all-features`、`cargo test`、`cargo test -p oxvif-cli`，以及在
  `RUSTDOCFLAGS="-D warnings"` 下的兩種 `cargo doc`。
- 以暫時的 `--config patch` 指向本機路徑檢查 oxdm：原樣**無法**編譯，
  `src/views/health_overview.rs:1711` 對 `ErrorClass` 做了窮舉 `match`。加上一行
  `_ =>` 後 `cargo check --all-targets` 通過，且這是唯一的破壞。oxdm 已還原，未提交
  任何變更；oxdm 升級到 0.19 時需要加上這一行。
- 留待發版：`Cargo.toml` 升到 0.19.0，以及逐 feature 的 warning sweep。

### A2 — `ae59894`（2026-12-16）

- 依 D2 新增 `impl From<Box<MediaCatalogueError>> for OnvifError`：回傳 `cause`，
  捨棄 `attempts`。未新增挑選 profile 的 helper；範例取用
  `catalogue.profiles.first()`，並說明多感測器攝影機的第一個 profile 只是一路串流。
  `media_catalogue` 新增 `# Errors` 小節。
- `README.md`、`README_zh.md`、兩份 `LIBRARY_GUIDE` 與 `src/lib.rs` 首頁的快速開始
  改用 `media_catalogue(MediaSelection::Auto)` 與 `media_stream_uri`。README 範例
  本體已與 doctest 本體逐行比對，內容一致。舊範例中的
  `ptz_get_status(&profiles[0].token)` 已移除，因為 Media2 token 不保證是 PTZ 可用的
  profile token。`OnvifClient` 範例與 `get_profiles` / `get_stream_uri` 均未變更。
- 測試：`quick_start_auto_selects_media2`（`tests/mock_workflow.rs`）斷言 service 為
  Media2、恰有一筆 Succeeded attempt、token 為 `Profile_1`，以及 Media2 的 URI。
  `question_mark_keeps_the_original_error_and_auth_failure_stops_auto`
  （`tests/interoperability/media.rs`）斷言 `?` 之後的錯誤正是 `HttpStatus { 401,
  "fixture-status-body" }`，且從未詢問 Media1。帶 attempts 的退回情境已由
  `auto_falls_back_only_after_missing_or_qualified_unsupported` 涵蓋，未重寫。
- 擾動驗證，每項都讓預期的測試變紅：`From` 回傳其他錯誤；Auto 先試 Media1；Auto 在
  attempt 失敗後不停止。
- 完整關卡全部 exit 0：全 feature 1592 個通過、無 feature 1437 個通過，以及在
  `RUSTDOCFLAGS="-D warnings"` 下的兩種 `cargo doc`。

### A3 — `bc6fe4d`，另含 `8a3c8d5`（2026-12-16）

- `8a3c8d5` 修正閱讀程式時發現的既有缺陷：`probe_unicast` 把 IPv6 目標寫成
  `::1:3702`，因此所有 IPv6 探測都靜默地回傳空結果。此修正獨立成一個提交，並在
  CHANGELOG 的 Fixed 列出。
- 新增 `probe_unicast_targets(targets, &UnicastProbeOptions)` 與
  `probe_unicast_result(ip, timeout)`。選項依 D3 設計：送出間隔、回覆等待時間與總時限，
  預設分別為 20 ms、2 s 與 30 s。回覆來源位址放在包裝型別 `UnicastProbeMatch`，
  不放進 `DiscoveredDevice`。
- 兩項超出計畫文字的選擇。`UnicastProbeReport` 另外帶有 `send_failures`：若清單中
  某個位址（例如廣播位址）拒絕送出就中止整次掃描，比回報該位址更糟。兩個新的輸出型別
  標記 `#[non_exhaustive]`；範圍外的那一項是指下游以 struct literal 建構的既有
  struct，而這兩個型別不由呼叫端建構。
- 屬於 ICMP「port unreachable」的接收錯誤（Windows 以 connection reset 回報）會被
  略過，因為某個連接埠關閉不代表其他目標的狀況。其他接收錯誤與綁定錯誤回傳 `Err`。
- 九個使用 loopback responder 的測試，其中包括以計數驗證送出速率（10 個位址、
  100 ms 間隔、250 ms 時限：最多探測三個，其餘列在 `not_probed` 且沒有收到任何
  datagram），以及綁定 192.0.2.1 失敗並斷言 `AddrNotAvailable`。綁定測試驅動兩個
  `_result` 形式共用的引擎，因為公開函式綁定的是未指定位址。
- 九項擾動驗證，每項只讓預期的測試變紅。九個測試連續五次執行皆通過。
- 檢查：fmt、兩條 clippy、`--lib discovery`（56 個通過）、有無 feature 的
  discovery doc test，以及在 `RUSTDOCFLAGS="-D warnings"` 下的兩種 `cargo doc`。
  CLI 未變更。

### A6 — `713e64a`（2026-12-16）

- CHANGELOG 0.17.0 列出 @luca-seemann（[#17](https://github.com/smiti1642/oxvif/pull/17)）
  與 @dmm（[#16](https://github.com/smiti1642/oxvif/pull/16)）；作者與已關閉狀態
  已用 `gh pr view` 重新確認。
- `CONTRIBUTING.md` 與 `CONTRIBUTING_zh.md` 說明以重新實作整合、以
  `Co-authored-by:` 標示作者、關閉時留言引用整合提交，以及自 0.19 起以 handle 與
  連結列出貢獻。
- 僅修改文字，未執行 cargo。未在 GitHub 新增 label 或留言（D5）。

### 工作包以外

- `4365866`（已推送到 `develop`）：因應 0.18.0 之後才公布的 RUSTSEC-2026-0592、
  -0649、-0650 與 -0659 更新 lockfile；這些公告曾讓 CI 的 `cargo audit` 失敗。CI 在
  該提交通過。
- 2026-12-17，逐一稽核指南中的範例：`8cacf75`（camera 的 `--auth` 格式為
  `user/pass`）、`e040d15`（指南缺七個 camera 子指令，`camera.rs` 開頭註解缺兩個）、
  `edfbb92`（serde 的 axum handler 使用了未宣告的 `session`）。之後
  `LIBRARY_GUIDE_zh.md` 補齊到與英文版一致（`deeb3a5`，於 `aed2da3` 合併）；指南的
  Rust 區塊改為以 doctest 編譯，文件中每條 `oxvif` 指令都由 CLI 測試解析（`29e4458`、
  `5dbaf3b`，於 `a7aaa71` 合併）；`334358c` 則在兩次合併後，把中文指南的兩段
  capability 清單改為合法的 Rust。

### A3 補充 — `26dfcec`（2026-12-16）

- `7e60c10` 的 CI run 49733341576 在 macos-15 與 macos-15-intel 上有兩個 A3 測試
  失敗。在 macOS 上，從未設定 `SO_BROADCAST` 的 socket 送往 255.255.255.255 會以
  `HostUnreachable` 失敗；Windows 與 Linux 回報 `PermissionDenied`，而測試只預期後者。
  函式庫在各作業系統上的行為都正確：送出失敗、被記錄、掃描繼續。測試現在依作業系統
  取用實測得到的常數。macOS 上的結果只能由下一次 CI 確認。

### A4 — `e5ba41e`，另含 `cc5f4cd`（2026-12-16）

- 兩份 `LIBRARY_GUIDE` 新增三個小節：中斷後仍持續的事件監看、日誌與隱私、從同步程式
  呼叫。兩份快速導覽表各新增兩列並更新 Events 列。README 的功能列表加入事件恢復。
- 每段程式碼都是會被編譯的 `no_run` doctest：事件範例位於
  `OnvifSession::managed_events_recovering`，同步範例位於 crate 首頁。已用腳本確認
  兩種語言指南中的程式碼與 doctest 本體一致；在各 doctest 中改壞一個名稱，該 doctest
  即失敗。
- 事件小節的內容皆讀自 `src/events/managed.rs`。其中對長時間使用者重要的一點：
  `max_recoveries`（預設 2）計算訂閱存續期間每一次替換嘗試，因此監看程式必須在
  `RecoveryExhausted` 時重建訂閱。
- 更正：完整 SOAP 的 trace 從 **0.9.4** 起持續到 0.17.1，而不是從 0.10 起。
  `git show <tag>:src/client/mod.rs` 顯示 v0.9.3 沒有本體 trace，v0.9.4 到 v0.17.1
  的每個 tag 都有請求與回應 trace，v0.18.0 則沒有。被記錄的請求包含 `create_users`
  與 `set_user` 送出的明文 `tt:Password`。所有 tag 的 CLI 與範例都沒有安裝 tracing
  subscriber。指南、`SECURITY.md` 與 CHANGELOG 的 Security 條目都已寫明。上方 U5 列、
  A4 內文與 D4 已一併更正。
- `cc5f4cd` 讓指南中「唯一的日誌敘述」這項說法可被驗證：
  `tests/soap_trace_privacy.rs` 列出 mock 與測試以外函式庫程式碼中所有日誌或輸出
  位置，目前只有一處。在函式庫程式碼中加入 `eprintln!` 或 `tracing::debug!`，或移除
  trace 呼叫，都會讓它失敗。
- 在此發現、之後已修正：擷取時的遮蔽（`CapturingTransport`、`HealthCheck::with_capture`、
  metamorph 錄製）原本會清除 WS-Security 的 password 與 nonce，但不會清除
  `create_users` 或 `set_user` 本體中的 `tt:Password`。已於 `7892e24` 修正，並以
  `8d852e8` 合併進 `develop`，指南段落也一併更新。合併後在 `develop` 重跑：fmt、兩條
  clippy、`--lib` 的 `redact`（10）、`fixtures`（10）、`health::capture`（2）與
  `metamorph`（70），18 個使用擷取或錄製的整合測試檔加上 `mock_roundtrip`、crate
  首頁的 doctest，以及 `RUSTDOCFLAGS="-D warnings"` 下的兩種 `cargo doc`，全部 exit 0。
  移除 `tt:Password` 這一項後，兩個新的 `redact` 測試與 `fixtures` 的擷取測試轉紅。
- 檢查：fmt、兩條 clippy、受影響 doctest（有無 feature）、隱私測試，以及在
  `RUSTDOCFLAGS="-D warnings"` 下的兩種 `cargo doc`。未變更版本號。

### A5 — `b4344a6`（2026-12-16）

- `docs/migration.md` 與 `docs/migration_zh.md`，兩份 README 的文件表都已連結，且
  隨套件發布（`cargo package --list` 確認）。各節依 API 範圍編排；開頭的表格列出每項
  變更的所屬版本。
- 清點：以腳本讀取 `CHANGELOG.md` 從 `[Unreleased]` 往下至 `[0.8.6]`（不含）的
  範圍，列出所有符合 `source-breaking`、`exhaustive` 或 `migration`（不分大小寫）的
  行，共 16 行、14 個項目。行號以 `0468d96` 為準，即加入本工作包條目之前。

  | 行 | 版本 | 項目 | 指南中的位置 |
  | --- | --- | --- | --- |
  | 27 | 0.19 | 五個錯誤 enum 改為 `#[non_exhaustive]` | 錯誤處理 |
  | 41 | 0.19 | `talkback::InputError` 維持 exhaustive | 錯誤處理 |
  | 157 | 0.18 | `RecordingSearchIncomplete` | 錄影搜尋；錯誤處理 |
  | 172 | 0.18 | `SoapError::ResourceLimit` | 錯誤處理；HTTP 傳輸與回應上限 |
  | 178 | 0.18 | 傳輸與建構錯誤的新 variant | 錯誤處理 |
  | 229 | 0.18 | `TransportError::Deadline` | 錯誤處理 |
  | 306 | 0.18 | keyring 維持原版，「pending a separate migration review」 | 不影響一般使用者：屬於 CLI 憑證儲存的相依套件選擇，沒有 API 變更 |
  | 346 | 0.17 | 指向完整 changelog 與遷移說明的連結 | 其遷移表的每一列：Media2 幀率、媒體組態、mock、metamorph、oxvif-cli 函式庫 |
  | 538 | 0.16 | 「exhaustive」的 `CommandId`／`CommandSpec` 目錄 | 不影響一般使用者：此處的 exhaustive 指 CLI 列出所有命令，沒有 Rust API 變更 |
  | 1400 | 0.14 | `ParseStatus::Faulted` | metamorph |
  | 1770 | 0.12 | 健康檢查報告的 JSON 遷移 | health 健康檢查 |
  | 1799 | 0.11 | `SoapError::Fault` 新增欄位 | 錯誤處理 |
  | 1876–1879 | 0.10 | `health::Category` | health 健康檢查 |
  | 1993 | 0.9.8 | `set_network_interfaces` 改收 struct | 網路介面組態 |

- 這三個關鍵字會漏掉大部分的不相容變更，因此第二輪閱讀了同一範圍內所有
  `### Breaking`、`Changed (breaking)`、`Compatibility` 與 `**Breaking` 條目（0.9.0、
  0.9.8、0.10、0.11、0.12、0.14、0.15 的十八條、0.17 與 Unreleased）、0.13 的
  `HealthReport.captured`，以及條目所連結的遷移說明：`docs/releases/0.17.0-changelog.md`
  的「Breaking changes and migration」與 `docs/releases/0.18.0.md` 的「Rust upgrade
  notes」。每一項都已寫入指南。0.17 有兩項是限制說明而非原始碼變更，未列入：組態匯出
  不是可還原的備份，以及 mock 回執不能證明實體效果。
- 發現：0.9.8 條目中的遷移程式碼片段從未能編譯。它使用 `v4`、`v6` 欄位並把 token 放在
  struct 內；`6671f86` 加入的 struct 是 `ipv4`／`ipv6: Option<IpStackConfig>`、
  `manual: Vec<ManualAddress>`，token 為獨立參數。該條目維持原文；指南提供可編譯的範例，
  並註明該片段無法編譯。
- 兩份指南中的每個 Rust 區塊都透過 `src/lib.rs` 中兩個 `#[cfg(doctest)]` 項目成為
  doctest：20 個可編譯，各語言的升級前片段為 `rust,ignore`。有無 `--all-features` 皆
  通過。將其中一個區塊讀取的欄位改名後，該區塊以 E0609 失敗。`CLAUDE.md` 已將兩份指南
  列入會被編譯程式讀取的文件。
- 每項 API 陳述都對照目前原始碼確認：簽章、欄位名稱、`src/soap/complete.rs` 中固定的
  XML 上限、`MediaSelection::Auto` 的退回規則，以及以 `with_transport` 安裝的傳輸層
  會自行處理 HTTP Digest。
- 檢查：fmt、兩條 clippy、有無 feature 的指南 doctest，以及對兩份指南、兩份 README
  與 `CHANGELOG.md` 的連結與錨點檢查（刻意放入的錯誤錨點有被抓到）。未變更版本號。

### A7 — WSL2 實測（2026-12-16，部分）

- 主機：Windows 10 19045 上 WSL2 的 Ubuntu 20.04.6 LTS，kernel
  6.18.54.1-microsoft-standard-WSL2。Windows 10 上的 WSL 只有 NAT 模式。
- 工具以本樹 `8864f34`、Rust 1.99.1 建置，用完即刪：一個程式印出
  `discovery::probe_result(3 s)` 與 `probe_unicast_targets(.., &UnicastProbeOptions::default())`
  的回傳結果；另一個以 `mock::DiscoveryResponder::spawn_many("0.0.0.0:3702",
  Some(interface), ..)` 充當攝影機。
- **WSL2 NAT**：在 WSL 內呼叫 `probe_result` 回傳 `Ok`，0 台裝置；同時間在同一個
  LAN 的 Windows 主機上呼叫，回傳 181 台。從 WSL 對 LAN 攝影機的單播探測依維護者
  選擇未測。
- **防火牆**：替身攝影機跑在 veth 後方的 network namespace 中（攝影機 10.77.0.2，
  WSL 端 10.77.0.1），沒有任何封包送到 LAN。

  | ufw | `probe_result` | `probe_unicast_targets` | 觀察 |
  | --- | --- | --- | --- |
  | 未啟用 | 1 台 | 1 台 | 線上看得到回應 |
  | 啟用，預設拒絕入站 | `Ok`，0 台 | 1 台 | 多播的回應有出現在線上；kernel log 有一筆 `SRC=10.77.0.2 SPT=3702` 的 `UFW BLOCK` |
  | 啟用，另加 `ufw allow proto udp from 10.77.0.0/24 port 3702` | 1 台 | 1 台 | |

  這在此 kernel 上證實了防火牆的假設：攝影機有回應，ufw 丟棄了多播探測的回應，而
  `probe_result` 回報成功並給出空清單。單播的回應能通過，是因為它對得上探測封包的
  連線追蹤紀錄。上表的 `ufw allow` 可作為指南中列出的指令。
- 未測：Docker（維護者延到有 Linux 主機時再測）、firewalld、手寫 nftables 規則，以及
  穿過 WSL NAT 的單播。在 Docker 實測前，A7 第一個勾選框維持未勾。
- 已確認還原：ufw 回到未啟用（`ENABLED=no`），`/etc/ufw/user.rules` 中沒有含 3702
  的規則，namespace 與 veth 都已移除。`ufw default` 把 `/etc/default/ufw` 改寫為
  DROP/ACCEPT/DROP；原本的值未記錄，但這是套件預設值，而且 ufw 未啟用時不生效。
- 已刪除：WSL 內的建置目錄（402 MB）與 Windows 端的建置目錄（486 MB）。下載到 WSL
  `~/.cargo/registry` 的 crate 留在該共用快取中。

### A7 — `e94b870`（2026-12-17）

- 範圍：維護者於 2026-12-17 將 Docker 移出 A7。第一個勾選框依 WSL2 中實測的情境勾選
  （見上方的部分紀錄）：ufw 未啟用、ufw 預設拒絕、ufw 加上放行規則，以及 WSL2 NAT。
  依維護者 2026-12-16 的選擇，沒有使用攝影機網段上的 Linux 主機，也沒有使用真實攝影機。
- `LIBRARY_GUIDE.md` 與 `LIBRARY_GUIDE_zh.md`：在「Unicast probes」之後新增「When
  multicast discovery finds nothing」小節。每項陳述都對應實測的一列：預設拒絕時回傳
  `Ok` 但沒有裝置、來源埠 3702 的 `UFW BLOCK` 紀錄、放行規則（照實際執行的指令列出，
  並註明要替換子網路）、未加規則時單播仍找到替身攝影機，以及 WSL2 NAT 找到 0 台而
  Windows 主機找到 181 台。小節也列出未實測的項目：Docker、firewalld、nftables，以及
  穿過 WSL2 NAT 的單播。工作內容原本列出的「host 網路」解法未寫入，因為那屬於 Docker
  情境。
- `src/discovery.rs`：`probe` 新增 `# Empty results` 一節；`probe_result`、
  `probe_result_on` 與 `probe_rounds` 連到該節。
- 檢查：fmt、兩條 clippy、`--lib discovery`（56 個通過）、文件範例檢查（新小節使後面
  區塊的行號移動，已重新產生 `tests/doc_examples.md`）、所有 doctest（217 個通過、4 個
  ignored，另 5 個通過），以及 `RUSTDOCFLAGS="-D warnings"` 下的兩種 `cargo doc`。產生
  的 `fn.probe_result.html` 連到 `fn.probe.html#empty-results`。
- 未做：依 A7 工作內容，未改變探索行為、未偵測防火牆，CLI 也未修改。

### 發行候選版 — `5530cae`、`5b38e12`、`36926c9`（2026-12-17）

- `5530cae` 將 workspace 設為 0.19.0 並更新各處版本引用；`5b38e12` 將 lockfile 中
  `cargo audit` 回報為 yanked 的四個 crate 升級（`serde`、`serde_core`、`serde_derive`
  1.0.229 -> 1.0.230，`pin-project-lite` 0.2.17 -> 0.2.19）；`36926c9` 新增中英文發行說明。
- 完整檢查跑了兩次，一次在改版本之後，一次在 lockfile 變更之後，兩次結果相同：fmt；
  兩條帶 `-D warnings` 的 workspace clippy；`cargo test --workspace --all-features
  --no-fail-fast`（1779 個通過、0 個失敗、9 個 ignored）與不啟用 feature 的版本（1479 個
  通過、0 個失敗、9 個 ignored）；`RUSTDOCFLAGS="-D warnings"` 下的兩種 `cargo doc`；以及
  `cargo +1.88.0 check --workspace --all-features`。
- 依本計畫 A1 的要求執行逐一 feature 的警告檢查：十一項全部為 0。
- Schema 形狀檢查：使用 `packaging/verify_schemas.py fetch` 取得的固定 schema 集（23 個檔，
  含 SOAP 1.2 envelope，攤平到 repo 外的單一目錄，用完即刪）。171 份回應、0 項發現。
  語料來自 `src/client/` 的七個服務，因此不涵蓋這次新增路由的 35 個 scoped 操作。
- `cargo audit`：0 個漏洞；`5b38e12` 之後剩 3 個允許的警告，全為 `unmaintained`
  （zbus_names、zvariant、zvariant_derive）。`cargo publish --dry-run -p oxvif` 與
  `cargo package -p oxvif-cli --list` 通過；`oxvif agent guide` 回報 cli_version 0.19.0。
- `cargo outdated --depth 1`：落後 patch 版本的有 tokio 1.54.2、tracing 0.1.45、
  socket2 0.6.7、clap 4.6.10 等；落後不相容版本的有 digest_auth 0.4、if-addrs 0.16、
  rtsp-types 0.2、keyring 4，以及僅供開發的 jsonschema 0.66。皆無安全公告，留給例行的相依套件
  批次處理。
- 未做：標註發布日期、打 tag、release staging 與發布。
