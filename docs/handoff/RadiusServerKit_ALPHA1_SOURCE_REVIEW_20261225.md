# RadiusServerKit 0.2.0-alpha.1 — 原始碼審查及精簡開發建議
日期：2026-12-25（Asia/Taipei）
審查來源：RadiusServerKitv0.2.0-alpha.1.zip（本次使用者上傳之專案資料來源）
Archive SHA-256: 88f7831ee6988d09d56e4f2db57bc6e809be7ebe804db6126f70b5bffe13e774
報告自述：binary/lifecycle SHA 57d4f68、packaging SHA 6790291，另有文件 commit；ZIP 不含 .git，無法獨立驗證 commit ancestry。
結論：保留現有架構，不全面重構。優先修正少數具體功能缺陷，完成 Alpha.2，再進入 Alpha.3。

## 1. 本次實際檢查
- ZIP CRC 全部通過，共 102 個項目、73 個檔案，解壓縮總大小 432406 bytes；Rust source 3385 行（含單元測試與內嵌 Slint）。
- Cargo Workspace 9 成員（5 libraries / 4 executables）。Cargo.lock 與 scripts/install.sh、scripts/manage.sh 依 SHA-256 比對內附 VALIDATION.md，一致。
- Bash -n: scripts/install.sh、scripts/manage.sh、tests/test_pki.sh 通過。
- 本環境無 cargo/rustc；未執行 Rust 編譯、Windows GUI、遠端部署、FreeRADIUS/802.1X、sudo 登入或 PKI 實測。以下為靜態程式碼審查，不是完整安全稽核。
- 無 target.json、targets.json、私鑰檔名、exe 或 .git 項目，但這不是全面密碼掃描。不要把私人設定與測試用密碼打包。

## 2. 實際架構判斷
保留全部 9 個 Workspace 成員。rsk-core: Target/Operation/Status/Report/process/sudo；rsk-ssh: native OpenSSH adapter；rsk-deploy: build/stage/release/dispatch；rsk-pki: OpenSSL/FreeRADIUS config and CA helper；rsk-lab: isolated one-client runner。radiusctl (CLI + local Axum), radiusstudio (Slint), rsk-helper (privileged lab/PKI), rsk-server (non-root read-only Ubuntu API) 應繼續保留。Cargo manifests 的內部依賴未見循環。

CLI (apps/radiusctl/src/main.rs:132), local WebUI (apps/radiusctl/src/local.rs:111), Slint (apps/radiusstudio/src/main.rs:56) 都呼叫 rsk_deploy::run_operation。現有 Operation enum, SudoAuth, Case/Report 夠用，無需新增通用 orchestrator、事件匯流排、任務資料庫、跨平台服務框架或再拆 crate。Windows 本機 UI 與 Ubuntu read-only WebUI 角色不同，不強制合併。原生 OpenSSH/FreeRADIUS/hostapd/wpa_supplicant/Nginx/OpenSSL 保留。MariaDB 目前安裝但尚未接 AAA；按計畫稍後整合。避免額外設計 SQL 或 UI 分層。

## 3. 最新 P-2（owner decision C）狀態
程式碼已含 rsk-core/src/sudo.rs / process.rs，SudoAuth Interactive / NonInteractive / Password，bounded input size、CRLF/BOM、Zeroizing、明確 --sudo-password-stdin，SSH sudo stdin 與 script stdin 分隔。CLI、Slint、WebUI 已接共用核心。未見受保護憑證提供者整合，先不增加 Windows Credential Manager 功能（可選、不是基礎發布阻擋）。本機 WebUI 自述 loopback HTTP 密碼傳輸限制，不可把這種方式用於遠端管理頁。
內附 VALIDATION: Windows 44 tests、Linux 42 tests、實際 CLI sudo 部署成功、direct 5/5、wired 12/12。R1 PARTIAL、新 GUI 密碼欄位未實測；R2 PASS；R3/R4 PASS with limits。不可把較早的重啟/rollback/GUI 驗收當成該最終版本完整驗收。CLAUDE_TO_CHATGPT_CURRENT.md 的舊敘述仍稱 R1 passes、helper path；以更新的 VALIDATION 作為回報，請同步交接文件，不需重跑所有舊案例。舊 lab helper 的儲存密碼屬 owner 例外，不得擅自刪除/輪替，不納入產品。

