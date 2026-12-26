# 一般模式網頁操作 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 新安裝的伺服器可從區網開 `https://伺服器IP`，登入後在網頁上修復服務、跑認證測試、安裝測試工具、回到上一版。

**Architecture:** 低權限的 `rsk-server` 自行驗證密碼，經 Unix socket 把固定的操作名稱交給 root 的 `rsk-admin`（`rsk-helper admin-serve`），由它執行現有的 `manage.sh`。模式（一般／開發者）決定 nginx 設定與管理服務是否啟用；版本、模式、設定一起切換與退回。

**Tech Stack:** Rust（axum、bcrypt、libc）、Bash（`scripts/lib/`）、原生 JavaScript（`webui/`）、nginx、systemd。

**Spec:** [2026-12-26-general-mode-web-operations-design.md](../specs/2026-12-26-general-mode-web-operations-design.md)

## Global Constraints

- 只支援 Ubuntu 24.04 x86_64；產品執行環境不使用 Node.js 或 Python。
- 只有一套 WebUI（`webui/`）；操作清單、權限、驗證由 Rust 定義。
- 網頁操作只有 `repair`、`test`、`lab-setup`、`rollback`，不接受任何參數。
- RADIUS 維持只聽本機。
- 連續 5 次登入失敗鎖 15 分鐘；操作超過 1800 秒標示逾時、**不中止**。
- 沒有 `mode` 檔的現有安裝維持開發者模式。
- 不顯示、不記錄任何密碼；初始密碼只在首次安裝、輸出為終端機時顯示一次。
- TDD：每個行為先寫失敗的測試。新模組、新 `scripts/lib/` 檔案都要有測試（`tests/test_runner.js` 會擋）；新 lib 檔案加入 `crates/rsk-deploy/src/manifest.rs` 的 `REQUIRED`。
- 相依套件變動後更新 `Cargo.lock` 並提交。

## Review Focus

1. 部署或回版在任一步失敗 → 不得出現「對外監聽且不需密碼」（Task 7）。
2. 現有安裝直接重新部署 → 仍只聽本機（Task 6）。
3. 使用者換上的憑證 → 內容不被改寫（Task 6）。
4. 網頁觸發 `repair`／`rollback` 重啟網頁服務 → 工作繼續，重連後看得到結果（Task 3、5）。
5. 別的網站讓已登入的瀏覽器送出操作 → 拒絕（Task 4）。

已知不處理：伺服器本機的其他使用者可偽造 `X-Real-IP` 略過鎖定（初始密碼為 160 位元隨機值）。

---

### Task 1: 模式、網頁操作清單、管理訊息

**Files:** Create `crates/rsk-core/src/mode.rs`, `crates/rsk-core/src/admin.rs`; Modify `operation.rs`, `lib.rs`

**Interfaces — Produces:**
- `pub enum Mode { General, Developer }`，`Mode::parse(&str) -> Result<Mode>`，`as_str()`（`"general"`／`"developer"`），`Mode::read(path: &Path) -> Mode`（檔案不存在或內容不認得 → `Developer`）
- `Operation::web_maintenance(self) -> bool`
- `pub enum AdminRequest { Start { action: String, from: String }, Status }`
- `pub struct Job { state: JobState, action: Option<String>, exit_code: Option<i32>, output: String }`；`JobState { Idle, Running, Overdue, Done, Failed }`；JSON 欄位與狀態值皆小寫

- [ ] 測試：`only_maintenance_operations_are_offered_on_the_web`（清單恰為 `lab-setup, test, rollback, repair`，依 `ALL` 順序）；`an_unreadable_or_unknown_mode_is_developer`；`requests_and_jobs_round_trip_as_lowercase_json`
- [ ] 執行 `node tests/run.js rsk-core`，看到失敗 → 實作 → 通過 → commit

### Task 2: 密碼驗證與鎖定

**Files:** Create `apps/rsk-server/src/auth.rs`; Modify `Cargo.toml`, `apps/rsk-server/Cargo.toml`（`bcrypt`、`base64`）

