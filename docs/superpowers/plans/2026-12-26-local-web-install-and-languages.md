# 本地網頁部署與三語介面 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 不開命令列，從本地網頁把 RadiusServerKit 裝到新主機；介面可用 English、繁體中文、简体中文。

**Architecture:** 本地網頁在 `radiusctl` 行程內呼叫現有的 `provision` 流程，流程改以事件回報進度，命令列和網頁各自呈現。首次 SSH 密碼由 `radiusctl` 自己當 OpenSSH 的 askpass 提供。翻譯是 `webui/js/i18n.js` 的一份字典。

**Tech Stack:** Rust（axum、tokio）、原生 JavaScript、Windows OpenSSH。

**Spec:** `docs/superpowers/specs/2026-12-26-local-web-install-and-languages-design.md`

## Global Constraints

- 只有一套 `webui/`；不引入 Node.js 或 Python 作為執行環境。
- TDD：先寫失敗的測試並看它失敗。做法見 `docs/EXTENDING.md`；有函式的模組必須有測試，`webui/js/` 新檔要有同名測試並加進 `rsk-core/src/ui.rs`。
- 本地網頁只聽 `127.0.0.1`，沿用 session token、Host、Origin 檢查，請求上限 4096 bytes，同時只跑一個工作。
- 密碼不得寫入磁碟、紀錄、命令列參數、工作輸出。
- 主機指紋不得自動信任。
- 命令列 `connect`、`provision`、`deploy` 的行為與輸出不變。
- Commit 訊息結尾 `Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>`；不 push。
- 代理人不讀 `config/targets.json`，不自行連線伺服器。

## Review Focus

1. 密碼或初始密碼出現在「操作輸出」、複製內容或第二次 `/api/job` 回應（任務 4、5）。
2. 安裝中重按、重新整理、開第二個分頁：只有一個工作，重開的頁面看得到進度（任務 4、5）。
3. SSH 密碼打錯：幾秒內回「密碼不對」，不卡住、不重試到帳號被鎖（任務 2）。
4. 主機重灌後指紋改變：停止並說明舊紀錄在哪裡（任務 2）。
5. `radiusctl.exe` 路徑含空白或中文時 askpass 仍可執行（任務 2 測試、任務 6 實機）。

---

## 第一段：本地網頁部署

### Task 1: 結構化的安裝結果

**Files:** Modify `crates/rsk-deploy/src/welcome.rs`, `crates/rsk-deploy/src/lib.rs`

**Interfaces — Produces:**
```rust
pub enum InitialPassword { NotAsked, InTerminal, Text(String), Unreadable }
pub struct WebAccess { pub general: bool, pub address: String, pub first: bool, pub password: InitialPassword }
pub fn web_access(remote: &dyn Remote, auth: &SudoAuth, host: &str, first: bool, reveal: bool) -> Result<WebAccess>;
```
`welcome(...)` 簽名與輸出不變，改由 `web_access` 組成文字。開發者模式 `general: false`、`password: NotAsked`，不執行任何 sudo。`reveal && first` 才讀密碼。

- [ ] 寫測試：一般模式首次且 reveal → `Text("...")`；非首次 → `NotAsked` 且未用 sudo；開發者模式 → `general == false`；IPv6 位址加中括號
- [ ] `node tests/run.js rsk-deploy::welcome` 失敗 → 實作 → 全部通過（原有 welcome 測試不改）→ commit

### Task 2: 取得指紋與用密碼登記

**Files:** Modify `crates/rsk-ssh/src/{lib,enroll}.rs`, `apps/radiusctl/src/main.rs`

**Interfaces — Produces:**
```rust
// rsk-ssh：只讀主機提供的 ed25519 指紋；不寫入任何持久狀態
pub fn offered_fingerprint(host: &str, username: &str, port: u16) -> Result<String>; // "SHA256:…"
impl Ssh { pub fn enroll_with_password(&self, build: bool, password: &SudoPassword) -> Result<()>; }
// radiusctl：在 clap 解析前判斷
fn askpass_answer(secret: Option<OsString>, args: &[OsString]) -> Option<Option<String>>;
// None = 不是 askpass 呼叫；Some(None) = 提示不是問密碼，以 exit 1 結束
```
登入的 `ssh`：`SSH_ASKPASS=<current_exe>`、`SSH_ASKPASS_REQUIRE=force`、`RSK_ASKPASS_SECRET=<密碼>`、stdin 關閉、`NumberOfPasswordPrompts=1`、有逾時。認證失敗訊息為 `Enrollment login failed: check the user name and password`。指紋不符訊息附上 `self.dir` 路徑。

