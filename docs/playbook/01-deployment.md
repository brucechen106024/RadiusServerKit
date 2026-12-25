# Windows 控制端部署到 Ubuntu

本頁的腳本與設定可以直接複製使用，不依賴任何其他檔案。範例服務叫 `myapp`，聽 `127.0.0.1:8080`，請換成你的名稱與埠。

## 專案配置

```text
deploy.bat          # Windows 上執行
.gitattributes
dist/
  VERSION           # 例如 1.0.0
  bin/myapp         # 在目標 OS 版本上編譯出的 Linux 執行檔
  common.sh
  install.sh
  manage.sh
```

### 檔案 `.gitattributes`

在 Windows 編輯的 shell 腳本若變成 CRLF，在 Linux 上會執行失敗。

```text
*.sh text eol=lf
*.bat text eol=crlf
```

## 一次性準備

### 1. 產生 SSH 金鑰並安裝到伺服器

在 Windows 的命令提示字元執行（把 `ubuntu@192.0.2.10` 換成你的帳號與主機）：

```bat
%SystemRoot%\System32\OpenSSH\ssh-keygen.exe -t ed25519 -f "%USERPROFILE%\.ssh\id_ed25519"
type "%USERPROFILE%\.ssh\id_ed25519.pub" | %SystemRoot%\System32\OpenSSH\ssh.exe ubuntu@192.0.2.10 "umask 077; mkdir -p ~/.ssh; cat >> ~/.ssh/authorized_keys"
```

### 2. 在伺服器主控台讀出主機指紋

不要透過網路讀，否則比對沒有意義。

```bash
ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub -E sha256
```

把 `SHA256:...` 那一段抄到 `deploy.bat` 的 `FP`。

## 部署腳本

### 檔案 `deploy.bat`

`.bat` 內只用 ASCII：UTF-8 的中文註解在 codepage 950 上會被當成指令執行。

```bat
@echo off
setlocal
pushd "%~dp0"
set "HOST=192.0.2.10"
set "PORT=22"
set "SSHUSER=ubuntu"
set "FP=SHA256:REPLACE_WITH_CONSOLE_FINGERPRINT"
rem Use the built-in OpenSSH. PATH may find the Git build first.
set "SSHDIR=%SystemRoot%\System32\OpenSSH"

rem Fetch the host key only: no authentication, so this connection always fails.
rem ssh-keyscan 9.5 cannot negotiate with Ubuntu 24.04, so use ssh itself.
del known_hosts_deploy 2>nul
"%SSHDIR%\ssh.exe" -o BatchMode=yes -o PreferredAuthentications=none -o HostKeyAlgorithms=ssh-ed25519 -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile=known_hosts_deploy -o GlobalKnownHostsFile=NUL -p %PORT% %SSHUSER%@%HOST% exit >nul 2>&1
if not exist known_hosts_deploy (echo BLOCKED: cannot read the SSH host key & goto :fail)
"%SSHDIR%\ssh-keygen.exe" -E sha256 -lf known_hosts_deploy | findstr /c:"%FP%" >nul
if errorlevel 1 (echo BLOCKED: host key fingerprint does not match & goto :fail)

set "OPTS=-o StrictHostKeyChecking=yes -o UserKnownHostsFile=known_hosts_deploy -o GlobalKnownHostsFile=NUL"

"%SystemRoot%\System32\tar.exe" -czf - -C dist . | "%SSHDIR%\ssh.exe" %OPTS% -p %PORT% %SSHUSER%@%HOST% "rm -rf ~/myapp-stage && mkdir -m 700 ~/myapp-stage && tar -xzf - -C ~/myapp-stage"
if errorlevel 1 (echo FAIL: upload & goto :fail)

rem -t lets sudo prompt for the password in this terminal.
"%SSHDIR%\ssh.exe" -t %OPTS% -p %PORT% %SSHUSER%@%HOST% "sudo bash ~/myapp-stage/install.sh ~/myapp-stage; rc=$?; rm -rf ~/myapp-stage; exit $rc"
if errorlevel 1 (echo FAIL: install & goto :fail)
del known_hosts_deploy
popd
exit /b 0
:fail
del known_hosts_deploy 2>nul
popd
exit /b 1
```

打包原始碼或成品時，排除含帳號與主機的本機設定：

```bat
tar -a -cf ..\product.zip --exclude=target.json --exclude=targets.json --exclude=known_hosts_deploy bin scripts docs config
```

## 伺服器端腳本

### 檔案 `common.sh`

安裝、回滾、修復共用同一套健康檢查。

