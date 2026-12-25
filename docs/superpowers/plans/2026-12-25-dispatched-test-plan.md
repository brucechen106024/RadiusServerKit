# 派工測試計畫（待審核）

主要負責：Claude（本工作階段）。審核：owner。執行：透過 bridge 派出的 Claude 與 Codex。
**狀態：owner 已核可，改用 `codex exec`、`claude -p` 直接派工；四項已完成。**

## 目標
由沒有本工作階段脈絡的 agent，獨立確認重整後的程式與測試：每個區塊能單獨測試、測試抓得到錯、行為沒有改變。

## 派工前要先決定的事：怎麼取得「乾淨」的 agent
`bridge ask` 目前沒有乾淨選項：一律注入 bridge 知識，執行者也帶著使用者設定（包含 codebase-memory）。

| 做法 | 透過 bridge | 乾淨 | 代價 |
|---|---|---|---|
| A. AIEngineeringBridge 先加 `bridge ask --clean` | 是 | 是 | 要等那個專案完成（建議） |
| B. 直接用 `codex exec`、`claude -p` 加停用設定 | 否 | 是 | 沒有執行紀錄、額度控管、祕密遮蔽、遞迴防護 |
| C. 現在就用 `bridge ask` | 是 | 否 | 無法排除 codebase-memory 的影響 |

本專案沒有建 codebase-memory 索引；它是否造成問題，已交給 AIEngineeringBridge 查。

## 任務
每項一次派工，唯讀（advisor 模式），不改檔、不連 VM、不取得任何密碼或金鑰。

| # | 執行者 | 範圍 | 要回答的問題 |
|---|---|---|---|
| T1 | Codex | `crates/`、`apps/` 的單元測試 | 哪個測試在程式改壞時仍會通過？哪個判斷沒被測到？ |
| T2 | Claude | `scripts/` 與 `147c1d2^` 的原版 | 執行順序、結束碼、權限、失敗時的回復有沒有改變？ |
| T3 | Codex | `webui/js/` 與 `147c1d2^:webui/app.js` | 行為有沒有改變？權限與驗證是否仍只在 Rust？ |
| T4 | Claude | `tests/` | 是否都由 `tests/run.js` 進入？有無重複的測試支援、看不出用途的命名？ |

每項回報格式：問題、檔案與行號、重現方式、嚴重度。沒有問題也要列出檢查過的檔案。

## 驗收
1. 我逐項核對回報；能重現的才算問題。
2. 要修的列給 owner，核可後先寫失敗的測試再修。
3. 修完由另一個執行者複查（Codex 與 Claude 互換）。
4. 有改到產品程式就重新建置、部署到測試 VM 驗證。

預計 4 次派工，有修正時最多再 4 次複查。剩餘付費額度查不到。

## 結果（2026-12-25，審查對象 `40fd2e7`）
T1、T3 由 Codex，T2、T4 由 Claude；停用使用者設定、hooks、plugins、MCP，在不含 `config/targets.json` 的副本唯讀執行。

### 已重現
| 來源 | 問題 |
|---|---|
| T1 | 17 種改壞方式 Rust 測試仍全部通過：來源樹比對、建置輸入清單、產物與 lock 比對、發佈複製驗雜湊、CSR 角色檢查、SSH known_hosts 隔離、非 22 埠主機金鑰、WebUI 的 Host／Origin／目標快照檢查、指紋長度、報告彙總、build／deploy 目標對調、逾時子程序終止、manifest 發佈順序、反斜線路徑、unknown CA 判定 |
| T2 | `repair` 在停用 RADIUS 失敗時仍回報「已停用」（拆分引入） |
| T4 | 非同步 WebUI 測試卡住時仍回傳 0；`expect_status` 讓受測函式的 `set -e` 失效；基準測試在 `lab-wireless` 分支被移除後仍通過 |
| T3 | 內容為 `null` 的報告檔會讓伺服器頁面清空（拆分前就有） |

### 由程式碼確認，未另外重現
- 拆分引入：安裝失敗時不再印出違規的監聽位址；`policy-rc.d` 路徑可被環境變數覆蓋。
- 缺少 `lab.sh` 等管理區塊的發佈仍可安裝；`rsk-ssh::openssh` 在 Linux 執行 0 個測試卻通過；指定的區塊全部 NOT_RUN 時結束碼為 0。

### 未核對
T1 的「完全沒有單元測試的判斷」清單，以及各項低嚴重度的重複與命名建議。
