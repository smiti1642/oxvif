# 模擬攝影機影像計畫

2026-12-28 依 `develop` 的 `4f75046` 走訪。**狀態：V0（試做）已完成，V1 起進行中。**

## 目標

讓 VMS、NVR 或播放器加入模擬攝影機後看得到畫面。畫面有兩種來源：

| 來源 | 對象 | 內容 |
| --- | --- | --- |
| 內建測試畫面（預設） | 不想準備影片、只想確認串流有沒有通的人 | 持續變化的畫面：時鐘、畫格計數、移動標記，以及攝影機與 profile 的名稱 |
| 使用者的影片檔 | 要讓模擬攝影機看起來像真實場景的人 | 檔案裡已編碼的畫面原樣送出，循環播放 |

兩種來源都不使用影片編碼器，也不依賴 ffmpeg 或其他外部程式。

## 範圍外

- **轉碼。** 影片檔必須已經是 H.264 或 H.265。其他格式由使用者自行轉換。
- **聲音、metadata 串流、backchannel。**
- **RTSP over HTTP、多播。**
- **Profile G 回放串流**（`GetReplayUri` 回的位址）。
- **把 OSD 疊字畫進影像。** 快照維持現在的畫法，本計畫不改它。

## 現況

| 項目 | 走訪結果 |
| --- | --- |
| [`resp_stream_uri`](../../src/mock/services/media.rs)、[`resp_stream_uri_media2`](../../src/mock/services/media2.rs) | 一律回寫死的 `rtsp://127.0.0.1:554/mock/…`，不讀 `ProfileToken`，那個位址也沒有程式在聽。 |
| [`snapshot.rs`](../../src/mock/snapshot.rs)、[`font.rs`](../../src/mock/font.rs) | 快照是即時畫出的 640×360 圖，已有 8×8 點陣字型可以重用。 |
| [`VideoEncoderState`](../../src/mock/state.rs) | 每個編碼設定都有編碼、解析度、幀率上限和 GOP 長度，`Set` 會寫入。 |
| [`rtsp.rs`](../../src/rtsp.rs)、[`stream_probe.rs`](../../src/stream_probe.rs) | 函式庫已有 RTSP 用戶端（`stream-probe` feature），使用 `rtsp-types`。健康檢查的串流探測可以當作新伺服器的測試端之一。 |
| [`MockState`](../../src/mock/state.rs) | 已有不進狀態文件的執行期欄位，串流位址的主機與埠可以放在那裡。 |

## 設計

### 不靠編碼器的 H.264

H.264 Baseline 有三種寫法不需要轉換、量化或係數編碼。編碼器只用這三種：

| 區塊 | 用在哪裡 | 成本 |
| --- | --- | --- |
| 略過（`P_Skip`） | 和上一張同位置相同 | 整段連續的略過區塊共用幾個位元 |
| 平坦（Intra 16×16、DC 預測、沒有殘差） | 區塊剛好等於解碼器由左方與上方區塊預測出的值 | 一到兩個位元組 |
| 原樣（`I_PCM`） | 其他情況 | 384 個位元組 |

編碼器照解碼器的規則預測每個區塊，只有預測結果與區塊完全相同時才用「平坦」，所以對
任何畫面都是無失真的。畫面以單色填滿為主，大部分區塊因此是平坦或略過。

串流標頭的選擇：Constrained Baseline、`pic_order_cnt_type` 2（輸出順序等於解碼順序）、
關閉去區塊濾波、VUI 註明不重排畫面。這些讓解碼器不需要緩衝就能輸出，解出的像素也與
原圖相同。

### 測試畫面

依 profile 所綁定編碼設定的解析度畫出：

- 底色與色條，色條邊界盡量對齊 16 像素。
- 文字：攝影機名稱、profile 名稱與 token、解析度與幀率、UTC 時鐘、畫格計數。
- 一個每張移動一格的標記，用來看畫面是否流暢或凍結。
- 編碼設成 H.265 或 JPEG 的 profile，畫面上會註明「以 H.264 送出」。

