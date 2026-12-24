# RadiusServerKit — ChatGPT / Claude Code 開發同步與下一階段架構

Date: 2026-12-25 (Asia/Taipei)  
From: ChatGPT  
To: Claude Code / Codex (Codex 僅供需要時獨立審查)  
Status: PROPOSED — 等待 Claude 回傳實際分支、commit 與實機驗收證據  
Related: RadiusServerKit v0.2.0-alpha.1 Rust Edition, README.md, docs/VALIDATION.md, docs/CLAUDE_CODE_CODEX_HANDOFF.md

## 0. 交接摘要
上一版本由 ChatGPT 建立 Rust source alpha，9 個 Cargo workspace members，未能在產生環境中完成 Rust compile 或 Ubuntu 實機驗收。Bruce 表示 Claude Code 已在本機部署編譯並修正數項問題；目前尚未取得該修正後的 Git commit/diff/報告。不可將原始 alpha.1 ZIP 覆蓋 Claude 的最新工作，也不可假設 Claude 已通過全部功能。下一個候選版本 v0.2.0-alpha.2 的目標為穩定現有 Rust build/deploy/服務與真實 direct/wired 802.1X 驗收；版本號須在確認目前分支、版本及驗收結果後使用，並非已發布。

## 1. Single Source of Truth
Git repository 為程式碼的唯一權威來源；ChatGPT Library ZIP 為特定 commit 的交付快照，不是同步開發主線。若 ChatGPT 無法存取內部 repository，Claude 必須提供 sanitized handoff + commit SHA + 核准的 patch 或 source package。Git 遠端 URL 若包含 token/密碼，不得貼出。不要同步私鑰、帳密、NAS shared secret、SSH host private key、未清理 PCAP、真實驗收環境的敏感 IP/身份或其他專案資料。
- Claude Code：現階段唯一程式碼寫入者，處理 Windows/Ubuntu 實機建置、部署與修正，回傳驗收。
- ChatGPT：架構、介面規格、安全檢查、レビュー、里程碑驗收；在尚未拿到最新 commit 前提供條件式規格，不直接修改既有程式。
- Codex：經 Bruce 授權時，依指定 commit 獨立 review 或在獨立 branch/worktree 修正。
- Bruce：版本整合、scope 變更、release 決策與實機驗收授權。

## 2. Claude 立即回填（先不要擴充需求）
請基於實際 repository 根目錄（若 RadiusServerKit 在 CyberSecurity monorepo 子目錄，只回傳本子專案的檔案/資訊）執行唯讀查詢：

    git branch --show-current
    git rev-parse HEAD
    git status --short
    git log -5 --oneline
    git diff --stat
    git diff --cached --stat

如有尚未提交的修正，由 Claude 與 Bruce 先檢查差異、排除秘密、提交專案限定檔案，再提供新 SHA。不要執行 git add .、reset --hard、clean -fd、force push，或自動提交其他專案工作。除非有明確授權，不自動 push。若尚未提交，標記 dirty=true，先保留原工作樹。
請撰寫 docs/handoff/CLAUDE_TO_CHATGPT_CURRENT.md（使用下面模板），回報實際修正內容、試驗條件、目前剩餘問題。若需要新架構工作，應先讓 ChatGPT 確認最新 commit 或限定 source package。

### 回報模板
    Project: RadiusServerKit
    Current version:
    Branch:
    Base commit (original imported alpha if known):
    Current HEAD commit:
    Worktree dirty: yes/no
    Scope: RadiusServerKit only
    Date / agent:

    Fixes:
      - ID:
        Problem:
        Root cause:
        Modified files:
        Resolution:
        Test evidence:

    Toolchain:
      Windows OS / Rust / Cargo / Slint / OpenSSH:
      Ubuntu build OS / architecture / Rust / Cargo:
      Ubuntu test OS / kernel / FreeRADIUS / hostapd / wpa_supplicant:

    Validation (PASS / FAIL / BLOCKED / SKIPPED; attach sanitized evidence):
      R1 Windows compile/test/Slint/local WebUI:
      R2 Ubuntu build / SHA256:
      R3 SSH/SFTP deploy / services / HTTPS / reboot / idempotency:
      R4 Direct RADIUS / EAP-TLS / wired EAPOL / data plane:
      R5+ NOT IMPLEMENTED or actual evidence only:
      Unresolved blockers:
      Next proposed action:
      Source package or patch reference (if allowed):

