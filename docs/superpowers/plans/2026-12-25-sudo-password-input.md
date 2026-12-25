# sudo 密碼輸入 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** 命令列、Studio、本機 WebUI 都能安全地提供 sudo 密碼。

**Architecture:** 密碼型別與認證方式放在 `rsk-core`；遠端指令組法放在 `rsk-ssh`；`rsk-deploy::run_operation` 是三個介面唯一入口。

**Tech Stack:** Rust、clap、axum、Slint、系統 OpenSSH、`zeroize`。

**Spec:** [../specs/2026-12-25-sudo-password-input-design.md](../specs/2026-12-25-sudo-password-input-design.md)

## Global Constraints

- 密碼不得出現在 argv、環境變數、檔案、日誌、回應、壓縮檔。
- 密碼上限 1024 bytes；移除開頭 BOM 與結尾一個換行；拒絕空值、其他換行、NUL。
- 本機逾時 1900 秒；安裝步驟遠端 `timeout --kill-after=60 1800`。
- 確認（`--confirm`）與主機指紋釘選不變。
- 在 `rust-migration` 分支；每個任務 commit，不 push。
- 測試指令：`cargo test --locked --workspace --exclude radiusstudio` 與 `cargo test --locked -p radiusstudio`。

## Review Focus

- 主機免密碼時，密碼被遠端腳本當輸入讀走：指令必須先把 stdin 接到 `/dev/null`。
- PowerShell 送來 BOM 與 CRLF：應視為同一個密碼。
- 密碼錯誤：單次失敗、訊息固定、結束碼非 0。
- WebUI 收到型別錯誤的 JSON：回應不含送來的內容。
- 遠端指令卡住：本機子行程被收掉且不回報成功。

---

### Task 1: 密碼型別與認證規則（`crates/rsk-core`）

**Produces:**
- `pub struct SudoPassword`：`new(Vec<u8>) -> Result<Self>`、`read_from(impl Read) -> Result<Self>`、`line(&self) -> Zeroizing<Vec<u8>>`、`redact(&self, &str) -> String`
- `pub enum SudoAuth { NonInteractive, Interactive, Password(SudoPassword) }`
- `SudoAuth::from_field(op: Operation, field: String) -> Result<SudoAuth>`（介面欄位：空白或動作不需 sudo → `NonInteractive`）
- `SudoAuth::check(&self, op: Operation) -> Result<()>`（`Password` 只允許需要 sudo 的動作）

- [ ] 測試：`password_is_normalised`（`"\u{feff}pw\r\n"` → line `"pw\n"`）、`bad_passwords_are_rejected`（`""`、`"\n"`、`"a\nb"`、`"a\0b"`、1025 bytes；1024 bytes 通過）、`read_is_bounded`、`field_only_sends_password_for_privileged_operations`、`password_is_refused_for_unprivileged_operations`、`redact_replaces_password`
- [ ] 看它失敗 → 實作 → `cargo test -p rsk-core` 全過 → commit

### Task 2: 有逾時的子行程（`crates/rsk-core`）

**Produces:** `pub fn capture_deadline(cmd: &mut Command, input: &[u8], limit: Duration) -> Result<Outcome>`；逾時回 `Err`，訊息含 `timed out` 與 `remote state unknown`。

- [ ] 測試：`deadline_returns_output`、`deadline_kills_a_hung_child`（`limit` 200ms，整體 5 秒內返回）
- [ ] 看它失敗 → 實作（輸出用讀取執行緒，`try_wait` 輪詢，逾時 `kill`）→ 通過 → commit

### Task 3: 遠端 sudo 指令（`crates/rsk-ssh`）

**Consumes:** Task 1、2。
**Produces:**
- `pub fn sudo_command(args: &[&str], password: bool, remote_timeout: bool) -> String`
- `pub fn sudo_failure(stderr: &str) -> Option<&'static str>`
- `Ssh::exec_sudo(&self, args: &[&str], auth: &SudoAuth, remote_timeout: bool) -> Result<Outcome>`（`Interactive` 走現有 `exec_interactive`）

- [ ] 測試：`password_command_shuts_stdin_for_the_script`、`command_without_password_uses_sudo_n`、`install_is_wrapped_in_timeout`、`sudo_failures_are_recognised`（`no password was provided`、`incorrect password attempt` → `sudo authentication failed`；`a password is required` → 含提示）
- [ ] 看它失敗 → 實作 → 通過 → commit

### Task 4: 共用操作入口（`crates/rsk-deploy`）

**Produces:** `run_operation(target, op, project, confirm, auth: SudoAuth) -> Result<Outcome>`

- [ ] 測試：`confirmation_is_required_with_a_password`、`password_is_refused_before_connecting`（`status` 帶密碼直接報錯，不需主機）
- [ ] 看它失敗 → 實作；呼叫端暫時對應舊行為 → 全部通過 → commit

### Task 5: 命令列（`apps/radiusctl`）

**Produces:** `fn cli_auth(op, confirm: bool, interactive: bool, password_stdin: bool, stdin_is_terminal: bool, stdin: impl Read) -> Result<SudoAuth>`

- [ ] 測試：旗標互斥（clap 解析失敗）、`terminal_stdin_is_refused_for_password_flag`、`unconfirmed_operation_does_not_read_stdin`、`terminal_without_flags_is_interactive`、`piped_without_flags_uses_sudo_n`、`redirected_input_is_not_read_without_the_flag`
- [ ] 看它失敗 → 實作 → 通過 → commit

### Task 6: 本機 WebUI（`apps/radiusctl/src/local.rs`、`webui/local.html`）

**Consumes:** `SudoAuth::from_field`。**Produces:** `fn router(app: App) -> Router`。

- [ ] 測試（真的 socket）：`wrong_token_is_rejected`、`oversized_body_is_rejected`（>4 KiB）、`bad_json_does_not_echo_the_body`
- [ ] 看它失敗 → 實作（`DefaultBodyLimit::max(4096)`、固定錯誤訊息、欄位送出即清空、頁面寫明風險）→ 通過 → commit

### Task 7: Studio（`apps/radiusstudio`）

- [ ] 加遮罩 `LineEdit`，`execute(action, confirm, password)`，按下即清空欄位，改用 `SudoAuth::from_field`
- [ ] 欄位到認證方式的判斷已由 Task 1 的測試涵蓋；`cargo test --locked -p radiusstudio` 編譯通過 → commit

### Task 8: 文件、打包與實機驗收

- [ ] README、playbook 補用法；`cargo fmt --check`；`build_release.bat --all`
- [ ] VM：`lab-preflight` 與 `deploy` 以 `--sudo-password-stdin` 成功；錯誤與空密碼失敗；直接與有線 lab 回歸
- [ ] 兩個打包腳本的壓縮檔不含目標設定與密碼
- [ ] 全分支審查（新的審查代理）→ 修 Critical / Important → 更新 `VALIDATION.md` 與交接文件 → commit
