# RadiusServerKit — IEEE 802.1X Virtual Test Lab
日期：2026-12-24
狀態：新增設計需求，未實作、未驗收

## 技術摘要
將原本的 RADIUS 部署平台擴展為一台 Headless Ubuntu 即可執行的 802.1X 虛擬驗證平台。Windows 透過 SSH 控制部署和測試，Ubuntu 使用真實 FreeRADIUS、hostapd、wpa_supplicant、Linux 虛擬網路及封包工具。無需實體 Switch/AP 即可驗證協定、認證政策及受控網路流量。不能用軟體驗收替代特定廠牌硬體相容性或實體終端測試。

## 三個驗證層
- Direct：radclient、eapol_test 直接與 FreeRADIUS 交互。驗證 RADIUS 和 EAP，但不驗證真實 EAPOL L2 及受控資料平面。
- Wired：hostapd 的 wired authenticator，wpa_supplicant wired supplicant，veth、namespace、bridge；擷取 EAPOL 與 RADIUS 封包。hostapd wired 不控制資料平面，必須加入權限有限的 event controller，依受信任的認證事件改變 bridge/nftables per-port/per-session 規則。
- Wireless：mac80211_hwsim + hostapd + wpa_supplicant；依 kernel、編譯選項與版本檢查 WPA2/WPA3-Enterprise、PMF、重連。缺少虛擬核心模組時標記 BLOCKED，不假造結果。

## 全功能支援範圍
1. RADIUS AAA：Access-Request/Challenge/Accept/Reject、Accounting Start/Interim/Stop、session、timeout/retry、NAS secret/source 驗證、CoA/Disconnect ACK/NAK（須虛擬 NAS 支援並驗證實際行為）。
2. EAP：TLS、PEAP/MSCHAPv2、TTLS/PAP/MSCHAPv2 優先。FAST、PWD、GTC、TEAP、SIM/AKA 等須依實際 server/supplicant build 與必要後端 capability matrix 決定；不保證任意 EAP 方法皆在同一套件版本可用。舊弱方法只供隔離相容性負向測試，正式預設禁用。
3. PKI：雙向驗證、信任鏈、伺服器名稱、適當 EKU、有效期、撤銷、錯誤金鑰與 CA、拒絕未授權身分；測試撤銷策略實際生效。
4. 802.1X L2：EAPOL Start/Identity/Exchange/Success/Failure、Logoff、reauthentication、timeout、重連、無 supplicant；對應正/負案例。
5. NAC/資料平面：未認證阻擋、Accept 後授權、Reject/Logoff/超時/Disconnect 收回；動態 VLAN、隔離 VLAN、Session-Timeout、ACL 行為、跨 VLAN 隔離；檢查實際封包連通性，不只核對 RADIUS 屬性。MAB 為額外相容功能，不等於 802.1X，且不作強認證。
6. Wi-Fi：WPA2/WPA3-Enterprise、PMF 等依能力確認；模擬不驗證實際 RF、硬體效能和廠商韌體。
7. 相鄰功能：RadSec、LDAP/AD、MACsec 視需求與能力獨立驗收，不宣稱屬 802.1X 本身。

## 虛擬網路安全隔離
- 每次測試使用專屬 namespace、veth、控制 socket、測試資料與獨立 CA/憑證。禁止把實體管理 NIC 加入測試 bridge 或改動主機預設路由/SSH 防火牆。
- 實驗室預設不連外網；使用隔離測試 HTTP/ICMP 服務量測資料平面。Fail-closed，未知事件、RADIUS timeout、controller 異常時撤銷授權。
- Use run ID + resource registry；只移除本次建立的資源。每次退出/取消/恢復均清理，重大操作 preview/apply；使用專用服務和固定命令 allowlist，非任意 root shell。
- 測試秘密、私鑰、口令、RADIUS shared secret 不出現在 UI/API 回傳、一般日誌或報告；封包檔敏感，限制存取、保留期限。

## WebUI Test Lab
- Topology：建立/刪除 lab，選擇 Direct/Wired/Wireless，設定虛擬 NAS、port、clients、VLAN。
- Scenarios：選擇 EAP、有效與無效帳號/憑證、NAS、重認證、撤銷、CoA、Accounting、VLAN、timeout。
- Live Test：每個 client 狀態、執行進度、RADIUS/EAPOL 時序摘要及受控資料平面結果。
- Reports：每 case 的 PASS/FAIL/BLOCKED/SKIPPED、期望/實際、證據檔、版本、耗時；未執行不得標 PASS。

## 預定 CLI（尚未實作）
    radius lab preflight
    radius lab create --mode wired
    radius lab test --suite all
    radius lab report
    radius lab destroy

## 驗收閘門
- V1：能力檢查及隔離，管理 SSH 不受影響。
- V2：RADIUS/EAP 直接測試，正反例完整。
- V3：真實 EAPOL 封包及 hostapd authenticator 狀態機。
- V4：未認證封鎖、認證成功開放、撤銷後重新封鎖；動態 VLAN/跨 VLAN 實際封包測試。
- V5：AAA Accounting、會話關聯、CoA/Disconnect 真實狀態與 ACK/NAK。
- V6：憑證錯誤/過期/撤銷/名稱錯誤拒絕。
- V7：無線模擬（能力可用才執行），WPA2/WPA3 與 PMF 測試。
- V8：多 client、服務重啟、RADIUS timeout、fail-closed、清理與可重複性。
- V9：實體廠牌 Switch/AP、Windows/ARM/IoT 真機相容性；不阻止免硬體的實驗室開發，但正式硬體驗收不得用虛擬結果替代。
- 一般 Ubuntu 可能缺少 hwsim 或 CAP_NET_ADMIN；不能以 BLOCKED/SKIPPED 冒充 PASS。正式支援矩陣以每項實測結果為準。

## 官方/上游參考
- https://kernel.googlesource.com/pub/scm/network/wireless/iwd/+/master/doc/8021x-wired-testing.txt
- https://wireless.docs.kernel.org/en/latest/en/users/drivers/mac80211_hwsim.html
- https://docs.redhat.com/en/documentation/red_hat_enterprise_linux/8/epub/configuring_and_managing_networking/configuring-and-managing-networking.epub
- https://wiki.freeradius.org/config/Radclient
- https://wiki.freeradius.org/features/EAP