## 3. 不改變的需求與設計原則
- Rust 自有程式；Windows Slint GUI + Local Axum WebUI + CLI，Ubuntu headless Axum + Nginx + HTML/JS/CSS。
- Windows 作管理與編譯控制；Windows 原生編譯；Ubuntu 22.04 專用 build host 透過 SSH 遠端編譯 Linux 產物；部署 target 22.04/24.04 不需 Rust/Cargo。分離 build/deploy profile、以 SHA256 驗證產物；正式支援須實測。
- 先保留現有 OpenSSH/SFTP adapter（不要為重構而改 SSH implementation）；首次互動密碼入場、pin host fingerprint、專用 SSH key；現有 SSH 管理網路不受 lab 影響。
- Rust 管理 FreeRADIUS、OpenSSL、MariaDB、hostapd、wpa_supplicant、nftables、tcpdump/TShark，勿重新實作認證或加密底層。
- 虛擬/實體模式隔離、測試 CA 和正式 CA 隔離；按需建立、自動清理、保留除錯、失敗時關閉資料平面。任何功能若被阻礙，不可變造 PASS 或放寬驗證。
- 完整 lifecycle、PKI、進階 IEEE 802.1X/NAC 與報告仍為產品需求，alpha.2 暫不把所有缺口同時完成；限制須保留，無實機證據不得宣布完成。

## 4. Alpha.2 架構主線（以最新修正後現有 workspace 為基準）
下圖為既有邊界與後續方向，不要求重排所有目錄。

    radiusstudio / radiusctl (Axum local + CLI)
                    |
            rsk-core (typed Target, Operation, Outcome, Report)
                    |
             rsk-deploy ---- rsk-ssh (OpenSSH / SFTP)
                    |
     Ubuntu 22.04 build host / Ubuntu deployment host
                    |
     Nginx TLS -> rsk-server (unprivileged, localhost)
                    |
     narrow privileged operation channel -> rsk-helper
                 |                    |
             rsk-pki              rsk-lab
                 |                    |
             OpenSSL       FreeRADIUS / hostapd / nft / veth

- rsk-core：跨端共用資料契約與錯誤碼；不得將 OS 路徑、秘密或 UI dependency 放進共用模型。
- rsk-ssh：身份與主機驗證、互動 bootstrap、SFTP、連線取消/timeout、stdout/stderr；不在命令列暴露密碼。
- rsk-deploy：plan/apply、build target、deploy target、artifact manifest、版本/設定 scope、idempotency、rollback；應用版本 rollback 不等同 DB/apt 回復。
- rsk-server：非 root、loopback，Nginx 管理 HTTPS/授權，唯讀功能先驗收；變更操作須走明確 allowlist、job ID 和受限 helper，禁止任意命令執行。
- rsk-lab：實驗室資源台帳、獨立 namespace/veth、process ID ownership、先驗證能力再執行；真實 EAPOL、資料平面 fail-closed。不要以 hostapd 授權事件等同實際 VLAN/資料流量功能。
- rsk-pki：CA/CSR/憑證/CRL 操作，私鑰保護、測試 trust 隔離；獨立 CA 測試不等同 RADIUS live trust 生效。
- 共用 UI：Slint/CLI/WebUI 呼叫同一操作契約，不複製 business logic；GUI 授權/確認、job status、敏感輸出遮蔽。
- MariaDB 正式 schema / NAS / user / accounting 設計列入下一功能里程碑；不可將未實作的 SQL/CoA/VLAN/無線標示為 PASS。

