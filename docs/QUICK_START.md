# RadiusServerKit 快速上手

適用版本：0.2.0-alpha.1（Alpha，尚未可用於正式環境）。控制端是 Windows，伺服器是 Ubuntu 24.04 x86_64。

## 先知道目前能做什麼

| 可以 | 還不行 |
|---|---|
| 一鍵部署 FreeRADIUS、nginx、MariaDB 與管理網頁 | 讓實體交換器或 AP 連上來認證（RADIUS 只聽本機） |
| 用瀏覽器看狀態、修復服務、跑認證測試、回到上一版 | 在網頁上解除安裝、部署、更新、改密碼、多帳號 |
| 在伺服器內跑直接認證與有線 802.1X 實驗，看報告 | 管理使用者、NAS、群組、計費 |
| 查看服務狀態、修復、回復版本、移除服務 | 無線實驗、VLAN、CoA |

伺服器有兩種模式。**第一次使用請用一般模式**，安裝時不用加任何參數就是它。

| | 一般模式（新安裝的預設） | 開發者模式 |
|---|---|---|
| 怎麼開網頁 | 私有網段裡的電腦直接開 `https://伺服器IP` | 只能經 SSH 通道 |
| 網頁能做什麼 | 狀態、報告、四個維護操作 | 只能查看 |
| 看哪裡 | 第 3、4 節 | 第 5 節 |

下文的 `伺服器IP`、`帳號`、`指紋` 換成你自己的值。指令在專案根目錄的「命令提示字元」執行；PowerShell 要在前面加 `.\`。

## 1. 準備

**伺服器（Ubuntu 24.04）**

- 能用密碼 SSH 登入，帳號有 `sudo` 權限，可以連到套件庫。
- 接下來需要三個值：**帳號、IP、SSH 指紋**。照下面的步驟取得。

#### 取得帳號、IP、指紋

**步驟 1：打開伺服器的主控台。** 也就是直接坐在那台機器前的畫面：虛擬機就打開 VMware（或 Hyper-V、VirtualBox）裡該虛擬機的視窗，用你安裝 Ubuntu 時建立的帳號密碼登入。桌面版再按 `Ctrl+Alt+T` 開終端機。

**步驟 2：在主控台依序輸入**

```bash
whoami
hostname -I
sudo ssh-keygen -E sha256 -lf /etc/ssh/ssh_host_ed25519_key.pub
```

| 指令 | 看到的內容（範例） | 要記下的部分 |
|---|---|---|
| `whoami` | `alice` | 帳號：整個字 |
| `hostname -I` | `192.168.1.20` | IP：有多個時，選和你的 Windows 同網段的那個 |
| `sudo ssh-keygen …` | `256 SHA256:AbC123…（共 43 個字）… root@ubuntu (ED25519)` | 指紋：從 `SHA256:` 開始，到下一個空白之前 |

`sudo` 會要求輸入密碼，打字時畫面不顯示是正常的。

如果第三個指令說找不到檔案，或之後 Windows 連不上，代表還沒裝 SSH 服務：

```bash
sudo apt update
sudo apt install -y openssh-server
```

**步驟 3：在 Windows 取得可以複製的指紋。** 主控台的文字通常不能直接複製，43 個字手打很容易錯。在 Windows 命令提示字元執行（換成剛才的 IP）：

```bat
ssh-keyscan -t ed25519 192.168.1.20 | ssh-keygen -lf -
```

沒有任何輸出時，改用：

```bat
ssh -v -o BatchMode=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile=NUL nobody@192.168.1.20 exit 2>&1 | findstr /C:"Server host key"
```

（第二個指令會登入失敗，這是預期的，只是為了讓它印出指紋。）

**步驟 4：比對。** Windows 上的指紋必須和主控台顯示的**完全相同**。相同就複製 Windows 的那一串使用；不同就停下來，代表連到的不是你的伺服器（常見原因是 IP 打錯）。

不要跳過主控台那一步：只用 Windows 查到的值，無法確認對方就是你的機器。

還原虛擬機快照後指紋不變；重灌系統後會變，要重新查一次。

**Windows**

- 要有「OpenSSH 用戶端」選用功能。
- 要有 `bin\windows\radiusctl.exe` 和 `bin\linux\x86_64\`。沒有的話看最後一節「自己編譯」。

## 2. 設定參數

**不需要編輯任何設定檔。** `config\` 底下的檔案產品不會讀取，連線資料用指令參數帶入一次：

| 參數 | 說明 | 必填 |
|---|---|---|
| `--host` | 伺服器 IP 或主機名稱 | 是 |
| `--username` | SSH 帳號 | 是 |
| `--fingerprint` | 上一步查到的指紋，以 `SHA256:` 開頭 | 是 |
| `--port` | SSH 埠，預設 22 | 否 |
| `--general` / `--developer` | 指定模式，只用於 `provision`、`deploy`、`update`，見第 5 節 | 否 |

程式會記在 `%LOCALAPPDATA%\RadiusServerKit\`，並產生一把只用於這台伺服器的 SSH 金鑰。

## 3. 一鍵安裝（一般模式）

第一次：

```bat
provision.bat --confirm --host 伺服器IP --username 帳號 --fingerprint SHA256:指紋
```

之後（包括把虛擬機還原快照以後）：

```bat
provision.bat --confirm
```

- `sudo password:` 輸入一次，畫面不會顯示字元。
- 伺服器還不認得金鑰時，OpenSSH 會另外詢問 SSH 登入密碼。
- 依序執行 `enroll`、`check`、`deploy`、`status`、`lab-setup`、`lab-preflight`、`test`、`status`。
- 看到 `Installed and tested.` 就完成了。任何一步失敗會停下來，並列出沒執行的步驟；排除原因後重跑同一個指令。
- 第一次通常幾分鐘；套件鏡像慢時可能超過十分鐘。剛開機的 Ubuntu 在背景更新時，程式會等套件鎖。

**安裝完成後，視窗最後幾行告訴你怎麼開網頁，請記下來：**

```text
Web page: https://伺服器IP (from a computer on the same private network)
Sign in as: admin
The browser warns about the certificate the first time: the server made its own.
Initial password (shown only this once): （一長串英數字）
```

初始密碼只在**首次安裝**、而且輸出是終端機視窗（沒有導向檔案或管線）時顯示這一次。沒看到或沒記下來，在伺服器主控台查：

```bash
sudo cat /etc/radiusserverkit/admin-initial-password
```

**原本就裝過本產品的伺服器**（還沒有模式設定的舊安裝），重新部署後仍是開發者模式，不會自己開放網路。要改成一般模式：

```bat
provision.bat --confirm --general
```

**正式主機不想裝實驗工具時**，不要用 `provision.bat`，改成：

```bat
connect.bat --host 伺服器IP --username 帳號 --fingerprint SHA256:指紋
deploy.bat --confirm --interactive
status.bat
```

首次安裝時，`deploy` 可能詢問 sudo 密碼兩次：一次安裝，一次讀取初始密碼來顯示。

## 4. 用瀏覽器操作（一般模式）

**步驟 1：開網頁。** 在和伺服器同一個私有網路的電腦上，瀏覽器輸入 `https://伺服器IP`。

