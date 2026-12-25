# 踩過的坑

## 部署與腳本

| 症狀 | 原因 | 處理 |
|---|---|---|
| 健康檢查通過，但服務其實沒起來 | 檢查得太早，沒有任何埠可比對 | 先等埠出現，再檢查綁定位址 |
| rollback / repair 回報成功，服務卻對外監聽 | 只做 `systemctl restart`，沒有沿用安裝時的檢查 | 三個動作共用同一套健康檢查 |
| 執行 `deploy.bat` 出現 `Explicit confirmation required: deploy` | 改系統的動作要 `--confirm`；需要輸入 sudo 密碼還要 `--interactive` | `deploy.bat --confirm --interactive`。給使用者的步驟一律寫完整指令 |
| 安裝失敗後 `previous` 指到壞版本或遺失 | 太早更新 symlink | 通過全部檢查才更新 `previous` |
| 失敗的首次安裝變成回滾目標 | 沒有區分版本是否驗過 | `.unverified` 標記 |
| 被 signal 中斷時沒有還原 | `EXIT` trap 裡的 `$?` 不可靠 | 用成功旗標 |
| 裝套件時服務用預設設定啟動 | 發行版 postinst 會啟動服務 | `policy-rc.d` 回傳 101，裝完移除 |
| 查到服務 `inactive`，其實正常 | 查錯 unit 名稱 | 先看安裝腳本定義的名稱 |

## Windows

| 症狀 | 原因 | 處理 |
|---|---|---|
| SSH 參數解析異常 | `PATH` 先找到 Git 附的 `ssh.exe` | 固定用 `System32\OpenSSH` |
| 代理的 shell 找不到 `cargo` | 子行程的 `PATH` 沒有 Rust 工具鏈 | 在該指令前加入工具鏈目錄 |
| 從 Git Bash 呼叫 `.bat` 失敗或卡住 | 代理環境設了 `NoDefaultCurrentDirectoryInExePath`，且 stdin 開著 | 見下方指令 |

```bash
env -u NoDefaultCurrentDirectoryInExePath cmd //c '.\build_release.bat --all' </dev/null
```

## FreeRADIUS / 802.1X

| 症狀 | 原因 | 處理 |
|---|---|---|
| 明明設了 loopback，仍對外監聽 1812/1813 | 還有 `ipv6addr` 的 listener 綁 `::` | 全部改 `::1`，並用 `ss` 檢查 |
| 多出 `0.0.0.0` / `::` 的隨機 UDP 埠 | 代理（proxy）用的 socket | 不做代理時可設 `proxy_requests = no`（本專案為提案，未套用到正式設定） |
| 直接 EAP-TLS 實驗 `BLOCKED` | 缺 `eapoltest`，它是獨立套件 | `apt-get install --no-upgrade eapoltest` |
| `eapol_test` 的 secret 被同機使用者看到 | 只能從 argv 傳入 | 用每次隨機產生的實驗 secret |

## 測試

| 症狀 | 原因 | 處理 |
|---|---|---|
| 負向案例永遠通過 | 斷言不可能失敗 | 改壞被測行為驗一次 |
| 抓包是空的也通過 | 沒有對 PCAP 內容斷言 | 解碼後檢查必要封包 |
| 文件寫 PASS，但其實是舊版本測的 | 改了程式沒重跑 | 每項證據標 commit |
| repo 多出不明檔案 | stub 測試寫錯 | 跑完檢查 `git status` |