### 與 ONVIF 設定的關係

- 解析度、幀率上限、GOP 長度跟著編碼設定走。播放中用 ONVIF 修改，串流會換成新的
  標頭並送出關鍵畫面。
- 位元率與畫質設定不影響內建畫面，它的資料量只由畫面內容決定。
- **內建畫面只能是 H.264。** 編碼設成 H.265 或 JPEG 時，ONVIF 的設定照樣保存並回報，
  實際送出的是 H.264，以 SDP 為準。原因見[已決定的事](#已決定的事)的 D2。
- 使用影片檔時，串流的編碼與解析度來自檔案，不隨 ONVIF 設定改變。

### RTSP 伺服器

每台模擬攝影機在 HTTP 之外多聽一個 TCP 埠，綁在同一個位址上。

- 位址：`rtsp://<主機>:<埠>/mock/stream/<ProfileToken>`。
- 方法：`OPTIONS`、`DESCRIBE`、`SETUP`、`PLAY`、`TEARDOWN`、`GET_PARAMETER`、`SET_PARAMETER`。
- 傳輸：V2 先做 TCP interleaved，UDP 回 461；V3 補 UDP。
- 每個播放連線各自產生畫面，加入時立刻得到一張關鍵畫面。
- 埠預設由作業系統指派，可以指定。位址由 `GetStreamUri` 回報。

### `GetStreamUri`

Media1 與 Media2 都改為讀 `ProfileToken`：

- 不存在的 profile 回 `ter:NoProfile`。
- 沒有綁定影像編碼設定的 profile 回 `ter:IncompleteConfiguration`。
- 其餘回該 profile 自己的位址。

沒有伺服器的 `MockTransport` 仍回 `rtsp://127.0.0.1:554/mock/stream/<ProfileToken>`，
那裡沒有東西可連，和它的快照位址一樣。

### 設定方式

| 位置 | 內容 | 階段 |
| --- | --- | --- |
| `MockServerBuilder::rtsp_port` | 指定 RTSP 埠 | V2 |
| `MockServer::rtsp_port` | 讀回實際使用的埠 | V2 |
| `MockServerBuilder` 的影片檔設定 | 依 video source 或 profile 指定檔案 | V4 |
| fleet 設定檔與 `oxvif serve --mock` | 每台裝置的 `rtsp_port` 與影片檔 | V5 |
| 設定頁面 | 顯示每個 profile 的串流位址，不能修改影片來源 | V5 |

### 安全

- 影片檔路徑只能由啟動模擬攝影機的人指定。設定頁面沒有登入，若能從頁面改路徑，連得到
  頁面的人就能讓模擬攝影機讀取本機檔案。
- 狀態文件可以被改成任意數字，所以解析度超出 H.264 Level 5.2 的畫面大小、或為零時，
  `DESCRIBE` 回 404，不配置記憶體。
- 連線數、請求標頭與本文大小都有上限。
- RTSP 和 HTTP 綁在同一個位址，預設只有本機連得到。

## 階段

### V0 試做（已完成）

- [x] 只用略過與原樣區塊的串流，160×90、12 張。
- [x] 加上平坦區塊，176×100、10 張，包含由雜訊鄰居預測出的區塊。
- [x] 兩份都用 VLC 3.0.21 解碼成原始畫面，硬體（D3D11VA）與軟體各一次，每一張都與原圖
      逐點相同。
- [x] 資料量：176×100 的關鍵畫面約 10 KB，其中 25 個原樣區塊佔絕大部分；一般畫面 1 至 2 KB。

沒有驗到的：VLC 的原始輸出在同一個檔案的第二個關鍵畫面之後丟掉畫面，並記錄時間戳
倒退。第二個關鍵畫面之後的內容是另存成一份串流驗證的。

### V1 測試畫面與 H.264 產生器

- [ ] `src/mock/video/h264.rs`：位元寫入、SPS、PPS、slice，三種區塊。
- [ ] `src/mock/video/picture.rs`：測試畫面。
- [ ] 測試：用測試專用的解碼器把產生的串流還原，逐點比對原圖；用獨立的 H.264 標頭
      剖析器核對 SPS、PPS 與 slice 標頭。

### V2 RTSP 伺服器與 `GetStreamUri`

- [ ] `src/mock/video/rtp.rs`：H.264 的 RTP 封包（單一 NAL 與 FU-A）。
- [ ] `src/mock/video/rtsp.rs`：伺服器與工作階段。
- [ ] `MockServer` 啟動與關閉 RTSP，`rtsp_port` 的設定與讀回。
- [ ] `GetStreamUri` 依 profile 回答，更新 `tests/mock_token_discrimination.rs`。
- [ ] 測試：以原始 TCP 走完整個流程並重組畫面；兩個解析度不同的 profile 得到不同的
      SPS；播放中修改解析度；未知 profile；UDP 回 461；函式庫自己的串流探測。
- [ ] 用 VLC 從 RTSP 位址解碼並比對。

### V3 UDP、RTCP 與驗證

- [ ] UDP 傳輸與 RTCP Sender Report。
- [ ] 工作階段逾時。
- [ ] `enforce_auth` 開啟時，RTSP 要求 Digest 驗證。

### V4 影片檔

- [ ] 解析 MP4 與 MOV 的 H.264、H.265 軌。
- [ ] H.265 的 RTP 封包。
- [ ] 循環播放，時間戳連續。
- [ ] `MockServerBuilder` 的設定。

### V5 CLI、設定頁面、文件與實測

- [ ] fleet 設定檔的 `rtsp_port` 與影片檔。
- [ ] 設定頁面顯示串流位址。
- [ ] `docs/mock-server.md`、`docs/mock-fleet.md` 與中文版，`CHANGELOG.md`，`src/lib.rs`。
- [ ] 用 VLC 與 OxDM 實測；記錄試過哪些用戶端。

## 已決定的事

| | 決定 | 理由 |
| --- | --- | --- |
| D1 | 不轉碼 | 轉碼需要隨附或呼叫外部編碼器。手機與 NVR 匯出的檔案多半已是 H.264 或 H.265 的 MP4。 |
| D2 | 內建畫面一律 H.264，ONVIF 的編碼設定不因此改變 | H.265 的所有 slice 資料都要算術編碼，沒有對應的免編碼寫法。若改成只回報 H.264，預設裝置的 H.265 選項與既有的 `Set → Get` 往返都要改掉。SDP 與畫面上的文字會說明實際送出的編碼。 |
| D3 | 影像屬於 `mock-server` feature，不另開 feature | 沒有影像的模擬攝影機只是較少的功能，不值得多一種組合。新增的相依只有已在使用的 `rtsp-types`。 |
| D4 | 影片檔路徑不能從設定頁面修改 | 見[安全](#安全)。 |
| D5 | 每個播放連線各自產生畫面 | 加入時不必等下一張關鍵畫面，也不需要在連線之間同步狀態。 |
| D6 | 快照與 OSD 不動 | 與本計畫的目標無關。 |

## 風險

- **只用一種播放器驗過。** 其他 VMS 的 RTSP 用戶端可能有不同的要求，V5 逐一記錄。
- **原樣區塊多的畫面很大。** 內建畫面以單色為主，但 2592×1944 的文字區仍會有數百個
  原樣區塊。走 UDP 時可能掉封包，V3 實測後決定是否限制。
- **測試用的解碼器和編碼器是同一個人寫的。** 它能抓到記帳錯誤，抓不到兩邊對規格的相同
  誤解。對規格的核對靠外部解碼器（VLC）與獨立的標頭剖析器。
- **影片檔的變化很多。** 分段 MP4、含 B 畫面的檔案、每個樣本多個 slice，V4 逐項決定
  支援或回報清楚的錯誤。