- 只接受 `10.x.x.x`、`172.16–31.x.x`、`192.168.x.x` 這些私有網段（和伺服器本機）。其他來源看到 `403 Forbidden`，部分 VPN 的網段也在此列。
- 只支援 IPv4。
- 開不到時，確認伺服器或網路上的防火牆有放行 TCP 443；本產品不會替你設定防火牆。

**步驟 2：處理憑證警告。** 憑證是伺服器自己簽的，瀏覽器一定會警告。在伺服器主控台查指紋，和瀏覽器顯示的憑證 SHA-256 指紋比對，一樣才繼續：

```bash
sudo openssl x509 -in /etc/radiusserverkit/web.pem -noout -fingerprint -sha256
```

**步驟 3：登入。** 帳號 `admin`，密碼是上一節的初始密碼。同一台電腦連續錯 5 次會鎖 15 分鐘。

**步驟 4：操作。** 頁面上方是服務狀態（正常是四個 `active`），下面的「維護」有四個按鈕：

| 按鈕 | 作用 |
|---|---|
| 修復服務 | 重啟服務並檢查監聽範圍 |
| 執行認證測試 | 跑直接認證與有線 802.1X 實驗，結果列在 Test runs |
| 安裝測試工具 | 安裝實驗需要的套件（用 `provision` 安裝的已經裝好） |
| 回到上一版 | 換回上一個版本的程式，會再跳一次確認 |

- 先勾選 **我確認要執行這個操作**，按鈕才能按。每次操作後要重新勾選。
- 一次只能跑一個操作。結果顯示「成功」或「失敗」和輸出，重新整理頁面後仍看得到最後一次結果。
- 缺少測試工具時「執行認證測試」不能按，先按「安裝測試工具」。
- 修復或回版會重啟網頁服務，畫面出現「重新連線中…」時等它恢復。

誰在什麼時候按了什麼，記在伺服器上：

```bash
sudo cat /var/log/radiusserverkit-admin.log
```

### 改密碼