```bash
APP=myapp
PORT=8080
BASE=/opt/$APP
ETC=/etc/$APP
UNIT_DIR=/etc/systemd/system
LOCK=/run/lock/$APP-deploy.lock

listeners(){ ss -H -ltn | awk '{print $4}'; }

# 0 = 正常；1 = 沒起來；2 = 對外監聽，已停用服務
healthy(){
  systemctl is-active "$APP" >/dev/null || return 1
  # 服務就緒前沒有埠可比對，要先等它出現。
  for _ in $(seq 30); do listeners | grep -q ":$PORT\$" && break; sleep 1; done
  listeners | grep -q ":$PORT\$" || { echo "FAIL: not listening on $PORT" >&2; return 1; }
  if listeners | grep ":$PORT\$" | grep -Evq '^(127[.]0[.]0[.]1|\[::1\]):'; then
    systemctl disable --now "$APP"
    echo "FAIL: non-loopback listener; $APP disabled" >&2
    return 2
  fi
}

# 重啟、檢查，通過才設為開機啟動
restart_checked(){
  systemctl restart "$APP" || return 1
  healthy || return $?
  systemctl enable "$APP"
}

take_lock(){
  exec 9>"$LOCK"
  flock -n 9 || { echo "another deployment is running" >&2; exit 2; }
}
```

### 檔案 `install.sh`

```bash
#!/usr/bin/env bash
set -Eeuo pipefail
umask 027
[[ $EUID == 0 ]] || { echo "root required" >&2; exit 1; }
SRC="$(realpath "${1:?release directory required}")"
. "$SRC/common.sh"

. /etc/os-release
[[ "$ID" == ubuntu && "$VERSION_ID" == 24.04 ]] || { echo "BLOCKED: unsupported OS $ID $VERSION_ID"; exit 2; }
[[ "$(uname -m)" == x86_64 ]] || { echo "BLOCKED: only x86_64 is supported"; exit 2; }
VER="$(cat "$SRC/VERSION")"
[[ "$VER" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "BLOCKED: bad VERSION"; exit 2; }
take_lock

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y iproute2
id "$APP" >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin "$APP"

# 每次部署一個新目錄，舊版本保留。
release="$BASE/releases/$VER-$(date +%Y%m%d%H%M%S)-$$"
mkdir -p "$release" "$ETC"
cp -a "$SRC/VERSION" "$SRC/bin" "$SRC/common.sh" "$SRC/manage.sh" "$release/"
chown -R root:root "$release"
chmod -R u=rwX,go=rX "$release"
chmod 755 "$BASE" "$BASE/releases" "$release" "$release/bin/$APP" "$ETC"

# 設定只在首次建立，更新時保留。
if [[ ! -f "$ETC/app.env" ]]; then printf 'LISTEN=127.0.0.1:%s\n' "$PORT" > "$ETC/app.env"; chmod 640 "$ETC/app.env"; fi

cat > "$UNIT_DIR/$APP.service" <<UNIT
[Unit]
Description=$APP
After=network.target
[Service]
User=$APP
Group=$APP
EnvironmentFile=$ETC/app.env
ExecStart=$BASE/current/bin/$APP
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
Restart=on-failure
[Install]
WantedBy=multi-user.target
UNIT

old="$(readlink -f "$BASE/current" || true)"
# 沒通過檢查的版本（首次安裝失敗、斷電）帶著標記，改用 previous。
if [[ -e "$old/.unverified" ]]; then
  old="$(readlink -f "$BASE/previous" || true)"
  if [[ -e "$old/.unverified" ]]; then old=""; fi
fi
has_old(){ [[ -n "$old" && -d "$old" && "$old" != "$BASE/current" ]]; }

installed=0 # 經由 signal 進入 EXIT trap 時，$? 不可靠。
on_exit(){
  if [[ $installed != 1 ]]; then
    if has_old; then
      ln -sfn "$old" "$BASE/current"
      systemctl restart "$APP" || true
    else
      systemctl stop "$APP" || true
    fi
  fi
}
trap on_exit EXIT

touch "$release/.unverified"
ln -sfn "$release" "$BASE/current"
systemctl daemon-reload
restart_checked || { echo "FAIL: check journalctl -u $APP" >&2; exit 1; }
rm -f "$release/.unverified"
# previous 是回滾目標，全部通過才更新。
if has_old; then ln -sfn "$old" "$BASE/previous"; fi
installed=1
echo "Installation completed."
```

### 檔案 `manage.sh`

