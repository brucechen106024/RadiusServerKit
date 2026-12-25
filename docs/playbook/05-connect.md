# 從 Windows 控制端連線到 Ubuntu 伺服器

指令在 repo 根目錄的 PowerShell 執行。`<HOST>`、`<USER>`、`<FINGERPRINT>`、`<PROFILE_DIR>` 換成自己的值。

## 1. 取得主機指紋

在伺服器的主控台（實體或 VM 視窗）執行，不要透過網路讀：

```bash
sudo ssh-keygen -E sha256 -lf /etc/ssh/ssh_host_ed25519_key.pub
```

## 2. 註冊（首次連線）

```powershell
.\bin\windows\radiusctl.exe connect --host <HOST> --username <USER> --fingerprint <FINGERPRINT>
```

在提示時輸入 SSH 密碼。註冊會核對指紋、建立這台主機專用的金鑰、安裝公鑰，之後不再需要 SSH 密碼。建置主機另外加 `--build-host`。

VM 還原快照後，若出現 `Permission denied (publickey,password)`，是公鑰跟著不見了，重跑這一步即可。指紋不同代表不是同一套系統，回到第 1 步核對。

一次完成註冊、部署和測試（任一步失敗就停）：

```powershell
.\provision.bat --confirm --host <HOST> --username <USER> --fingerprint <FINGERPRINT>
```

註冊過的主機（包括還原快照之後）只要 `.\provision.bat --confirm`。沒有主控台時，先照 4.1 設定 `SSH_ASKPASS`，再把 sudo 密碼用管線交給它，加上 `--sudo-password-stdin`。

## 3. 日常操作

```powershell
.\bin\windows\radiusctl.exe status
.\bin\windows\radiusctl.exe check
.\bin\windows\radiusctl.exe deploy --confirm --interactive    # 主控台詢問 sudo 密碼
.\bin\windows\radiusctl.exe tunnel                            # 然後開 https://localhost:8443
```

## 4. 沒有主控台時（自動化、AI 代理）

`ssh` 和 sudo 的密碼提示需要主控台。做法是先由本人把密碼存成 Windows 加密的認證檔，只有同一台電腦的同一個帳號能解開。密碼不寫成明文，不放進指令列或環境變數。

本人在自己的終端機執行一次：

```powershell
Get-Credential -UserName <USER> -Message server | Export-Clixml "$env:USERPROFILE\lab-cred.xml"
```

### 4.1 SSH 密碼（只有註冊需要）

OpenSSH 可以改向一支程式要密碼（`SSH_ASKPASS`）：

```powershell
$ask = Join-Path $env:TEMP ([IO.Path]::GetRandomFileName() + '.cmd')
Set-Content $ask '@powershell -NoProfile -Command "(Import-Clixml $env:CRED_FILE).GetNetworkCredential().Password"' -Encoding ascii
$env:CRED_FILE = "$env:USERPROFILE\lab-cred.xml"
$env:SSH_ASKPASS = $ask
$env:SSH_ASKPASS_REQUIRE = 'force'

.\bin\windows\radiusctl.exe connect --host <HOST> --username <USER> --fingerprint <FINGERPRINT>

Remove-Item $ask
$env:CRED_FILE = $env:SSH_ASKPASS = $env:SSH_ASKPASS_REQUIRE = $null
```

### 4.2 sudo 密碼

需要 sudo 的操作從標準輸入讀密碼：

```powershell
(Import-Clixml "$env:USERPROFILE\lab-cred.xml").GetNetworkCredential().Password |
  .\bin\windows\radiusctl.exe deploy --confirm --sudo-password-stdin
```

## 5. 直接用 ssh 查伺服器

註冊產生的金鑰和已核對的主機金鑰放在 `%LOCALAPPDATA%\RadiusServerKit\ssh\` 下，每台主機一個目錄：

```powershell
Get-ChildItem "$env:LOCALAPPDATA\RadiusServerKit\ssh"    # 挑出 <PROFILE_DIR>
$dir = "$env:LOCALAPPDATA\RadiusServerKit\ssh\<PROFILE_DIR>"
$ssh = "$env:SystemRoot\System32\OpenSSH\ssh.exe"
$opt = @('-i', "$dir\id_ed25519", '-o', 'IdentitiesOnly=yes', '-o', 'BatchMode=yes',
         '-o', 'StrictHostKeyChecking=yes', '-o', "UserKnownHostsFile=$dir\known_hosts")

& $ssh @opt <USER>@<HOST> "systemctl is-active rsk-radius rsk-web rsk-nginx"
```

需要 root 時，密碼走標準輸入。Windows PowerShell 的管線會在行尾多送一個 CR，要在伺服器端去掉，否則 sudo 會回報密碼錯誤：

```powershell
(Import-Clixml "$env:USERPROFILE\lab-cred.xml").GetNetworkCredential().Password |
  & $ssh -T @opt <USER>@<HOST> "tr -d '\r' | sudo -S -k -p '' id -un"
```

`-k` 讓 sudo 不用快取授權，錯的密碼才不會看似成功。

## 用完之後

```powershell
Remove-Item "$env:USERPROFILE\lab-cred.xml"
```

主機位址、帳號、指紋、密碼和金鑰都不要寫進版本庫、文件或回報。