網頁上不能改密碼。在伺服器主控台執行（一定要加 `-B`，否則無法登入），改完刪掉初始密碼檔：

```bash
sudo htpasswd -B /etc/radiusserverkit/web.htpasswd admin
sudo rm /etc/radiusserverkit/admin-initial-password
```

重新安裝（例如還原快照）後，憑證和密碼都會換新。

## 5. 開發者模式（SSH 通道與命令列）

網頁只聽伺服器本機，只能查看；變更都用 Windows 的本地網頁或命令列做。

### 切換模式

```bat
deploy.bat --confirm --interactive --developer
deploy.bat --confirm --interactive --general
```

不加這兩個參數時，已安裝的伺服器維持原來的模式。第一次安裝就要開發者模式：`provision.bat --confirm --developer`（加上第 3 節的主機參數）。

### 伺服器網頁（SSH 通道）

**步驟 1：開通道**（視窗保持開著，`Ctrl+C` 結束）

```bat
radius.bat tunnel
```

本機的 8443 被占用時：`radius.bat tunnel --local-port 9443`。

**步驟 2：開瀏覽器** `https://localhost:8443`。先照第 4 節步驟 2 核對憑證指紋。

**步驟 3：登入。** 帳號是 `admin`，密碼的查法和改法同上。

畫面顯示服務狀態、實驗工具是否齊全、測試報告。

### 本地網頁（在 Windows 上操作伺服器）

```bat
open_webui.bat
```

視窗會印出 `http://127.0.0.1:埠號/` 並打開瀏覽器。**這個命令視窗要保持開著**，關掉網頁就失效。只有本機能連。

1. 先確認畫面上 **SSH target** 的主機和指紋是你要的那台。
2. 在 **Action** 選操作。
3. 需要 `sudo` 的操作，填 **sudo password**（用完即丟，不儲存）。
4. 勾選 **I have reviewed the target and authorize this operation.**（唯讀操作不需要）。
5. 按 **Run operation**，在 **Operation output** 看結果。一次只能跑一個操作。

| 操作 | 作用 | sudo | 勾選確認 |
|---|---|---|---|
| `check` | 查看伺服器系統與監聽埠 | 否 | 否 |
| `status` | 服務健康狀態，正常是 `Health: PASS` | 否 | 否 |
| `deploy` / `update` | 安裝或更新產品 | 是 | 是 |
| `lab-preflight` | 檢查實驗工具是否齊全 | 是 | 否 |
| `lab-setup` | 安裝缺少的實驗工具 | 是 | 是 |
| `lab-direct` / `lab-wired` | 直接認證／有線 802.1X 實驗 | 是 | 是 |
| `test` | 上面兩個實驗一起跑 | 是 | 是 |
| `report` | 列出測試報告 | 是 | 否 |
| `repair` | 重啟服務並檢查監聽範圍 | 是 | 是 |
| `rollback` | 回到上一個版本的程式 | 是 | 是 |
| `uninstall` | 移除服務；保留資料、設定與套件 | 是 | 是 |
| `build-linux` | 在編譯主機上編譯 Linux 程式 | 否 | 是 |

`lab-wired-keep` 是保留實驗證據的版本。`lab-wireless`、`lab-clean`、`reset` 目前會回報 `BLOCKED`。

第一次連線（`connect`、`provision`）只能用命令列，做完回網頁按 **Refresh**。

同樣的操作也能用命令列，例如 `status.bat`、`test.bat --confirm --interactive`、`radius.bat report --interactive`。

## 6. 常見問題

| 訊息 | 處理 |
|---|---|
| `sudo authentication failed` | sudo 密碼錯誤 |
| `sudo needs a password` | 命令列加 `--interactive`，或在網頁填密碼 |
| 指紋不符 | 不要略過。回伺服器主控台重新查指紋，確認連的是對的機器 |
| `Explicit confirmation required` | 命令列加 `--confirm` |
| `existing service packages detected` | 伺服器已裝有 FreeRADIUS、nginx 或 MariaDB；請用乾淨的 Ubuntu |
| `Profile changed. Refresh and review it` | 重新登記過主機，按 **Refresh** |
| `remote state unknown` | 連線中斷或逾時，伺服器上可能還在執行。等一下再跑 `status` |
| 瀏覽器顯示 `403 Forbidden` | 你的電腦不在允許的私有網段。換一台同網段的電腦，或用第 5 節的 SSH 通道 |
| 網頁說「登入失敗次數過多」 | 等 15 分鐘後重新整理頁面 |
| `BLOCKED: the previous release has no web sign-in` | 上一版沒有網頁登入功能。到伺服器主控台執行 `sudo bash /opt/radiusserverkit/current/scripts/manage.sh rollback`；回版後變成開發者模式 |
| `WARNING: the web certificate does not name …` | 伺服器 IP 換過。重新部署會換掉本產品產生的憑證，瀏覽器要重新信任 |