## 4. 具體改善（不要求重構，以下優先順序為 ChatGPT 建議）
### A. Alpha.2 前優先修正
1. Target consent / display mismatch [High]: apps/radiusstudio/src/main.rs:36-56、apps/radiusctl/src/local.rs:45-52,94-111、webui/local.html:13-18。兩個 UI 顯示 deploy target 的啟動時快照，執行時卻重新 load_profile；BuildLinux 讀 build-target.json；重新 enroll 也可能使顯示與實際選定 target 不一致。Slint consent checkbox 亦不像 WebUI 一樣每次清除。修改最小：依 action 顯示實際 profile (role, username, host, port, full fingerprint)，授權綁定該快照與 operation，若在確認後 profile 變更則拒絕並刷新，使用同一快照執行；改 action 清除 consent；不要新增 host inventory/agent broker。用不同 build/deploy profile 及兩種 profile 變更案例 mock 測試，不需連線。
2. Build/release provenance [High]: crates/rsk-deploy/src/lib.rs:51-58,90-97,119-145；build_release.bat。已存在 Cargo.lock 但允許缺檔 fallback unlocked，manifest 只有 version/arch/binary+lock hashes，stage_release 只驗證 binary version/arch/hash，不能防同 version 下混合不同 source/installer。最小改善：release build 必須 --locked、缺 lock 明確失敗；manifest 記錄已實際編譯的 source digest/lock digest、binaries+scripts SHA/版本；無 .git 的 source ZIP 使用來源雜湊，不編造 Git SHA；驗證清單一致，先下載全套後才切換 release artifacts；失敗不可宣稱完成。不要引入產物簽署平台或通用 release manager。測試缺 lock、被替換 script/lock、混合 candidate，單元測試或離線模擬。
3. Source packaging round-trip [Medium]: package_source.bat / package_product.bat 列出 config（source 也列 tools），然而本次 ZIP 無 config/、tools/，README 所提 targets.example.json 亦缺。重新打包有 missing-path 風險。只要補公開無秘密 example，或改打包為存在才納入可選路徑，明確必需檔案；不要塞空工具樹。從乾淨解壓 ZIP 建立 source zip 並列出 entries/檢查真實 target 檔缺席，Windows 真實 CMD 由 Claude 驗收。
4. Accurate health and baseline regression [Medium]: scripts/manage.sh:27-30 每個 systemctl is-active 都 || true，末行 cat VERSION 可能讓不健康 status 仍 exit 0；apps/radiusctl/src/local.rs:114 把 exit 0 顯示 done。要區別「查詢完成」與「服務健康」，可保留 status 查詢成功但回傳 structured health；或明確 health check 動作非零失敗。scripts/manage.sh:48-49 test 固定跑未實作 lab-wireless，當前必然非零；設 baseline suite=direct+wired、完整 suite 顯示 wireless BLOCKED，不能隱藏。按現有 CLI 慣例設計，少改 UI。以假 service status 和 blocked wireless 驗證。
5. Owner 行為：初始 admin 密碼重設、舊密碼拒絕、刪 bootstrap password file、HTTPS 信任驗收；最新 Slint/WebUI 透過共用 core 真實 sudo 測試。Fresh install/故障/rollback/uninstall 的破壞性測試僅於 owner 同意的 snapshot/clone，缺條件標 BLOCKED。無須為審查再無限擴大驗收。保留既有 marker/lock/recovery。
6. 已知方案：lab-only tool packages 目前在 install.sh:33 仍安裝；依已接受的 lab-setup 分離，但不隱式移除其他套件，先驗證 product path lab-setup，缺必要工具清楚 BLOCKED。proxy_requests=no 只適用 standalone profile 並驗證，不要求全域更改；推遲到必要時。