**Interfaces — Produces:**
- `pub struct Guard`，`Guard::new(htpasswd: PathBuf, now: fn() -> Instant)`
- `Guard::check(&self, authorization: Option<&str>, from: &str) -> Verdict`；`Verdict { Ok, Denied, Locked }`

- [ ] 測試（密碼檔用測試內以 `bcrypt` 產生的 `$2y$` 雜湊）：正確帳密 `Ok`；錯誤密碼、其他帳號、缺標頭、壞 base64、密碼檔缺失皆 `Denied`；缺標頭**不計次**；第 5 次錯誤後同一來源即使密碼正確也 `Locked`，另一來源不受影響；15 分鐘後解鎖；密碼檔改動後舊密碼 `Denied`
- [ ] `node tests/run.js rsk-server::auth` 失敗 → 實作（成功結果可快取，快取鍵含密碼檔修改時間）→ 通過 → commit

### Task 3: 管理服務

**Files:** Create `apps/rsk-helper/src/admin.rs`; Modify `apps/rsk-helper/src/main.rs`, `Cargo.toml`（`libc`）

**Interfaces — Consumes:** Task 1。**Produces:**
- `pub struct Agent`，`Agent::new(run: fn(&str) -> (i32, String), now: fn() -> Instant, audit: PathBuf)`
- `Agent::handle(&self, request: AdminRequest) -> Job`
- `serve(socket: &Path, allowed_uid: u32) -> Result<()>`；子指令 `admin-serve`（無參數）
- 正式的 `run`：`bash /opt/radiusserverkit/current/scripts/manage.sh <action>`，環境變數 `RSK_FROM_WEB=1`

- [ ] 測試：清單外的名稱（含 `uninstall`、`repair; id`）回 `Failed` 且 `run` 未被呼叫；執行中再 `Start` 回目前工作、不另啟動；超過 1800 秒 `Status` 為 `Overdue` 且仍拒絕新工作，結束後為 `Done`／`Failed`；`run` panic 後可再啟動；稽核檔每次操作一行含時間、來源、操作、結果，來源中的換行被去除
- [ ] Unix 測試：以暫存 socket 走一次請求與回覆；`allowed_uid` 不符時連線被關閉且 `run` 未被呼叫
- [ ] `node tests/run.js rsk-helper` 失敗 → 實作 → VM 上 `cargo test -p rsk-helper` 通過 → commit

### Task 4: 網頁 API

**Files:** Create `apps/rsk-server/src/ops.rs`; Modify `apps/rsk-server/src/main.rs`, `crates/rsk-core/src/ui.rs`

**Interfaces — Consumes:** Task 1–3。**Produces:**
- `fn router(mode: Mode, guard: Guard, admin: fn(AdminRequest) -> Result<Job>) -> Router`
- `POST /api/job`，內容 `{"action": "...", "confirm": true}`；`GET /api/job` 回 `Job`
- `server_mode(path: &Path) -> Mode`：檔案不存在或內容是 `developer` → `Developer`；**讀不到或內容不認得 → `General`（要求密碼）**。`rsk-server` 不用 `Mode::read`
- `rsk_core::ui::server(mode: Mode) -> String`：設定 JSON 的 `operations` 在一般模式為 `[{"action":…}]`，開發者模式為 `[]`

- [ ] 測試：`server_mode` 四種情況（不存在、`developer`、亂碼、無讀取權限）；一般模式下所有路徑未登入皆 401、鎖定回 429；`POST` 缺 `X-RSK-Request` 或 `Origin` 與 `Host` 不符回 403；`confirm:false` 回 400；清單外操作回 400 且未呼叫 `admin`；管理服務連不上回 503；開發者模式沒有 `/api/job`、讀取不需 `rsk-server` 驗證（維持現況）
- [ ] `node tests/run.js rsk-server rsk-core::ui` 失敗 → 實作 → 通過 → commit

### Task 5: 網頁畫面

**Files:** Modify `webui/js/policy.js`, `webui/js/server.js`, `webui/index.html`, `webui/styles.css`; Test `tests/webui/`, `tests/test_ui_dom.js`, `tests/test_ui_browser.js`, `tests/support/ui_fixtures.js`