## 7. 自己編譯

需要 Windows 的 Rust（MSVC）與 Visual Studio Build Tools，以及一台 Ubuntu 24.04 編譯主機（裝好 `build-essential` 和 Rust；可以就是部署用的那台）。

```bat
bootstrap.bat
build_release.bat
radius.bat connect --build-host --host 編譯主機IP --username 帳號 --fingerprint SHA256:指紋
build_release.bat --all
```

改過原始碼後要重跑 `build_release.bat --all`，否則部署會因為檔案和原始碼不一致而拒絕。

## 8. 指令速查（可直接貼上）

開發與驗收時實際用過的指令。自動化時由腳本提供密碼的地方，這裡改成由你輸入。

**先設定一次**（命令提示字元；換成你的值，怎麼取得見第 1 節。指紋整串貼上，例如 `set RSK_FP=SHA256:AbC123…`，不要保留「指紋」兩個字）

```bat
set RSK_HOST=伺服器IP
set RSK_USER=帳號
set RSK_FP=SHA256:指紋
```

**部署**

```bat
provision.bat --confirm --host %RSK_HOST% --username %RSK_USER% --fingerprint %RSK_FP%
provision.bat --confirm
deploy.bat --confirm --interactive
deploy.bat --confirm --interactive --general
deploy.bat --confirm --interactive --developer
```

**檢查與測試**

```bat
radius.bat verify-release
status.bat
radius.bat check
radius.bat lab-preflight --interactive
radius.bat lab-setup --confirm --interactive
test.bat --confirm --interactive
radius.bat report --interactive
radius.bat repair --confirm --interactive
```

**不在終端機輸入密碼**（PowerShell，跳出視窗詢問；不要把密碼寫在指令裡）

```powershell
(Get-Credential -UserName 帳號 -Message sudo).GetNetworkCredential().Password | .\radius.bat deploy --confirm --sudo-password-stdin
```

**登入伺服器查看**

```bat
ssh -t %RSK_USER%@%RSK_HOST%
```

登入後可直接貼上：

```bash
systemctl is-active rsk-radius rsk-web rsk-nginx mariadb     # 四個 active
systemctl is-active rsk-admin                                # 一般模式才有，應為 active
systemctl is-enabled rsk-radius rsk-web rsk-nginx mariadb    # 四個 enabled
ss -lntu                                                     # 除了 SSH，只聽本機；一般模式另有 0.0.0.0:443
curl -sk -o /dev/null -w "%{http_code}\n" https://127.0.0.1/  # 未登入應為 401
curl -sk -u admin -o /dev/null -w "%{http_code}\n" https://127.0.0.1/   # 輸入網頁密碼，應為 200
ls -d /tmp/rsk-* ; ip netns list                             # 應沒有殘留
ls /usr/sbin/policy-rc.d                                     # 應回報不存在
sudo cat /etc/radiusserverkit/admin-initial-password
sudo openssl x509 -in /etc/radiusserverkit/web.pem -noout -fingerprint -sha256
sudo journalctl -u rsk-radius -u rsk-web -u rsk-nginx -u rsk-admin -n 50 --no-pager
```

部署卡在套件安裝時，查是誰佔著鎖（沒有輸出代表沒人佔用）：

```bash
sudo fuser -v /var/lib/dpkg/lock-frontend /var/lib/apt/lists/lock
```

**開網頁**

```bat
open_webui.bat
radius.bat tunnel
radius.bat tunnel --local-port 9443
```

**開發與打包**

```bat
build_release.bat --all
verify.bat
verify.bat --browser
package_source.bat
package_product.bat
```

`verify.bat` 需要 Node.js；`--browser` 另需 Playwright 與 Chromium（裝在版本庫以外，不是產品執行環境）：

```bat
npm install --prefix %TEMP%\rsk-pw playwright@1
npx --prefix %TEMP%\rsk-pw playwright install chromium
set NODE_PATH=%TEMP%\rsk-pw\node_modules
verify.bat --browser
```

Ubuntu 編譯主機上，在原始碼目錄：

```bash
cargo test --locked --workspace
bash tests/shell/run.sh
bash tests/test_manage_dispatch.sh
```

## 更多

- 已驗證與未驗證的項目、已知限制：[VALIDATION.md](VALIDATION.md)
- 完整說明：[../README.md](../README.md)
