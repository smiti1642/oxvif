# oxvif CLI 使用指南（繁體中文）

[English](oxvif-cli.md) | **繁體中文**

## 快速索引

| 章節 | 內容 |
| --- | --- |
| [人類使用者快捷操作](#人類使用者快捷操作) | 最短的互動式設定與日常操作。 |
| [安裝](#安裝) | crates.io、source 與原生 package 安裝指引。 |
| [最短上手流程](#最短上手流程) | 依位址直接查詢，或設定裝置供日後使用。 |
| [Retry 與診斷輸出](#retry-與診斷輸出) | Timeout、重試、TLS 與安全 log。 |
| [給 Agent 的入口](#給-agent-的入口) | 內建指南、descriptor 與自動化規則。 |
| [探索內網裝置](#探索內網裝置) | Interface、snapshot、filter 與 enrichment。 |
| [批次匯入](#從-snapshot-批次匯入) | 可審查的 plan/apply 與 fingerprint。 |
| [Group 與 View](#用-group-與-view-管理大量攝影機) | 靜態與動態 fleet 選擇。 |
| [唯讀診斷](#唯讀診斷) | Device、Media、PTZ 與 health。 |
| [維運工作流程](#維運工作流程) | 快照下載、分層診斷與設定比較。 |
| [可分享的診斷報告](#可分享的診斷報告) | 診斷與設定驗證的單一 JSON 報告，省略帳密與位址。 |
| [事件監看](#事件監看) | 單機限時監看、終端摘要與逐筆 JSONL。 |
| [Fleet 診斷](#fleet-診斷) | 有界並行、排序與彙總結果。 |
| [輸出與 exit code](#輸出格式與-exit-code) | JSON/JSONL contract 與程序狀態。 |
| [環境變數](#常用環境變數) | Credential 與設定路徑輸入。 |

## 人類使用者快捷操作

第一次設定攝影機時，可以用一個指令完成安全密碼輸入、連線驗證、原生 credential storage
與 current-device 選擇：

```sh
oxvif setup 192.168.1.100 --name "Front Door"
```

CLI 會建議不可變 ID `front-door`，再透過 terminal prompt 讀取 ONVIF username 與不回顯的
密碼；秘密不會出現在 command argument、registry 或 log。設定完成後，日常操作可以直接使用：

```sh
oxvif info
oxvif test
oxvif health
oxvif profiles
oxvif stream
oxvif snapshot
oxvif list
```

`oxvif list` 只讀取本機 registry，列出目前選取狀態、不可變 ID、顯示名稱、位址，以及快取的
manufacturer／model、firmware 與 serial number；它不會逐台連線攝影機。缺少的 identity
顯示為 `-`，可用 `oxvif device refresh <ID>` 從可連線攝影機更新快取。`oxvif devices` 保持
相容；Agent 與 automation 使用 `oxvif device list --output json --non-interactive` 取得相同的
完整 structured records。

不切換 current device 時，可傳入精確的 canonical ID 或 `group/local-alias`：

```sh
oxvif info front-door
oxvif profiles taipei-f1/cam-023
oxvif health --group taipei-f1 --jobs 16
```

`stream` 與 `snapshot` 只有一個 profile 時會自動選擇；有多個 profile 時，人類終端會顯示
選單，`--non-interactive` 則會要求明確傳入 `--profile`。Agent 仍應使用完整 canonical
command、明確 selector、structured output 與 `--non-interactive`。

直接執行 `oxvif discover` 是安全的一次性掃描；人類終端會開啟可分頁、搜尋並加入裝置的
互動介面，但不會自動註冊任何裝置。直接執行 `oxvif setup` 也會先進入同一個探索介面。
其他程式可以透過 `oxvif serve` 以 HTTP/JSON 讀取已登錄、由啟動程式傳入或模擬的攝影機，見
[HTTP 服務指南](http-service_zh.md)。

Shell completion 可用下列指令產生：

```sh
oxvif completion bash
oxvif completion zsh
oxvif completion fish
oxvif completion powershell
```

`oxvif-cli` 是 [`oxvif`](../README.md) ONVIF client library 的命令列操作介面；
套件名稱是 `oxvif-cli`，安裝後的執行檔名稱則是 `oxvif`。它同時服務兩類使用者：

- 人類使用者可以用名稱、Group、View 與表格輸出管理大量攝影機。
- Agent 與自動化程式可以使用可描述的命令、JSON/JSONL、明確的 selector 與穩定的 exit code。

0.17 的 ONVIF 操作面是唯讀診斷：可以探索、讀取裝置資訊、Media URI、PTZ 狀態與健康狀態，
但不會修改攝影機設定。新增裝置、Group、View 或 discovery snapshot 只會修改本機 registry。

## 安裝

從 crates.io 安裝最新版：

```sh
cargo install oxvif-cli --locked
oxvif --version
```

要試用 `master` 上尚未發布的變更，可安裝目前的 workspace 版本：

```sh
cargo install --path crates/oxvif-cli --locked
oxvif --version
oxvif --help
```

APT 與 Homebrew package 只透過專案
[`README`](../README.md#command-line-interface) 明確列出、且已完成獨立安裝／移除驗證的
channel 發布。原生 channel 尚未列出時，請使用 crates.io 或對應 GitHub Release 所附且可
核對 checksum 的 portable artifact。 [0.19.0 平台驗證摘要](releases/0.19.0_zh.md#相依套件與驗收)

套件與執行檔名稱不同是刻意的：Cargo 使用 `oxvif-cli` 避免和 library crate `oxvif` 衝突，
使用者則只需要記住 `oxvif <command>`。

## 最短上手流程

只需查詢一次時，可以直接指定 IP、主機名稱或 ONVIF 裝置服務 URL：

```sh
oxvif inspect 192.168.1.100 --username admin
```

互動式終端會提示輸入密碼，輸入時不會顯示。未提供帳密時會嘗試匿名存取。
預設顯示裝置資訊，也可以用 `--read profiles`、`--read capabilities` 或
`--read services` 查媒體設定檔、裝置能力或服務。這個指令不讀取本機裝置清冊，
也不會使用憑證庫。

若要一行查完，可執行 `oxvif inspect 192.168.1.100 --username admin --password EXAMPLE`。
密碼若以連字號開頭，請用 `--password=VALUE`。直接輸入的密碼可能出現在
Shell 歷史紀錄和程序參數中。

要查即時串流的 RTSP 網址，請指定 `--read profiles` 回傳的 Profile Token：

```sh
oxvif inspect 192.168.1.100 --username admin --password EXAMPLE --read stream-uri --profile PROFILE_TOKEN
```

自動化時，可將密碼透過管線送進 `oxvif inspect 192.168.1.100 --read profiles
--username admin --password-stdin --output json --non-interactive`，
也可透過 `OXVIF_USERNAME` 與 `OXVIF_PASSWORD` 傳入帳密。

若要保留裝置供日後操作，可執行：

```sh
oxvif setup 192.168.1.100
```

若未指定 `--id`，CLI 會依 display name 或 target 建議固定 ID。完全不知道 IP 時可直接執行
`oxvif setup`，從探索介面選取裝置。Agent 與 unattended script 必須明確提供 target、ID、
structured output 與 `--non-interactive`：

```sh
oxvif setup 192.168.1.100 --id front-door --username admin --password-stdin --output json --non-interactive
```

先用固定 ID 儲存一台攝影機，再把密碼送進作業系統的原生 credential store：

```sh
oxvif device add front-door --target 192.168.1.100 --name "Front Door" --tag entrance
oxvif device credential set front-door --username admin --password-stdin
oxvif --device front-door device test
oxvif --device front-door device info --output json
```

`front-door` 是不可變的 canonical device ID；顯示名稱、IP、tag 與快取的裝置資訊之後仍可更新。
密碼不會寫入 `devices.toml`。原生儲存分別使用 Windows Credential Manager、macOS Keychain，
以及目前 D-Bus session 中的 Linux Secret Service。後端不存在、鎖定或拒絕存取時會回傳
`CREDENTIAL_UNAVAILABLE`，不會降級為明文 credential 檔案。headless Linux 或 container
可由可信任環境注入 `OXVIF_USERNAME`、`OXVIF_PASSWORD` 做不持久化的暫時性操作；`oxvif serve`
則可讀取明確指定的 secret 目錄，見[攝影機憑證](http-service_zh.md#攝影機憑證)。
原生憑證生命週期合約已在 Windows x64、macOS Intel／Apple Silicon，以及 Ubuntu
x86_64／aarch64 CI 通過；Linux CI 也另外驗證缺少 D-Bus session 時會以
`CREDENTIAL_UNAVAILABLE` 安全失敗。
CLI 自己建立或從 credential store 讀出的密碼 buffer 會在 drop 時清零；但環境區塊、作業系統 API、
allocator、crash dump 與底層 protocol library 仍可能保留副本，因此這不是「所有記憶體副本立即消失」
的保證。應把執行中的 process 與 diagnostic dump 視為敏感資料，並使用短生命週期、最小權限帳號。
不要把密碼放在 command argument、URL、版本控制檔案或 log 中。

預設 registry 目錄在 Windows 是 `%APPDATA%\oxvif`，Linux 是
`$XDG_CONFIG_HOME/oxvif`（未設定時為 `$HOME/.config/oxvif`），macOS 是
`$HOME/Library/Application Support/oxvif`。備份或還原前必須先停止所有可能寫入的
oxvif process，完整複製包含 `devices.toml`、`devices.lock` 與 `snapshots/` 的整個目錄，
並保留舊目錄作 rollback。可先用 `oxvif config path` 確認路徑，再用
`oxvif config validate --output json --non-interactive` 解析 registry 與每個 indexed
snapshot。未被索引的 `snapshots/*.json` 只會產生 `ORPHANED_SNAPSHOT_FILE` warning，
不會自動刪除；清理前必須先查核備份與 registry 歷史。

## Retry 與診斷輸出

`--timeout` 也會傳入底層 HTTP deadline，因此設定超過十秒時，內層 deadline
與外層 attempt budget 都會延長。SOAP body 上限為 4 MiB，超量屬於不可重試的
resource refusal；JSON envelope v3 與整次 diagnostic／Health attempt 的 timeout
範圍維持不變。

`--timeout` 是每次網路嘗試的上限。`--retries` 只會以有上限的 backoff
重試暫時性 transport failure；認證拒絕、無效輸入、確定性的 SOAP fault、parse
或 schema failure 不會重試。Discovery 只會重試失敗的已選介面，不會重跑已成功的介面。
Health 僅在所有失敗 check 均為 HTTP 類且觀察到的 transport 失敗全為暫時性時，
重試整份報告。Discovery enrichment 對每筆記錄使用相同的型別化重試政策；
成功但沒有結果的 scan 也不重跑。預設重試次數仍為零。


`--soap-auth` 可選 `combined`（預設）、`digest` 或 `ws-security`。
`--clock-sync auto` 在使用 UsernameToken 憑證時讀取裝置時鐘。`always` 明確
要求讀取，`never` 停用同步。同步調整 client 端的 WS-Security timestamp。

`--media-service media1|media2|auto` 適用於 profiles、URI、diagnose、inventory
和 Health 的媒體讀取。省略時沿用既有 Media1 流程。Auto 優先已宣告的
Media2，只在缺少端點或明確不支援操作時回退至 Media1。

`--rtsp-probe describe` 可在 `diagnose` 中檢查 RTSP 連線、OPTIONS 與 SDP codec。
使用 `--rtsp-probe packet` 會另外觀察首個視訊 RTP 封包與 TEARDOWN。
明確選擇服務時，`media profiles` 的 `result` 包含 `media_service`、
`endpoint_source`、`attempts` 和 `profiles`。URI 結果包含 `media_service`，
Media2 依原生回覆提供 `uri`。JSON／JSONL 沿用 envelope schema v3。

使用 private CA 的 HTTPS 攝影機可重複傳入 `--ca-certificate <FILE>`，每個檔案可為
單張 PEM certificate 或 bundle。CLI 會把它們加入平台 trust roots，並一致套用於
setup/refresh、單機診斷、health、discovery enrichment 與 fleet。格式錯誤、空 bundle
或包含 private key 的檔案會在連線前被拒絕；certificate chain 與 hostname verification
仍維持啟用，CLI 不提供 insecure bypass。`-vv` 只顯示 bundle 數量，不輸出憑證內容。

`-v` 會把 sanitized command、timeout、retry policy 與完成時間寫到 stderr；`-vv`
會再顯示最大 attempt 數與 timeout scope，以及 Session stage、時差、service URL
來源、實際 operation attempts、retry class 與 delay。這些是 SOAP／operation
attempts，不是 Digest HTTP exchange 次數。診斷、整輪 Health、enrichment read
與 maintenance stage 各自保留重試單位；maintenance 改用共用的有界指數退避與
deterministic jitter。詳細日誌於執行完成後按裝置 identity 排序，以匿名序號顯示，
每台最多 128 筆、最多 1,024 台，超量明確列出 omitted count；這些日誌不包含原始
URL、body 或 Fault text。封閉的 v3 metadata schema 維持不變。
JSON/JSONL stdout 不會混入 log、prompt
或 color，也不會輸出 password、authorization、WS-Security material 或 URI userinfo。

## 給 Agent 的入口

Agent 在執行裝置操作前，應先讀取目前安裝版本內建的操作規則與 command schema：

```sh
oxvif agent guide --output json
oxvif describe --output json --non-interactive
oxvif describe media.stream-uri --output json --non-interactive
oxvif describe --grammar --output json --non-interactive
```

`--grammar` 回傳 `data.kind: command_grammar`。應用程式可檢查
`grammar_version`，走訪指令樹以提供補全及說明，並查詢直連與事件停止能力。

0.17 的 structured output schema version 是 3。Agent 應遵守以下原則：

1. 使用明確的 `--device`、`--group`、`--view` 或 command-level `--target`，不要依賴目前選取的裝置。
2. 使用 `--output json` 或 `--output jsonl`，並加上 `--non-interactive`。
3. 先用 `describe <command>` 確認參數、風險與輸出，再產生呼叫。
4. 透過原生 credential store 或受控環境變數提供秘密，絕不將密碼寫進參數或輸出。
5. Fleet exit code `6` 代表部分成功，必須逐筆讀取結果和最後的 summary，而不是把整批視為失敗。

`oxvif help`、`oxvif --help` 與子命令 help 也會提示 Agent 前往 `agent guide`。

## 探索內網裝置

一次性掃描不會寫入 registry；加入 `--save` 才會保存 snapshot：

```sh
oxvif --timeout 3s discover scan
oxvif --timeout 3s discover scan --save factory-scan
oxvif discover snapshots
oxvif discover list factory-scan --filter ip-cidr=192.168.1.0/24
oxvif --timeout 3s discover refresh factory-scan
```

在互動式終端中，`discover` 會開啟分頁裝置瀏覽器；初始每頁 12 筆，之後每次重繪依終端高度調整，不設固定 12 筆上限。
`j`／`k` 或上下方向鍵移動，`h`／`l` 或 Page Up／Page Down 翻頁，`gg`／`G` 跳到第一／最後
一筆，`/` 進入即時搜尋，`c` 清除搜尋，`i` 開啟選取裝置的可捲動詳細資訊頁，Enter 或 `a`
對選取且尚未註冊的裝置執行安全
setup，`q`、Esc 或 Ctrl-C 離開。`r` 切換只看已記錄裝置，`n` 切換只看尚未記錄的裝置
（包含 incomplete），`A` 恢復全部。詳細頁沿用 `j`／`k`、`h`／`l` 與 `gg`／`G` 捲動，
按 `i` 或 Esc 返回清單。
清單與詳細頁另支援 Ctrl+D／Ctrl+U 向下／向上移動半頁（向下取整，至少一筆或
一行）；抵達邊界時停止。即時搜尋模式的 Ctrl+U 仍清除搜尋文字。

0.17另支援 `7j`、`3k` 及 `21G`／`21gg` 等數字操作，並與 manage、Profile 選擇
共用相對行號、未完成序列處理與小型模式／狀態列。完整規則、輸入模式例外及 Windows
貼上限制請見 [Vim 風格導航](cli-maintenance_zh.md#vim-風格導航)。上述新操作及單鍵
`g` 改為 `gg` 的變更不包含在已發布的 0.16.0 套件中。

0.17可用全域選項 `--line-numbers absolute|relative|hybrid|off` 覆寫本次導航行號，
或在導航畫面按 `?` 預覽、套用或儲存預設值；未設定時維持 `hybrid`。不影響一般表格
或 JSON，詳見[行號設定](cli-maintenance_zh.md#行號設定)。

選擇加入裝置後，Device ID、使用者名稱與遮蔽密碼會在同一個 terminal 畫面的內嵌表單輸入。
0.17成功新增後會返回同一清單，可接續新增。驗證錯誤在同畫面呈現；重試保留
ID／帳號，但清除已提交密碼。登錄標記及有效篩選會更新，不重新掃描。
Manage 以 Enter 選取、`a` 新增，且不修改全域目前設備。各設備狀態保存、
已存清單搜尋、錯誤報告及匯出比較銜接，請參閱[引導式工作區](cli-maintenance_zh.md#引導式工作區)。
Tab 或上下方向鍵切換欄位，Enter 前進或送出，Ctrl-U 清除目前欄位，Esc 則不儲存並返回探索清單。

探索清單、設備詳情及新增設備表單使用水平分隔線，區分狀態、內容與操作提示；
分隔線配合終端寬度。

互動掃描進行時，oxvif 會每秒在同一行更新已耗費時間。瀏覽器採用同步 terminal frame 與
逐行覆寫，降低移動及篩選時的畫面閃爍。

JSON、JSONL、redirected output 與 `--non-interactive` 不會啟動互動介面，而是輸出固定排序且
使用 Unicode 顯示寬度對齊的結果。每筆結果明確標示 `SAVED`、`NEW` 或 `INCOMPLETE`，
並在已記錄時顯示 oxvif device ID。已註冊裝置與沒有可用 XAddr 的紀錄不能重複加入。
oxvif 會直接解析 ONVIF scopes 已公開的 manufacturer、hardware/model、firmware 與 serial；
未提供的值顯示為 `Not advertised`。需要經裝置確認的正式 identity 時，再使用下方的
snapshot enrichment。

Agent 會取得相同語意的 structured fields：每筆具有 `registration_status`，已保存裝置另有
`registered_device_id`；`summary` 則包含 total、matched、saved、new 與 incomplete 數量。
`discover scan`、`discover list` 與 `discover refresh` 都接受 `--query <TEXT>`，其大小寫不敏感
的比對邏輯與互動瀏覽器的 `/` 完全相同，涵蓋 endpoint UUID、types、scopes、所有 XAddr、
manufacturer、model、firmware、serial number、registration alias 與已保存 device ID：

```sh
oxvif --timeout 3s discover scan --filter registration=unregistered --output json --non-interactive
oxvif discover list factory-scan --filter registration=saved --query loading-dock --output json --non-interactive
```

Registration filter 接受 `saved`／`registered`、`new`、`unregistered`（new 加 incomplete）及
`incomplete`。Scan／refresh 的 filter 只限制當次回傳結果；搭配 `--save` 或 refresh 時，
snapshot 仍保存完整掃描；`--query` 同樣只限制當次回傳內容，不會裁切保存的 snapshot。
Registration 是查詢當下的 registry 狀態，不適用於 `device import`；
import plan 本身已有 `already_present` disposition。

`--interface` 可以重複使用，值可以是本機網路介面名稱或 IPv4 位址：

```sh
oxvif --timeout 3s discover scan --interface Ethernet --interface 192.168.1.20 --save factory-scan
```

`discover refresh` 會原子替換 snapshot 的紀錄；snapshot 的 `generation` 會遞增，舊的 import
fingerprint 會失效。探索本身不會自動將任何攝影機加入 named-device registry。

若需要依廠牌、型號或序號篩選，可以先用 credential profile enrich snapshot：

```sh
oxvif credential profile set factory-admin --username admin --password-stdin
oxvif discover enrich factory-scan --credential-profile factory-admin --filter ip-cidr=192.168.1.0/24 --jobs 16
```

Discovery filter 支援 `registration`、`endpoint`、`uuid`、`type`、`scope`、`xaddr`、
`ip-cidr`，以及 scopes 公開或 enrich 後的 identity 欄位。Filter 格式是
`field=value`；discovery filter（包含 `device import --filter`）不接受 operator，
重複指定時須全部符合。Operator 僅適用於 View filter。

## 從 snapshot 批次匯入

大量裝置使用 plan/apply 流程。先檢查唯讀 plan，再用完全相同的條件和 fingerprint 套用：

```sh
oxvif device import --from factory-scan --filter manufacturer=GeoVision --group taipei-f1 --credential-profile factory-admin --tag discovered --plan --output json
oxvif device import --from factory-scan --filter manufacturer=GeoVision --group taipei-f1 --credential-profile factory-admin --tag discovered --apply --expect-plan sha256:...
```

請從最新 plan 的 structured output 複製完整 `sha256:...`。Snapshot generation、filter、Group、
tag、credential profile 或 override 改變後，都必須重新 review plan；CLI 會拒絕不相符的 apply。

特殊裝置 ID 或 Group-local alias 可以放在不含秘密的 versioned JSON override 中，並在 plan 和
apply 都傳入同一份檔案：

```json
{
  "version": 1,
  "devices": [
    {
      "endpoint": "urn:uuid:...",
      "id": "loading-bay",
      "alias": "cam-042"
    }
  ]
}
```

```sh
oxvif device import --from factory-scan --overrides overrides.json --plan --output json
```

## 用 Group 與 View 管理大量攝影機

Group 是明確成員清單，適合樓層、廠區或維運責任區。每個成員可以有 Group 內唯一的 alias：

```sh
oxvif group create taipei-f1 --name "Taipei F1"
oxvif group member add taipei-f1 front-door --alias cam-023
oxvif device show taipei-f1/cam-023
```

`taipei-f1/cam-023` 永遠精確解析成一個 canonical device，適合在數百台設備中避免同名歧義。

View 是動態 filter，會依目前 device metadata 即時計算成員：

```sh
oxvif view create outdoor-geovision --filter tag=outdoor --filter manufacturer:contains=GeoVision --match all
oxvif view evaluate outdoor-geovision --explain --output json
```

Device/View filter 欄位包含 `id`、`name`、`target`、`uuid`、`manufacturer`、`model`、
`firmware`、`serial`、`tag` 與 `ip-cidr`。Filter 格式是 `field[:operator]=value`；
operator 包含 `eq`（預設）、`neq`、`contains`、`prefix` 與 `in`。`in` 接受 CIDR，
僅適用於 `target` 與 `ip-cidr`；`ip-cidr` 僅接受 `eq`、`neq` 與 `in`。
`--match all` 是預設值；也可以用
`--match any`。需要知道某台裝置為何被選中時，使用 `view evaluate --explain`。

## 唯讀診斷

對單台已儲存裝置執行診斷：

```sh
oxvif --device front-door device capabilities --output json
oxvif --device front-door device services --output json
oxvif --device front-door media profiles --output json
oxvif --device front-door media stream-uri --profile Profile_1 --output json
oxvif --device front-door media snapshot-uri --profile Profile_1 --output json
oxvif --device front-door ptz status --profile Profile_1 --output json
oxvif --device front-door ptz presets --profile Profile_1 --output json
oxvif --timeout 20s --device front-door health check --output json
oxvif health front-door --details
```

`health check --details`（亦可用 `health front-door --details`）會列出每項檢查，
包含通過、略過、原因／細節與耗時毫秒；單台與 Group／View 均支援。
未指定時，人類輸出保留摘要與問題清單。`-v` 仍是診斷日誌；JSON／JSONL 一律保留
完整 Health 報告，`--details` 不改變結構化欄位或退出碼。

回傳的 stream 與 snapshot URL 會移除 URI userinfo。預設 health check 不會執行 write
round-trip、額外的影像存活抓取或 raw exchange capture。

不先儲存裝置也可以直接使用 endpoint；帳密由安全注入的 `OXVIF_USERNAME` 與
`OXVIF_PASSWORD` 提供：

```sh
oxvif device info --target 192.168.1.100 --output json --non-interactive
oxvif media profiles --target 192.168.1.100 --output json --non-interactive
```

`--device`、`--group` 與 `--view` 是 root selector，已發布版本應放在 command 前；
0.17維運命令也接受後置寫法。`--target` 屬於個別診斷 command，放在 command 後。

## 維運工作流程

快照 HTTP/1.1 標頭相容處理與有界 Digest 認證由 CLI 及 library health probe
共用。認證失敗不降級，非圖片回應仍明確判定失敗；詳見
[快照下載限制](cli-maintenance_zh.md#快照下載)。

0.17 提供 `snapshot --save`／`media snapshot-save`、`diagnose` 及
`config export`／`config diff`，於 0.17 提供。人類與 Agent
共用應用層，所有操作均不修改攝影機設定。範例、下載／認證限制、基準檔格式與
人工驗收請參閱[維運指南](cli-maintenance_zh.md)。
診斷於互動終端提供名稱／token 分頁選單，報告先呈現摘要，以 `-v` 展開階段。
JSON／JSONL 與重新導向呼叫不會要求互動。Agent guide 說明新增的選取
原因與未測試原因，schema v3 維持不變。維運 root selector 及執行選項可放在指令前後。
`oxvif manage` 提供保留設備／profile 的[引導式工作區](cli-maintenance_zh.md#引導式工作區)，
僅限人類終端。Agent 維持使用個別命令，透過結構化輸出取得相同診斷判讀及設備回報的
profile 設定。

`diagnose` 驗證 ONVIF 與快照傳輸，不驗證 RTSP 播放。失敗或不完整的工作流程
可能回傳退出碼 `20`、`ok=false`，並保留 `data.result`，而不含頂層 `error`。
完整的設定比較即使發現差異仍回傳 `0`，應檢查 `matches` 與 `changes`。
檔案工作流程限單台設備。

## 可分享的診斷報告

```sh
oxvif diagnose --device front-door --share > diagnose.json
oxvif config validate --share > config-validation.json
```

`--share` 以非互動模式輸出一份 JSON。診斷限單台攝影機，需明確指定裝置 ID 或 `--target`。
從 `primary_issue` 查看第一個已知失敗與 `next_step`，再從 `checks` 查看其他階段。
`blocked` 表示先決條件未通過，`not_enabled` 表示未啟用該項檢查。
`complete` 代表檢查進度，成功與否另外見 `outcome` 和 `exit_code`。
例如診斷失敗仍可留下完整可讀的 JSON。使用新檔名重新導向，並在分享前確認檔案可解析。

報告僅包含固定分類、檢查數值及建議，省略帳密、裝置位址、檔案路徑和裝置回應原文。
此模式停用額外的詳細日誌，設定檢查的讀取上限為每檔 16 MiB、外部快照合計
64 MiB，以及最多 4,096 筆索引或目錄項目。逾越上限會回報 `scan_limit`。
報告使用 [獨立 JSON Schema](../crates/oxvif-cli/schema/shareable-diagnostic-v1.schema.json)。

## 事件監看

```sh
oxvif --device front-door events watch --duration 30s --topic VideoSource/MotionAlarm
oxvif --device front-door events watch --duration 1m --output jsonl --non-interactive
```

可用已儲存的裝置 ID 或 `--target` 指定一台攝影機。預設監看 30 秒，
最長 60 分鐘，從裝置授予訂閱後開始計時。Ctrl+C 會結束監看並要求清理。
`--topic` 選擇一個確切的 ONVIF Topic 路徑，可加 `tns1:` 前綴。
CLI 會向攝影機要求篩選，並核對收到的事件所屬 namespace 與路徑。

應用程式可用 `--control-stdin` 搭配獨立的 stdin pipe。送出一行
`stop` 或關閉 pipe，會觸發與 Ctrl+C 相同的清理。讓限時監看自然結束時，
請保持 pipe 開啟。依最後摘要與程序結束碼確認結果。

終端約每秒更新一次累計數，最多列出 12 個 Topic 分組。加上 `--quiet`
可省略定期更新。JSON 只輸出最後摘要。JSONL 使用 v3 envelope 依序輸出
`event_notification`、`event_gap` 和最後的 `event_watch_summary`。
通知包含本地序號、裝置 UTC 時間，以及保有順序的 Source、Key 和 Data。
缺口紀錄標示從何處開始無法確認連續性。`device_loss_count: null`
表示裝置端遺失筆數未知。

每次最多拉取 32 筆，本地佇列上限為 128 筆及 1 MiB 的計量通知資料。
輸出跟不上時會暫停拉取，續租繼續進行。每次輸出有 2 秒上限，觀察結束後
最多再用 4 秒送完已接受的事件。輸出管線無法接收摘要時，CLI 會嘗試將結果
寫到 stderr 並以 20 結束。結束碼 6 表示部分交付或訂閱清理未確認。
`complete` 反映本地觀察到的缺口、停止原因及未交付事件，裝置端仍可能有未知遺失。

## Fleet 診斷

`diagnose` 即使全部設備失敗（退出碼 `20`）仍保留逐台報告；既有
診斷的全部失敗 `FLEET_FAILED` 規則不適用於此新指令，詳見
[維運自動化契約](cli-maintenance_zh.md#自動化契約)。

Group 或 View 可以直接成為診斷目標：

```sh
oxvif --group taipei-f1 --jobs 16 health check --output jsonl --non-interactive
oxvif --view outdoor-geovision media profiles --output json --non-interactive
```

Fleet 預設同時執行 16 個工作，`--jobs` 上限是 64，結果固定依 canonical device ID 排序。
JSONL 每台裝置輸出一筆 `fleet_item`，最後再輸出一筆 `fleet_summary`，適合串流處理大量設備。

- Exit `0`：全部成功。
- Exit `6`：部分成功；保留成功結果並檢查失敗項目。
- Exit `20` 且 error code 為 `FLEET_FAILED`：全部失敗。

## 輸出格式與 exit code

0.17 的人類表格、詳細報告及錯誤輸出，會將終端控制字元及雙向文字
格式控制字元轉成可見跳脫表示，例如 `\u{1b}`。逐行 profile 選單也會轉義資料中的
換行與定位字元。報告排版保留換行與定位字元，因此不保證所有資料欄位皆為單行。
JSON／JSONL 保留原始值；自動化應解析結構化輸出，不應將畫面上的跳脫表示
複製成 profile token 或裝置識別碼。

全螢幕選單及文字顯示也會先轉義雙向文字格式控制字元，再量測欄寬、截斷及換行；
選取時仍使用原始資料。

`--output table` 是預設的人類輸出；`json` 適合單一 structured result；`jsonl` 適合 fleet
串流。Structured error 會在 stdout 保持合法 JSON/JSONL，診斷訊息則不應污染資料流。

| Exit code | 意義 |
| ---: | --- |
| `0` | 成功 |
| `2` | 參數錯誤 |
| `3` | command、device 或 resource 不存在 |
| `4` | resource 衝突、已存在或 import plan 不相符 |
| `5` | 缺少 target selector |
| `6` | Fleet 部分成功，或事件監看部分交付／清理未確認 |
| `10` | Config 或 registry 無法使用 |
| `11` | Credential 無法使用 |
| `20` | 裝置連線、探索、Fleet 全部失敗，或0.17維運檢查不完整 |
| `70` | Serialization 或內部錯誤 |

程式應同時檢查 exit code 與 structured error 的 `code`，不要解析人類訊息文字。

## 常用環境變數

| 變數 | 用途 |
| --- | --- |
| `OXVIF_CONFIG_DIR` | 指定 registry 目錄，適合測試、container 與隔離的 Agent session |
| `OXVIF_DEVICE` | 提供預設 device selector；Agent 仍建議顯式傳入 `--device` |
| `OXVIF_USERNAME` | Direct target 或暫時 automation 的使用者名稱 |
| `OXVIF_PASSWORD` | Direct target 或暫時 automation 的密碼；只應由受控環境注入 |

互動式人類工作階段可以用 `oxvif use front-door` 和 `oxvif current`；Agent、CI 與排程工作
應避免 ambient state，明確傳入 selector、output format、timeout 與 non-interactive mode。

## 查詢下一個指令

CLI 本身是與安裝版本同步的權威參考：

```sh
oxvif --help
oxvif device --help
oxvif describe --output json
oxvif describe health.check --output json
oxvif agent guide --output json
```

Package 細節另見 [`crates/oxvif-cli/README.md`](../crates/oxvif-cli/README.md)。