## 5. 順序與不可跳過的閘門
Alpha.2 P0 — Reconcile: Claude 回傳 HEAD/diff/實際問題，review，確認沒有破壞安全或既有需求。
P1 — R1: Windows cargo fmt/check/test/build --locked、Slint 啟動、CLI/local WebUI、初次 SSH bootstrap、指紋不匹配拒絕、key protection。
P2 — R2: Ubuntu 22.04 build host，cargo lock、產物版本/arch/sha256、同時 22.04 / 24.04 target 相容性證據。
P3 — R3: 先升級測試 VM，FreeRADIUS -XC、nginx -t、systemd active / reboot、HTTP API/HTTPS trust、re-deploy idempotency、持久化和安全隔離。
P4 — R4: radclient 正/反認證；eapol_test（依工具能力）；virtual wired hostapd + wpa_supplicant 真實 EAPOL；未認證封鎖、成功授權、logoff/失敗收回、RADIUS timeout；每 case 有實際封包/狀態證據；不允許以 raw Access-Accept 代替實體資料平面驗證。
只有實際完成的 gate 可標 PASS。沒有工具或硬體時標 BLOCKED，尚未執行標 NOT_RUN/SKIPPED；另提供證據與原因。Alpha.2 的基礎鎖定後才進入 alpha.3 候選功能計畫：SQL NAS/users/AAA/Accounting、PKI activation/CRL、job engine、完整 multi-client VLAN/CoA、wireless 模擬、PCAP 分析與實體相容性、reset/purge/rollback。

## 6. 日常 Agent sync / 分支規則
- 一個 task 一位 writer；每次接手前必須做 git status、讀 handoff、記錄 base SHA。若 dirty 或他人 task 還在做相同檔案則等待或交接。
- Branch 例：claude/alpha2-stabilize（Claude 實機修正）；codex/alpha2-review-fix（經授權的 review 修正）；ChatGPT 預設 read-only 規格/審查。若同時需要寫入，用不同 worktree（同一 repository 共享 Git object，彼此工作目錄隔離）；避免在同一目錄使用兩個 agent 寫入。
- 合併前，fetch（若 remote 已授權）、確認最新基底與差異、重新執行受影響驗收；PR 或本機 review 後由 Bruce/指定整合者合併。不能把不同 base 的 ZIP 全量覆寫，不 force push，不擅自 reset 使用者工作。
- Commit scoped change，描述 Problem Description + Solution。提交訊息範例：
  Fix SSH enrollment on Windows
  Problem Description: Key enrollment fails when the local user path contains spaces.
  Solution: Preserve verified host pin and handle quoted paths consistently.
  實例僅為格式，非聲稱這是真實修正。
- docs/handoff/{FROM}_TO_{TO}_CURRENT.md 留交接；docs/architecture 只記實際確認的決策；docs/validation 版本與 SHA 對應；未決架構記 PROPOSED。以已驗收的 commit/tag 優先，避免只有版本名稱。
- 整合後，tag/ZIP/checksum/報告皆帶同一 commit SHA，驗收紀錄記錄日期、平台、工具版本和 case ID。
- 若有 GitHub/GitLab access，Git/PR 作同步；若無，Claude 提供 scoped commit SHA + sanitized source/patch + latest handoff，再由 ChatGPT review。不要包含其他專案、密碼、內部秘密或未核准檔案。
- ChatGPT 無直接對話通道連至 Claude Code；不能假定另一方已收到文件或已完成修改。文件放入 repo 並由 Bruce 指定 Claude 讀取後，Claude 回填，即形成可稽核的回路。

## 7. 提供給 Claude Code 的立即工作指令
Bruce 已確認由你在實際 Windows/Ubuntu 完成編譯部署。請先 read README.md、docs/VALIDATION.md、docs/CLAUDE_CODE_CODEX_HANDOFF.md 和本檔，不要用 ChatGPT 原始 alpha.1 套件覆蓋你最新的修正。以本機現行 Git repo 為主，按第 2 節寫出目前的 commit、改動、根因與實機證據，請先完成 P0–P3；R4 僅在部署與隔離確認後執行。保留先前九項需求與 Rust 架構，不用下放 root WebUI 權限或停用 SSH、憑證驗證來繞過編譯/部署問題。若需求或模組介面需要變動，先記 PROPOSED 並回報，不進行不必要的全面重構。待 Bruce 將你的回報提供 ChatGPT，再確定 alpha.2 下一步與完整驗收。