**Interfaces — Produces:** `maintenanceState({action, job, confirmed, connected, tools}) -> {startDisabled, hint}`

- [ ] the page stops polling after 401 or 429 (a stale password would use up the five tries)
- [ ] 測試：未勾確認、工作 `running`／`overdue`、斷線時按鈕停用；缺工具時 `test` 停用且提示先安裝；`rollback` 需第二次確認，取消則不送出；送出後確認框清除；請求帶 `X-RSK-Request`；輪詢失敗顯示「重新連線中」，恢復後顯示結果；`operations` 為空時沒有維護區塊
- [ ] `node tests/run.js webui` 失敗 → 實作 → 通過（有 Chromium 時加 `--browser`）→ commit

### Task 6: 模式與憑證

**Files:** Create `scripts/lib/mode.sh`, `scripts/lib/cert.sh`, `tests/shell/mode.test.sh`, `tests/shell/cert.test.sh`; Modify `scripts/install.sh`, `scripts/lib/config.sh`, `manifest.rs`

**Interfaces — Produces:**
- `resolve_mode <requested>`：印出 `general`／`developer`。順序：`requested` → `$CONF/mode` → 有 `$CONF/managed` 則 `developer` → `general`。**必須在 `init_config` 之前呼叫**
- `ensure_web_cert <mode> <host>`：位址 = 本機非 loopback IPv4 + `<host>` + 現有的 `localhost`、`127.0.0.1`
- `install.sh <release> [mode] [host]`
- `write_mode <mode>`：寫 `$CONF/mode` 並 `chmod 644`（`install.sh` 的 `umask 027` 會讓 `rskweb` 讀不到）

- [ ] switching to general mode with a non-bcrypt password file prints a WARNING saying how to reset it with htpasswd -B
- [ ] 測試：`umask 027` 下 `write_mode` 的檔案仍是 644；`resolve_mode` 四種來源；現有安裝無 `mode` 檔 → `developer`；無法辨識的值被拒絕。憑證：沒有 → 產生；本產品的（subject 與 issuer 皆 `CN=radiusserverkit`）缺位址且一般模式 → 重產；齊全 → 不動；他人的憑證 → 位元組完全不變並印出 `WARNING:`
- [ ] `bash tests/shell/run.sh mode cert` 失敗 → 實作 → 通過 → commit

### Task 7: 各模式的設定與失敗退回

**Files:** Create `scripts/lib/webstate.sh`, `tests/shell/webstate.test.sh`; Modify `units.sh`, `activate.sh`, `release.sh`, `health.sh`, `scripts/manage.sh`, `scripts/install.sh`, `manifest.rs`, 對應測試

**Interfaces — Consumes:** Task 6。**Produces:**
- `write_units <mode>`：`developer` 的輸出與現況逐位元組相同；`general` 為 `listen 443 ssl`、只 `allow` `127.0.0.1`、`10/8`、`172.16/12`、`192.168/16` 並 `deny all`、不含 `auth_basic`、傳 `Host` 與 `X-Real-IP`，密碼檔改為 `root:rskweb`，並寫入 `rsk-admin.service`（`User=root`、`RuntimeDirectory=radiusserverkit`、`KillMode=process`）
- `save_web_state` / `restore_web_state`：nginx 設定、服務單元、`mode`、密碼檔擁有者；還原失敗時 `systemctl stop rsk-nginx` 並回傳非零
- `web_capable <release>`：該版本含 `scripts/lib/mode.sh`
- `rsk-admin` 只在部署時啟動或重啟，不列入 `repair`／`rollback` 重啟的 `UNITS`

審查 Task 4 後補充：
- nginx 用 `proxy_set_header Host $http_host`（預設值會讓每個操作 403，`$host` 會丟掉 port，通道的 8443 就不能用），並覆寫 `X-Real-IP`。
- `web.htpasswd` 現為 `root:www-data 640`，切到一般模式時要改成 `rskweb` 讀得到。
- 伺服器只在啟動時讀模式：切到一般模式時，`rsk-web` 重啟完成後 nginx 才能拿掉 `auth_basic`。