- [ ] 寫測試（沿用 `enroll.rs` 的 `Fake`）：密碼只在環境變數、不在任何參數；登入帶 `NumberOfPasswordPrompts=1`；登入失敗不儲存 profile 且回上述訊息；舊指紋不同 → 訊息含目錄路徑；`offered_fingerprint` 在 keyscan 無結果時改用 probe，且不建立 `known_hosts`
- [ ] 寫測試（`main.rs`）：`"user@host's password:"` 與 `"Password:"` 回密碼；`"Are you sure you want to continue connecting?"` 回 `Some(None)`；沒有環境變數回 `None`
- [ ] `node tests/run.js rsk-ssh radiusctl::main` 失敗 → 實作 → 通過 → commit

### Task 3: provision 以事件回報

**Files:** Modify `apps/radiusctl/src/{provision,main}.rs`

**Interfaces — Consumes:** Task 1、2。**Produces:**
```rust
pub(crate) enum Event<'a> {
    Step(&'a str),                 // "verify"（僅網頁顯示）, "enroll", "check", …
    Warning(&'a str),
    Failed { result: &'a Outcome, summary: &'a str },
    Installed { first: bool, auth: &'a SudoAuth },
    Done,
}
pub(crate) enum Login { Console, Password }
pub(crate) fn run(backend: Backend, project: &Path, target: Target, auth: SudoAuth,
    mode: Option<Mode>, login: Login, report: &mut dyn FnMut(Event)) -> Result<u8>;
```
`Backend` 增加 `enroll_password: fn(Target, &SudoAuth) -> Result<()>`、`access: fn(Target, &SudoAuth, bool) -> Result<WebAccess>`、`fingerprint: fn(&str, &str, u16) -> Result<String>`。命令列的 `report` 重現現在的 `println!`／`say`／`announce`。

- [ ] 寫測試：事件順序為 verify、enroll、七個步驟、Installed、Done；`deploy` 之後的步驟失敗仍送出 `Installed`；`Login::Password` 呼叫 `enroll_password` 而非 `enroll`
- [ ] `node tests/run.js radiusctl::provision` 失敗 → 實作 → 原有測試與新測試通過 → commit

### Task 4: 本地網頁 API

**Files:** Modify `apps/radiusctl/src/local.rs`

**Interfaces — Produces:**
- `POST /api/fingerprint` `{host, port, username}` → `200 {fingerprint}`／`400 {error}`
- `POST /api/install` `{host, port, username, fingerprint, password, mode:"auto"|"general"|"developer", confirm}` → `202`
- `GET /api/job` 安裝時：`{state, operation:"install", steps:[{name, status:"pending"|"running"|"done"|"failed"}], warnings:[], result?|error?, target?, access?:{general, address, first, password?}}`

`access.password` 第一次回應後即從記憶體清除。`mode:"auto"` 傳 `None`。`confirm` 不為 true 回 400。

- [ ] 寫測試：兩個新路由拒絕錯的 token／Host／Origin（403）；未確認 400；工作中再安裝 409；步驟狀態依事件更新；失敗步驟標 `failed` 其後 `pending`；`access.password` 第一次 GET 有、第二次沒有；整份回應與 `error` 不含送出的 SSH 密碼；流程 panic 後仍可再啟動
- [ ] `node tests/run.js radiusctl::local` 失敗 → 實作 → 通過 → commit

### Task 5: 安裝畫面

**Files:** Create `webui/js/install.js`, `tests/webui/install.test.js`；Modify `webui/index.html`, `webui/styles.css`, `webui/js/{controller,policy}.js`, `crates/rsk-core/src/ui.rs`, `tests/support/ui_fixtures.js`, `tests/webui/{policy,controller}.test.js`

