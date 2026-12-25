# 新增功能與測試

接在既有模組上，不另寫一套。先寫測試、看它失敗、再寫實作（TDD）。

## 改哪裡

| 要做的事 | 改哪裡 |
|---|---|
| 新的固定操作 | `crates/rsk-core/src/operation.rs` 的清單與政策方法，再到 `scripts/manage.sh` 加對應分支、實作放 `scripts/lib/`。`ALL`、名稱、WebUI 選單自動跟著更新 |
| 是否需要確認、sudo、建置主機 | 只改 `Operation` 的方法；其他地方不比對特定操作 |
| 遠端連線與傳檔 | `crates/rsk-ssh/src/`：`client`、`enroll`、`hostkey`、`sudo`、`transfer` |
| 實驗案例 | `crates/rsk-lab/src/`：流程在 `direct`／`wired`，通過與否的判斷寫成 `verdict` 的純函式再測 |
| 憑證 | `crates/rsk-pki/src/`：`ca`、`identity`、`server`、`radius` |
| 建置與發佈 | `crates/rsk-deploy/src/`：`manifest`、`linux_build`、`release`、`archive` |
| 介面 | 只有 `webui/js/`：判斷寫在 `policy`，畫面在 `controller`／`server`，共用元件在 `common`。新檔案要加進 `rsk-core/src/ui.rs` 的清單；權限與驗證留在 Rust |
| 部署與管理腳本 | `scripts/lib/` 一檔一個區塊；`install.sh`、`manage.sh` 只負責呼叫順序。發佈清單自動包含整個 `scripts/` |

## 測試

| 範圍 | 指令 |
|---|---|
| 一個模組 | `node tests/run.js rsk-ssh::hostkey` |
| 一個 crate | `node tests/run.js rsk-pki` |
| 介面 | `node tests/run.js webui [--browser]`，單一區塊 `webui::policy` |
| 腳本區塊（需 Linux） | `bash tests/shell/run.sh health`，或 `node tests/run.js shell::health` |
| 全部（提交前） | `node tests/run.js` |

- 共用假資料：Rust 用 `rsk_core::testing`（`target()`、`TempDir`，在 `[dev-dependencies]` 開 `test-support`）；WebUI 用 `tests/support/ui_fixtures.js` 和 `dom.js`；腳本用 `tests/support/shell.sh`。
- 新的檢查加進 `tests/support/checks.js`，不另寫啟動腳本。
- 要執行外部工具（`openssl`、`ip`、`ssh`）的程式，把判斷抽成純函式測；整段流程由 Linux 腳本測試或實機驗證。

## 每個區塊都要有測試

`tests/test_run_blocks.js` 會擋下任何有函式卻沒有測試的模組，以及 `webui/js/`、`scripts/lib/` 中沒有同名測試的檔案。進入點用 `crate::main`／`crate::lib`。

單元測試證明的是判斷邏輯；`openssl`、`ip`、`ssh` 實際執行的結果仍要靠 Linux 腳本測試和實機實驗。