```bash
#!/usr/bin/env bash
set -Eeuo pipefail
[[ $EUID == 0 ]] || { echo "root required" >&2; exit 1; }
. "$(dirname "$(readlink -f "$0")")/common.sh"
take_lock

# 只接受固定動作，不接受任意指令或路徑。
case "${1:-status}" in
status)
  systemctl is-active "$APP" || true
  cat "$BASE/current/VERSION" ;;
repair)
  restart_checked
  rm -f "$BASE/current/.unverified" ;;
rollback)
  old="$(readlink -f "$BASE/previous")"; current="$(readlink -f "$BASE/current")"
  [[ "$old" == "$BASE/releases/"* && "$old" != "$current" && ! -e "$old/.unverified" ]] || { echo "BLOCKED: no previous release"; exit 2; }
  ln -sfn "$old" "$BASE/current"
  result=0; restart_checked || result=$?
  if [[ $result == 0 ]]; then
    # 沒通過檢查的版本不能變成下一次的回滾目標。
    if [[ -e "$current/.unverified" ]]; then rm -f "$BASE/previous"; else ln -sfn "$current" "$BASE/previous"; fi
  else
    ln -sfn "$current" "$BASE/current"
    [[ $result == 2 ]] || systemctl restart "$APP" || true
    exit 1
  fi ;;
uninstall)
  systemctl disable --now "$APP"
  rm -f "$UNIT_DIR/$APP.service"
  systemctl daemon-reload
  echo "Service removed. Config and releases preserved." ;;
*)
  echo "usage: manage.sh status|repair|rollback|uninstall"; exit 2 ;;
esac
```

日常操作（在伺服器上，或透過 `ssh -t`）：

```bash
sudo bash /opt/myapp/current/manage.sh status
sudo bash /opt/myapp/current/manage.sh rollback
```

## 加上 HTTPS 反向代理（nginx）

管理介面只綁 loopback，經 SSH tunnel 存取。

```bash
sudo apt-get install -y nginx apache2-utils openssl
sudo install -d -m 755 /etc/myapp
sudo openssl req -x509 -newkey rsa:3072 -nodes -days 365 -subj /CN=myapp \
  -addext 'subjectAltName=DNS:myapp,DNS:localhost,IP:127.0.0.1' \
  -keyout /etc/myapp/web.key -out /etc/myapp/web.pem
sudo chmod 600 /etc/myapp/web.key
sudo htpasswd -c -B /etc/myapp/web.htpasswd admin      # 密碼在提示時輸入
sudo chown root:www-data /etc/myapp/web.htpasswd
sudo chmod 640 /etc/myapp/web.htpasswd
```

`/etc/nginx/conf.d/myapp.conf`：

```nginx
server {
    listen 127.0.0.1:443 ssl;
    server_name myapp;
    ssl_certificate     /etc/myapp/web.pem;
    ssl_certificate_key /etc/myapp/web.key;
    ssl_protocols TLSv1.2 TLSv1.3;
    auth_basic "myapp";
    auth_basic_user_file /etc/myapp/web.htpasswd;
    add_header X-Content-Type-Options nosniff always;
    add_header Referrer-Policy no-referrer always;
    location / { proxy_pass http://127.0.0.1:8080; }
}
```

```bash
sudo rm -f /etc/nginx/sites-enabled/default   # 預設站台會對外聽 80
sudo nginx -t && sudo systemctl reload nginx
ss -H -ltn | awk '{print $4}'                 # 確認沒有非預期的對外監聽
```

在 Windows 開 tunnel 後瀏覽 `https://localhost:8443`（先核對憑證指紋）：

```bat
ssh -L 8443:127.0.0.1:443 ubuntu@192.0.2.10
```

```bash
openssl x509 -in /etc/myapp/web.pem -noout -fingerprint -sha256
```

## 安裝套件時不要讓服務自動啟動

Ubuntu 套件安裝完會用預設設定啟動服務。安裝期間暫時擋掉：

```bash
[[ ! -e /usr/sbin/policy-rc.d ]] || { echo "policy-rc.d exists"; exit 2; }
trap 'rm -f /usr/sbin/policy-rc.d' EXIT
printf '#!/bin/sh\nexit 101\n' > /usr/sbin/policy-rc.d
chmod 755 /usr/sbin/policy-rc.d
apt-get install -y nginx
rm -f /usr/sbin/policy-rc.d
```

專用主機的首次安裝，可以先拒絕已有同類服務或埠被占用的機器：

```bash
if dpkg-query -W -f='${Status}\n' nginx 2>/dev/null | grep -q 'install ok installed'; then echo "BLOCKED: nginx already installed"; exit 2; fi
if ss -H -lntu | awk '{print $5}' | grep -Eq ':(443|8080)$'; then echo "BLOCKED: port occupied"; exit 2; fi
```

## Linux 程式在哪裡編譯

在與部署目標相同的 OS 版本上原生編譯，避開 glibc 版本不合。以 Rust 為例：

```bash
sudo apt-get install -y build-essential pkg-config libssl-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o rustup-init.sh
less rustup-init.sh && sh rustup-init.sh
cargo build --locked --release
sha256sum target/release/myapp      # 下載回 Windows 後比對
```

```bat
certutil -hashfile dist\bin\myapp SHA256
```