審查 Task 6 後補充：
- 切換模式的退回要涵蓋 `install.sh` 寫下 `mode` 之後的每一步（套件、設定、`freeradius -XC`、啟用），任何失敗都回到原本的模式。
- 已安裝（有 `managed`）且目前版本沒有 `scripts/lib/mode.sh` 時，沒有指定旗標就解析為 `developer`，避免舊版完成的安裝之後升級時自己對外開放。
- `keep_key` 只在私鑰與目前憑證不相符時另存，避免每次換位址都多一份舊私鑰與警告。

- [ ] 測試：兩種模式的 nginx 與單元內容；部署在啟用各步（啟動失敗、RADIUS 外露、信號中斷）失敗後，設定與模式回到原狀；首次安裝失敗時 nginx 停止；還原失敗時 nginx 停止；`rollback` 到不支援的版本：`RSK_FROM_WEB=1` → 拒絕且未切換，命令列 → 先寫開發者設定再切換；`status` 在一般模式列出 `rsk-admin`、憑證缺目前 IP 時 `WARNING:`；`uninstall` 移除 `rsk-admin`
- [ ] `bash tests/shell/run.sh` 失敗 → 實作 → 全部通過 → commit

### Task 8: 控制端指定模式

**Files:** Modify `apps/radiusctl/src/main.rs`, `provision.rs`, `local.rs`, `crates/rsk-deploy/src/lib.rs`

**Interfaces — Produces:** `--general`、`--developer`（互斥，只接受 `provision`、`deploy`、`update`）；`run_operation(target, op, project, confirm, auth, mode: Option<Mode>)`；部署指令 `bash <stage>/scripts/install.sh <stage> <mode 或空字串> <target.host>`

- [ ] 測試：`FakeRemote` 看到的安裝指令含模式與主機；兩旗標並用、用在 `status` 被拒絕；`provision` 只有 `deploy` 步驟帶到模式；本地網頁部署傳 `None`
- [ ] `node tests/run.js radiusctl rsk-deploy` 失敗 → 實作 → 通過 → commit

### Task 9: 安裝完成提示

**Files:** Create `crates/rsk-deploy/src/welcome.rs`; Modify `apps/radiusctl/src/main.rs`, `provision.rs`

**Interfaces — Produces:**
- `is_first_install(remote: &dyn Remote) -> Result<bool>`（部署前檢查 `/etc/radiusserverkit/managed`）
- `welcome(remote, auth, host, first: bool, terminal: bool) -> Result<Vec<String>>`

- [ ] 測試：開發者模式 → 空；一般模式 → 含 `https://<host>`；首次且終端機 → 讀密碼一次並顯示；非首次或非終端機 → 未執行任何 sudo，只顯示查詢方式；讀取失敗只給查詢方式、部署仍算成功；本地網頁不呼叫 `welcome`
- [ ] 失敗 → 實作 → 通過 → commit

### Task 10: 文件與 VM 驗收

**Files:** Modify `docs/QUICK_START.md`, `README.md`, `docs/VALIDATION.md`, `docs/playbook/`

- [ ] `node tests/run.js`、VM 上 `cargo test --locked --workspace` 與 `bash tests/shell/run.sh`、`build_release.bat --all`
- [ ] 現有安裝重新部署：對外仍只有 SSH
- [ ] `deploy --general`：從 Windows 瀏覽器開 `https://伺服器IP` 完成四個操作；`ss` 只多出 443
- [ ] 安全實測：未登入 401；5 次錯誤後 429；跨來源 `POST` 403；非 `rskweb` 帳號連 socket 被拒
- [ ] 回版到舊版後仍需密碼且只聽本機
- [ ] 還原快照跑一次 `provision`（需要使用者還原一次），確認網址與密碼顯示
- [ ] QUICK_START 改為一般模式在前、開發者模式在後；結果與限制寫入 VALIDATION；commit
