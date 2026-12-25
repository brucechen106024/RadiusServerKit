# Windows 控制端部署到 Ubuntu

本專案的實作見 [scripts/install.sh](../../scripts/install.sh)、[scripts/manage.sh](../../scripts/manage.sh)、[crates/rsk-ssh/src/lib.rs](../../crates/rsk-ssh/src/lib.rs)。

## 架構

```text
Windows（控制、建置 Windows 程式）
   │  OpenSSH / SFTP
   ▼
Ubuntu 24.04 x86_64（編譯 Linux 程式，同時是部署目標）
```

- Linux 程式在目標系統版本上原生編譯，避開跨編譯與 glibc 版本不合。
- 只宣告支援實際測過的 OS 版本與 CPU 架構，其他一律在腳本開頭擋下：

```bash
. /etc/os-release
[[ "$ID" == ubuntu && "$VERSION_ID" == 24.04 ]] || { echo "BLOCKED: unsupported"; exit 2; }
[[ "$(uname -m)" == x86_64 ]] || { echo "BLOCKED: only x86_64"; exit 2; }
```

## SSH

- 呼叫系統的 OpenSSH，不自己實作協定。
- Windows 上固定用 `%SystemRoot%\System32\OpenSSH\`。從 `PATH` 找可能拿到 Git 附的版本，引號解析不同。找不到就報錯，不要退回 `PATH`。`ssh`、`sftp`、`ssh-keygen`、`ssh-keyscan` 四個都要一致。
- Host key 用**帶外指紋**釘選：由人在伺服器主控台讀出 SHA256 指紋填入設定，程式只接受相符的金鑰。不要用「第一次連線就信任」。

```bash
# 在伺服器主控台執行
ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub -E sha256
```

- 「讀不到 host key」和「指紋不符」要給不同的錯誤訊息。

## Windows 建置

```bat
build_release.bat --all
```

- `Cargo.lock` 存在時一律 `--locked`。
- 腳本開頭檢查必要工具是否在 `PATH`，缺少就以 `BLOCKED` 結束並說明要裝什麼。
- 打包時排除本機設定：

```bat
tar --exclude=target.json --exclude=targets.json -a -cf ...
```

打包清單包含整個 `config/` 或 `docs/` 目錄時尤其要檢查：裡面的東西都會發出去。

## 安裝腳本的順序

1. `set -Eeuo pipefail`、`umask 027`，要求 root。
2. 檢查 OS、架構、版本字串。
3. `flock` 鎖住，避免兩個部署同時跑。
4. 首次安裝只接受**專用主機**：已有同類服務套件或埠被占用就拒絕，不覆蓋別人的設定。
5. 首次安裝時放 `/usr/sbin/policy-rc.d`（回傳 101），避免 apt 用預設設定把服務跑起來；裝完立刻移除，並用 `trap` 保證移除。
6. 停用發行版自帶的 unit，改用自己的 unit 名稱（本專案是 `rsk-*`）。
7. 複製到新的 release 目錄。
8. 設定、金鑰、憑證**只在首次初始化**，更新時保留。
9. 先驗設定（`freeradius -XC`、`nginx -t`），再切換 symlink。
10. 啟動、健康檢查，通過後才更新 `previous`。

## Release 模型

```text
/opt/<app>/releases/<版本>-<時間>-<pid>/
/opt/<app>/current   -> 正在使用的版本
/opt/<app>/previous  -> 最後一個通過檢查的版本（回滾目標）
```

切換前先標記，通過才移除：

```bash
touch "$release/.unverified"
ln -sfn "$release" "$BASE/current"
# ...啟動與健康檢查...
rm -f "$release/.unverified"
ln -sfn "$old" "$BASE/previous"
installed=1
```

- 首次安裝失敗、斷電、中斷後，`current` 可能指向壞版本。下次部署看到標記，要改以 `previous` 為原版本；兩個都有標記就視為沒有原版本。
- 失敗時用 `EXIT` trap 還原。用自己的旗標判斷成敗，不要靠 `$?`（經由 signal 進入 trap 時不可靠）：

```bash
installed=0
on_exit(){
  if [[ $installed != 1 ]] && has_old; then
    ln -sfn "$old" "$BASE/current"
    systemctl restart "${units[@]}" || true
  fi
  cleanup
}
trap on_exit EXIT
```

## 健康檢查

install、rollback、repair 要用同一套標準：

```bash
# 1. 每個 unit 都 active
# 2. 等埠出現（最多 30 秒）
for _ in $(seq 30); do ss -H -lun | awk '{print $4}' | grep -q ':1812$' && break; sleep 1; done
# 3. 不該對外的埠只能綁 loopback
ss -H -lun | awk '{print $4}' | grep -E ':(1812|1813)$' \
  | grep -Ev '^(127[.]0[.]0[.]1|\[::1\]|::1):'   # 有輸出就是違規
```

- 發現對外監聽時，停用該服務（`disable --now`），並印出修正方式。
- 如果監聽設定是所有版本共用的，回滾到舊版也不會修好，所以保持停用。
- IPv4 與 IPv6 都要檢查。套件預設設定常有 `::` 的 listener。

## systemd 隔離

依服務需要選用：`User=` 非 root 帳號、`NoNewPrivileges=true`、`ProtectSystem=strict`、`ProtectHome=true`、`PrivateTmp=true`；只需要本機通訊時加 `IPAddressDeny=any` 與 `IPAddressAllow=localhost`。

## 管理介面

Web 介面只綁 `127.0.0.1`，經 SSH tunnel 存取，不直接對外：

```bash
ssh -L 8443:127.0.0.1:443 <user>@<host>
```

## 管理動作

- 只接受固定的動作名稱，不接受任意指令或路徑。
- 會改系統的動作要明確確認（`--confirm`）。
- 只有實驗才需要的工具另外用一個動作安裝，且不升級既有套件：`apt-get install -y --no-upgrade ...`。
- 尚未實作的破壞性動作（reset、purge）直接回 `BLOCKED`，不要做一半。
- `uninstall` 預設保留資料、設定與版本。
