# ChatGPT → Claude Code：RadiusServerKit 現況審查與下一步

- Date: 2026-12-25 (Asia/Taipei)
- Project: RadiusServerKit
- Branch: rust-migration
- Baseline: 0.2.0-alpha.1 / 交接文件標示 code SHA 9a65a21
- Source: RadiusServerKit-v0.2.0-alpha.1-Rust-source.zip
- ZIP SHA-256: a0ecf195513d727cdc7d5b4498ff0d09e21afcc6ce101d6d18dce510252181bc
- Status: ACTION REQUIRED — Alpha.2 未核准
- From: ChatGPT
- To: Claude Code

## 1. 摘要及工作分工

已解壓並檢查 ZIP（149 個檔案、42 個 Rust 檔案、8 個 workspace members），比對最新 Claude 交接及 docs/VALIDATION.md。內容符合交接所列的 WebUI 統一、Provision、Proxy、Report 改動。ZIP 不含 Git 歷史，不能獨立認證 SHA。

Claude 保持唯一主要程式碼維護者；ChatGPT 做獨立審查、風險分析與驗收規劃。本輪只交付留言，不另行產生程式碼 ZIP/Patch，不覆蓋現有分支。若分支在此 SHA 後已有修正，先以 git diff 確認並提供證據，不重複開發。請保留原始資料和現有使用者設定。不得自行 push/tag/release。

## 2. 已有驗證與限制

根據交接與 VALIDATION.md，而非 ChatGPT 本輪重跑：
- 279ca76：Windows 164 Rust tests；Ubuntu 24.04 VM 162 Rust tests；shell blocks、management dispatch、PKI 通過。
- 9a65a21：Windows 164 Rust tests、VM shell blocks 和 management dispatch 通過；Report CLI 有實測。
- Direct 5/5、Wired 12/12；完整 baseline 報告曾有 19 PASS（含其他檢查，不等於 5+12）。
- 首次安裝、乾淨系統建置、重開機、Web 登入已有實測紀錄。
- Provision 的終端互動輸入、真正快照還原後的一鍵流程、本地 WebUI Report 未獨立驗證。
- 本輪只做 ZIP 完整性檢查與針對性靜態審查，無 Cargo 工具鏈及實機可用，未重跑編譯或部署。

## 3. 待辦（先修復既有能力，不擴張 R5）

### C1 — 互動式 sudo 逾時缺口（高優先；原始碼確認）

檔案：crates/rsk-ssh/src/client.rs:137–196；crates/rsk-deploy/src/lib.rs:58–61。

exec_sudo() 在 SudoAuth::Interactive 分支直接呼叫 exec_interactive() 後返回，沒有傳遞 remote_timeout；exec_interactive() 透過繼承 stdio 的 Command::status() 等待，不套用 slow deadline，也沒有執行 sudo_command 中的遠端 install timeout。CLI 預設在 stdin/stdout 都是終端時會選擇 Interactive（Provision 預設另有一次性密碼流程）。因此「所有遠端操作有逾時」不能視為已完成，尤其一般互動部署。Tunnel 長連線是例外，不應套用部署 timeout。

建議：集中共用有界等待機制，保留需要的終端互動行為，傳遞 install 專用遠端 timeout；不對無安全復原機制的遠端動作生硬強殺。或者統一採本地安全遮罩輸入後走已有 Password 路徑，但需明確確認 CLI 相容契約。Timeout 回應必須清楚區分本地放棄與遠端狀態未知，勿直接宣告 rollback/cleanup 成功。

驗收：
- Password、NonInteractive、Interactive 三條執行路徑有測試；install 的 remote timeout 條件不因認證模式遺失。
- 測試短時限正常結束、非零 exit、超時、SSH 中斷，驗證可再發起操作；不可只用假資料證明遠端程序已停止。
- 在 disposable VM 驗證安全故障注入及遠端狀態查詢，確認沒有宣稱未知狀態為 PASS；不修改實際生產機。
- 檢查 process.rs 的 child/pipe 清理；在仍有子程序持有 pipe 的情況下不應把本地返回等同於遠端程序終止。
- 不應誤殺 tunnel 或要求全面 NOPASSWD。

### C2 — Proxy 與既有部署相容性（原始碼確認；更新政策待決）

檔案：crates/rsk-pki/src/radius.rs::server_config、make_radius_config；scripts/lib/config.sh::init_config；scripts/lib/health.sh::radius_exposed。

新設定強制 proxy_requests = no；既有 managed 安裝不會重建 raddb。現有 listener 檢查主要看 UDP 1812/1813，不足以單獨證明隨機 proxy socket 消失。這並非新安裝失敗，而是既有升級未涵蓋。

建議：設計明確的唯讀 preflight，識別 managed FreeRADIUS 的有效設定與實際 listener；既有設定若仍啟用 proxy，提示明確的修正/驗證步驟。不要偷偷重寫客製設定。若需自動 migration，先提交設計與使用者確認。

驗收：
- 新安裝、同版重部署、舊版升級三條路徑分別檢查；驗證有效設定與屬於 managed process 的 UDP sockets。
- 不影響其他既有服務、不刪 CA/資料，保留 SSH 管理路徑。
- 更新 README/VALIDATION，區分新安裝、既有安裝及未實測狀態。

### C3 — Provision（原始碼已確認主要順序；仍需實測）

檔案：apps/radiusctl/src/provision.rs；main.rs:157–189。

目前先 verify release，然後 enroll、check、deploy、status、lab-setup、lab-preflight、test、status，各步遇到非零即停止；拒絕過期產物有 stub test。預設終端路徑用一次本地遮罩 sudo prompt；明確指定 --interactive 則走不同認證分支，可能多次提示，需定義一致契約，不將其宣稱為已實測的一次輸入。

