# Engineering Playbook

從一個 Windows 控制端、Ubuntu 24.04 部署的專案整理出的部署、驗證與 AI 協作經驗。指令、腳本與設定都直接寫在文件裡，不需要原專案的任何檔案。整理日期：2026-12-25。

| 檔案 | 什麼時候看 |
|---|---|
| [01-deployment.md](01-deployment.md) | 要從 Windows 建置並部署服務到 Linux、設計安裝與回滾腳本 |
| [02-verification.md](02-verification.md) | 要測部署腳本、做故障注入、判斷一個測試是否真的有效 |
| [03-ai-workflow.md](03-ai-workflow.md) | 用 Claude Code 等 AI 代理開發，或在多個 AI 之間交接 |
| [04-pitfalls.md](04-pitfalls.md) | 遇到怪問題時先查 |
| [05-connect.md](05-connect.md) | 要從 Windows 連線到伺服器，包括沒有主控台的自動化情境 |

## 最重要的十條

1. 版本放在獨立目錄，用 `current` / `previous` symlink 切換；沒通過檢查的版本要標記，不能當回滾目標。
2. 「重啟成功」不等於「服務正常」。install、repair、rollback 都要做同一套健康檢查（程序、埠、綁定位址）。
3. 服務在就緒前檢查會「空過」：先等到埠出現，再檢查它綁在哪裡。
4. 安裝腳本的每一條失敗路徑（含 `SIGTERM`）都要能回到原版本。
5. 負向測試必須能失敗。故意破壞被測行為，看它是否變紅。
6. 抓了封包、寫了紀錄，就要對內容做斷言，否則等於沒驗。
7. 密碼只走 stdin，不進 argv、環境變數、暫存檔、shell history 或版控。
8. 打包清單要明確排除本機設定檔（目標主機、帳號、金鑰）。
9. 報告寫清楚是在哪個 commit 上測的；舊版本的結果不能算最終版本的證據。
10. 沒跑的就寫 `NOT_RUN`，部分完成就寫 `PARTIAL`。

## 引用時注意

範例的 `myapp`、`ubuntu`、`192.0.2.10`、埠號都是占位值，請換成自己的。範本腳本用 stub 測試驗過；`deploy.bat` 驗到金鑰取得、指紋比對（含不符時擋下）、上傳與解壓，`sudo` 安裝那一步沒有用範本跑過。套用後要在自己的環境重新驗證。