**Interfaces — Consumes:** Task 4。**Produces:**
```js
installState({form, fingerprint, matched, confirmed, connected, busy}) // → {fetchDisabled, startDisabled, hint}
installPanel(headers, started) // → {show(job), busy(flag)}
```
只有 `controller.js` 輪詢 `/api/job`，再交給 `panel.show(job)`（第二個輪詢會搶走只交付一次的密碼）。「操作輸出」顯示的 JSON 不含 `access`。任一欄位改變即清除指紋與兩個勾選。送出後清空密碼欄。欄位預填 `config.profiles.deploy`。指紋下方顯示 `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`。開發者模式顯示 `radius.bat tunnel` 與查密碼指令。

- [ ] 寫測試：未取得指紋或未勾兩項時「安裝」停用；改欄位後指紋清除；送出的 body 欄位與值；送出後密碼欄為空；步驟清單依 job 呈現；初始密碼只在獨立區塊，`#output` 不含；下一次回應沒有密碼時畫面保留已顯示的值，重新載入後改顯示查詢指令
- [ ] `node tests/run.js webui` 失敗 → 實作 → 通過（`--browser` 一併跑）→ commit

### Task 6: 第一段驗收

- [ ] `node tests/run.js --browser`；VM 上 `cargo test --locked --workspace`、shell 區塊；`build_release.bat --all`
- [ ] 實機：從本地網頁取得指紋（與主控台一致）→ 安裝（自動模式）→ 網址與初始密碼顯示 → 登入伺服器網頁
- [ ] 實機：錯的密碼、改掉的指紋各試一次；執行中檢查行程參數沒有密碼
- [ ] 還原快照做一次全新安裝（需要使用者還原一次）
- [ ] 更新 QUICK_START、README、VALIDATION、playbook；commit

## 第二段：三種語言

### Task 7: 翻譯核心

**Files:** Create `webui/js/i18n.js`, `tests/webui/i18n.test.js`；Modify `webui/index.html`, `webui/styles.css`, `crates/rsk-core/src/ui.rs`, `webui/js/common.js`

**Interfaces — Produces:**
```js
const MESSAGES = {en:{…}, "zh-Hant":{…}, "zh-Hans":{…}};
pickLanguage(saved, browserLanguages) // saved 有效就用它；zh-TW/HK/MO/Hant → zh-Hant；其他 zh → zh-Hans；其餘 en
t(key, values)                        // "{name}" 代入；缺 key 時丟出錯誤
onLanguage(render); setLanguage(code) // 重新套用 [data-i18n] 並呼叫 render，不重新整理
```
選單放右上角，選擇存 `localStorage`（不可用時忽略）。

- [ ] 寫測試：三種語言 key 與佔位符集合相同；`pickLanguage` 各分支；切換後 `[data-i18n]` 與 `lang` 屬性更新、輸入欄內容保留
- [ ] `node tests/run.js webui::i18n` 失敗 → 實作 → 通過 → commit

### Task 8: 套用到全部畫面

**Files:** Modify `webui/index.html`, `webui/js/{common,controller,install,server,policy,main}.js`, `apps/rsk-server/src/main.rs`, 對應測試

`policy.js` 回傳 key 而非文字。`/api/status` 的 `mode` 與 `limitations` 改回傳固定代號，由畫面翻譯。操作代號、服務名稱、指令輸出、伺服器錯誤訊息維持原文。

- [ ] 寫測試：`rsk-server` 回傳的每個代號在 `i18n.js` 都有項目；`webui/js` 其他檔案與 `index.html` 沒有中文字元；切到每種語言時維護與安裝區塊的按鈕文字正確
- [ ] `node tests/run.js webui rsk-server` 失敗 → 實作 → 通過 → commit

### Task 9: 第二段驗收

- [ ] `node tests/run.js --browser`、`build_release.bat --all`、部署到 VM
- [ ] 本地與伺服器網頁各切換三種語言，截圖檢查沒有未翻譯文字與版面溢出
- [ ] 更新文件與 VALIDATION；commit