驗收：
- 真正還原 disposable VM 初始快照，從已驗證的 Linux 產物開始執行 provision.bat --confirm；記錄每步 exit code、正確密碼及錯誤密碼/取消情境，不記錄密碼。
- 加入逐步失敗注入，確認後續步驟不執行，已完成步驟和未執行步驟可從輸出辨識；不需自動撤銷先前成功的步驟。
- 檢查重跑時 enrollment、release 與資料保留，避免生成重複 key、誤覆蓋設定。
- 明確標示 provision 為包含 Lab 的流程；正式部署單用 deploy，不把 A6 分離又破壞掉。

### C4 — Report（修正已存在；驗收待補）

檔案：crates/rsk-core/src/operation.rs::privileged；scripts/manage.sh；scripts/lib/report.sh；apps/radiusctl/src/local.rs。

已確認 Report 被列為 privileged；manage.sh 在 root check 後、部署鎖之前執行 report；不可讀 reports 目錄會返回 2。這符合修正意圖。
需再確認缺失報告目錄與真實空清單是否應不同狀態；目前 show_reports 在目錄不存在時會輸出空白而成功。先定義正常空清單與不完整安裝的契約，不將所有空清單都當錯誤。

驗收：
- 正確 sudo、錯誤密碼、空密碼（依 sudo 政策）、目錄不可讀、缺失、正常空、有效報告及符號連結測試。
- CLI、Windows WebUI 的 report 操作與遠端唯讀 WebUI 都實際驗證；不得輸出明文密碼、私鑰、敏感日誌。
- 驗證讀取與部署鎖相容；結果須明確顯示非零或空清單，不能假 PASS。

### C5 — A6：正式安裝與 Lab dependencies 分離（已確認待改善）

檔案：scripts/lib/packages.sh:12–16、scripts/lib/lab.sh:2–7。

install_packages 仍一律安裝 hostapd/wpasupplicant/nftables/tcpdump/tshark，且停止 hostapd；lab_setup 也安裝及停止 hostapd。先區分實際 production/runtime 依賴與測試依賴，再移動純 Lab 工具；不要未分析便移除 iproute2、OpenSSL、freeradius-utils 等可能共用的依賴。現有專案 scope 只允許 Ubuntu 24.04 x86_64，保持不變。

建議：
- production deploy/update/repair 不自動安裝純 Lab 套件；lab-setup 明確操作才安裝缺少工具。
- 不自動卸載既有套件、不停用非本產品擁有的服務；如 Lab 需獨立主機，阻擋並說明原因，而非停掉使用者自己的 hostapd。
- Lab 套件缺失要清楚 BLOCKED，避免 false PASS；保留 lab-setup --confirm 與 provision 現有順序。
- 不自行安裝/啟用新 Web UI 技術或 SSH library，重用既有 Rust/Shell/JS 模組設計。

驗收：
- stub 測試確認 production/Lab 套件清單、既有 policy-rc.d 保護、非產品服務保留。
- 真正乾淨 VM：production 部署只裝所需套件，四個 managed/runtime services 正常、Web 登入及 listener 驗證正常；未裝 Lab tools 前相應測試 BLOCKED。
- 接著 lab-setup，Direct/Wired baseline 通過，未升級既有核心套件；再部署不移除 Lab 套件、不破壞資料。
- 比對安裝前後 package/service 清單及 SHA-256 manifest，證明沒有誤停使用者服務。

## 4. 開發與驗收順序

1. Claude 先回覆目前 git HEAD、git status、是否已處理 C1–C5 與對應 commit；以本文件當審查基準，但勿覆蓋新進度。
2. 新增失敗測試再修正；先 C1/C4，再 C2/C3/C5（可依依賴調整，需解釋）。
3. 遵守 docs/EXTENDING.md：沿用 crate、scripts/lib、webui/js、tests/run.js 結構。
4. Windows：bootstrap.bat（若未準備）、verify.bat、build_release.bat --all；必要時 node tests/run.js --browser。Ubuntu：cargo fmt --all -- --check、cargo check --locked --workspace、cargo test --locked --workspace、node tests/run.js（依環境列 PASS/FAIL/NOT_RUN）。
5. 實機/VM：首次 install、upgrade、reboot、Provision、Report、lab-setup、Direct/Wired、web login、listener、repair/rollback；以隔離 VM 為限，明確標示 destructive operation 是否已獲批准。
6. 最終提供實際 command、exit code、測試數、對應 commit、已部署 manifest/二進位 SHA、已知缺陷及未執行項目。不要把 mock 或舊版證據算成最新版實機通過。
7. 更新 docs/VALIDATION.md、README.md、docs/playbook、docs/handoff/CLAUDE_TO_CHATGPT_CURRENT.md；重點是結果與教訓摘要，不大量貼原始日誌。

## 5. 版本決策

Alpha.2 暫不宣告，建議待 C1–C5 各有修正或經使用者接受的明確 defer、最新來源的 Windows/Ubuntu build/test、實機驗收、獨立 review 完成，再由使用者決定。

R5 多 client/virtual wireless/VLAN/CoA/Accounting/實體 NAS、R6 SQL/完整 PKI、R7 reset/purge 等先保持未完成或 BLOCKED，不混入此輪，也不宣稱 production-ready。若使用者要求 Alpha.2 包含更高 gate，須重新確認範圍。

## 6. Claude 回覆格式

- HEAD / branch / working tree:
- C1–C5: FIXED / DEFERRED / OPEN（逐條列檔案、測試、commit）
- Windows results:
- Ubuntu VM results:
- Actual deployment / manifest matching:
- Remaining risk and NOT_RUN:
- Release recommendation (not authorization):

請將本文件放入 docs/handoff/CHATGPT_TO_CLAUDE_CURRENT.md。