### B. Alpha.3 開發必須修正的實驗室限制
7. rsk-lab/src/lib.rs:275-305,354-407,449-470 — 單 client nft input gate 在測試步驟更新，allow 時 flush entire lab chain；不是持續依 per-port session 變化的交換器資料平面。這不代表原本 12/12 錯誤，但多 Client 時不能直接複製全域 gate 邏輯。先把現有 Lab 分成同 crate 內的 topology.rs / wired.rs / evidence.rs 等少數檔案，只有功能實際成長才分；Port state per port、default deny、正向及逆向隔離；測負向原因與真正流量。現有 Lab 的 owner.json 與 Vec children/created 保留並擴充，先不新增 DB、通用 JobEngine。
8. rsk-lab/src/lib.rs:38-48,471-485 — packet_evidence 只檢查 tcpdump 輸出字串存在，且解碼 exit status 未被驗證。下一階段驗收需確認解碼成功、依 client/port/時間匹配 EAPOL/RADIUS 及 ICMP/TCP 前後；先加精準測例，後續才做即時封包介面。不能宣稱完整 PCAP decoder。
9. rsk-lab/src/lib.rs:532-547,590-601 — cleanup 忽略 child kill/wait、netns del 返回錯誤且清空 ownership list，之後可能移除 lab directory。保留失敗 ownership 與報告、對存在的 owned namespace/process 驗證、取消與崩潰後 recovery。只清 owned resources，不改全域網路。這是 Alpha.3 多 client 的必要前置，不必建立通用運維平台。
10. 真實外部 NAS：scripts/install.sh:69-85 以及 RADIUS config 預設 loopback、systemd IPAddressDeny/Allow localhost。這是安全的實驗室基線，不是已支援外部實體 802.1X Switch；後續需明確獨立實體 profile，核准 NAS source/secret、listener/firewall allowlist、AAA 測試。不開放所有地址或未驗收即宣稱支援。實體 interoperability 與 switch-free lab 是兩條獨立驗收路徑。

### C. 非阻擋改善
- apps/rsk-server/src/main.rs:40-59 報告讀取先 take(100) 並無排序；加入報告時間、最新優先及簡單查詢，無需 DB。
- Operation::action 與兩套 UI 操作清單重複（Slint :22、webui/local.html:9），可在實際新增多種 EAP 方法時共用小型 metadata 列表，無需先抽象。
- crates/rsk-core/src/sudo.rs:35-43 read bounded 到 EOF；caller 未關閉 pipe 可能等待，已知限制。SSH Stage Drop 清理未設限時、Studio closing mid operation 及 interactive timeout 已知限制；後續按需求補一次可驗證的取消/逾時，不新增通用 job server。遇到 remote state unknown 必須如實報告。
- Ubuntu read-only API 雖由 Nginx ingress 驗證，直連 loopback 8000 是本機帳號可接觸的信任範圍；不要在該 API 直接加入特權任意命令或直接對外暴露。後續 PKI/AAA 管理另做受限授權。

## 5. 版本與 AI 協作
Alpha.2: 只需四項小修正（target 確認、來源一致性、重新打包、健康/測試狀態）及 owner-dependent security/UI 驗收；其餘依已核准範圍，不擴大。無須重新做全套架構。Alpha.3: 在既有 rsk-lab 實現二 Client per-port + actual traffic，然後 EAP method profiles、virtual wireless；保留現有單 client 5/5、12/12 regression。Alpha.4: SQL AAA/VLAN/Accounting/CoA/PKI/PCAP/physical profile；Beta: lifecycle hardening。版本分配是建議，尚未宣稱發布。
Claude 以現有實際 clean git commit 為唯一起點，直接整理小修正；ChatGPT 不另生競爭程式碼包。本次只審查未改原始碼。下一次僅需階段驗收文件與 scoped diff（不要求每個小修正報告），對照此 ZIP SHA 與實際 commit，列明未通過/未執行項。不要提早宣稱完整 802.1X 支援。
