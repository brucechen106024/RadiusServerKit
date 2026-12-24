# RadiusServerKit — Windows → Ubuntu RADIUS / IEEE 802.1X 自動部署架構

> 2026-12-25 註：目前僅支援 Ubuntu 24.04 x86_64 編譯與部署，22.04 暫緩；本文件中的 22.04 內容為歷史紀錄。現況見 VALIDATION.md。

日期：2026-12-24  
狀態：設計提案（未實作、未連線實機、未驗收）

## 技術摘要
以 Windows 為開發與部署端，透過 SSH/SFTP 將 FreeRADIUS 管理服務部署到無桌面 Ubuntu Server。Windows 不必持續開機，Ubuntu 在 systemd 下獨立提供 RADIUS 與 HTTPS WebUI。802.1X 認證分三個角色：Supplicant（PC/ARM/IoT）、Authenticator（支援 802.1X 的 Switch/AP）、Authentication Server（FreeRADIUS）。伺服器部署成功不代表交換器或終端已完成 802.1X 設定。

## 架構決策
- 建議首版 Ubuntu 24.04 LTS、FreeRADIUS 3.x（以實際 Ubuntu 套件版本作相容性判定）、Nginx、FastAPI、MariaDB、OpenSSL、systemd。
- Windows 使用 Python 共用核心與 OpenSSH/SFTP；BAT 為主要入口，PowerShell、Git Bash、Ubuntu 提供薄層啟動器。
- Ubuntu 不安裝桌面、不依賴 Docker；WebUI 使用 HTML/JS/CSS。
- 管理 API 綁定 loopback；Nginx 提供 HTTPS。管理 WebUI 預設僅管理網段或 SSH tunnel 可用。
- 資料庫管理使用者、群組、認證政策及 accounting。管理員登入與 RADIUS 使用者憑證分離；管理員密碼採 Argon2id 等安全雜湊。RADIUS 密碼型 EAP 必須依認證方法選擇相容的驗證資料，不可假設 Argon2id 可直接驗證 PEAP/MSCHAPv2。
- 不自製 EAP、RADIUS 或 TLS 協定。預留 PKIServerKit/PublicCAKit 憑證整合，實際介面須確認後實作；EAP 專用信任鏈與 WebUI HTTPS 憑證分別管理。
- 首版 EAP-TLS 優先；PEAP/MSCHAPv2 僅作有需求的相容性方案，必須驗證 RADIUS 伺服器憑證與名稱。EAP-TTLS 視終端支援後擴充。

## 部署流程
1. 輸入主機/IP、SSH port、使用者、SSH key、管理網段；首次連線帶外確認 host key。
2. Preflight：OS/CPU/apt 網路、sudo、磁碟、時間、DNS、現有服務、TCP/UDP port、現行防火牆；產生部署計畫。
3. Preview/Apply 分離；遇既有不由本工具管理的服務、port 或設定衝突即停止，不任意覆寫或停用。
4. 安裝受支援套件；建立非 root API user、專用 SQL 帳號與權限限制。
5. SFTP 上傳版本化部署產物、設定模板及檔案雜湊；在 staging 驗證配置。
6. 設定 FreeRADIUS、SQL、EAP、Nginx、systemd；使用 freeradius -XC（依實際版本確認）、nginx -t 驗證後才切換；需要特權的操作由固定 allowlist helper 處理。
7. 只開放必要來源：SSH TCP 22（管理網段或自訂 port）、HTTPS TCP 443（管理網段）、RADIUS UDP 1812/1813（核准 NAS 地址）。SQL/API 不向外開放。保留既有 SSH 管理路徑，不清空現有防火牆。
8. 啟動、驗證、輸出 JSON 報告；失敗回復管理設定/應用版本，資料庫遷移另依備份及回復流程；不承諾自動回復所有 apt 套件異動。
9. 重複執行應維持冪等；未經授權不得變更 Switch/AP 認證策略。

## WebUI
- Dashboard：SSH/服務狀態、RADIUS 認證統計、憑證到期、失敗紀錄。
- NAS Clients：名稱、來源 IP、shared secret、啟用狀態；限制來源並遮蔽 secret。
- Users & Groups：本機帳號、群組、啟停、期限及 VLAN policy。
- 802.1X Policy：EAP-TLS、相容模式、允許的 CA、server name；提供 Windows/ARM/AP 設定範本。
- Certificates：CA、RADIUS server、client 憑證、有效期限、撤銷與更新；私人金鑰不進版本控制或一般日誌。
- Authentication Logs / Accounting：Accept/Reject、NAS、EAP 類型、診斷摘要、會話資訊；限制敏感資料與保存期限。
- Service：設定預覽、語法檢查、受控套用、健康檢查、版本回退與稽核。
- Test Lab：radtest 基本認證、eapol_test EAP 測試、憑證鏈檢查與實體端到端驗收結果。

## 目錄規劃
    RadiusServerKit/
      bootstrap.bat
      connect.bat
      deploy.bat
      status.bat
      test.bat
      update.bat
      rollback.bat
      open_webui.bat
      package_source.bat
      config/targets.example.yaml
      src/cli/
      src/ssh/
      src/deploy/
      server/api/
      server/webui/
      server/templates/freeradius/
      server/templates/nginx/
      server/systemd/
      scripts/
      tools/
      tests/
      docs/
      build/reports/

設定檔只保留主機/帳號/金鑰路徑等非秘密資訊；密碼、NAS shared secret、私鑰不置於 Git、一般設定檔或日誌。

## 第一版驗收
- G1：Windows SSH/SFTP、host key 驗證、sudo/OS/port 檢查。
- G2：dry-run 無遠端設定變更；實際部署可重複執行；不破壞既有服務。
- G3：FreeRADIUS/Nginx/DB/API 正常，重開機後可用，HTTPS 憑證受信任。
- G4：允許與拒絕案例通過，未知 NAS 拒絕；radtest 僅驗證基礎 RADIUS。
- G5：eapol_test 驗證正確 EAP-TLS、無效/未受信任/過期憑證拒絕；實際 Switch/AP + 終端測試網路授權、拒絕及 VLAN（若啟用）。
- G6：WebUI 權限隔離、密鑰不明文顯示、稽核、設定驗證與失敗回復。
- G7：實驗室成功後才允許正式環境；保留獨立管理連線與救援手段，避免變更 802.1X 而鎖住 SSH。

## 參考
- https://www.freeradius.org/documentation/freeradius-server/3.2.8/tutorials/eap-tls.html
- https://www.freeradius.org/documentation/freeradius-server/3.2.8/tutorials/eap-peap.html
- https://wiki.freeradius.org/guide/WPA-Supplicant
- https://www.freeradius.org/radiusd/man/radtest.html
- https://documentation.ubuntu.com/security/security-features/network/firewall/

## 待確認
Ubuntu 版本/架構、SSH 登入方式、Switch/AP 型號、ARM 裝置是否具 802.1X supplicant、現有 CA 與憑證格式。此提案未驗證現有專案介面或實體設備。
