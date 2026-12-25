# 驗證方法

## 分層

| 層 | 能證明 | 不能證明 |
|---|---|---|
| 單元測試 | 邏輯正確 | 系統行為 |
| 腳本 stub 測試 | 每條分支與失敗路徑 | 真實服務行為 |
| 實機部署 | 安裝流程可用 | 全新安裝、重開機（除非另外做） |
| 端到端正負向案例 | 協定與資料路徑 | 實體設備相容性 |

每一層分開回報。

## 用 stub 測部署腳本

下面的測試對象是 [01-deployment.md](01-deployment.md) 的 `common.sh`、`install.sh`、`manage.sh`。不需要 root，也不會動到系統。要在**真的 Linux** 上跑（Git Bash 的 symlink 行為不同）。

```bash
bash test_deploy.sh ./dist
```

### 檔案 `test_deploy.sh`

```bash
#!/usr/bin/env bash
# 把腳本複製到暫存目錄，改掉固定路徑與 root 檢查，用假的系統指令執行。
SRC="$(realpath "${1:?dist directory}")"; fail=0
setup(){
  T="$(mktemp -d)"; B="$T/opt"; S="$T/src"
  mkdir -p "$B/releases/good/bin" "$S/bin" "$T/etc" "$T/units"
  echo 1.0.0 > "$S/VERSION"; touch "$S/bin/myapp"
  sed -e "s#^BASE=.*#BASE=$B#" -e "s#^ETC=.*#ETC=$T/etc#" -e "s#^UNIT_DIR=.*#UNIT_DIR=$T/units#" \
      -e "s#^LOCK=.*#LOCK=$T/lock#" "$SRC/common.sh" > "$S/common.sh"
  for f in install.sh manage.sh; do
    sed -e 's#\[\[ \$EUID == 0 \]\]#true#' -e "s#/etc/os-release#$T/os-release#" "$SRC/$f" > "$S/$f"
  done
  printf 'ID=ubuntu\nVERSION_ID="24.04"\n' > "$T/os-release"
  cp "$S/common.sh" "$B/releases/good/"; echo 1.0.0 > "$B/releases/good/VERSION"
  ln -s "$B/releases/good" "$B/current"
}
run(){ # scenario script args...
  local scenario=$1; shift
  SCENARIO=$scenario CALLS="$T/calls" bash -c '
  sleep(){ :; }; apt-get(){ :; }; useradd(){ :; }; chown(){ :; }; flock(){ :; }
  id(){ return 0; }; uname(){ echo x86_64; }
  systemctl(){
    echo "$*" >>"$CALLS"
    [[ $SCENARIO == crashed && "$1" == is-active ]] && return 3
    return 0
  }
  ss(){
    [[ $SCENARIO == silent ]] && return 0
    echo "LISTEN 0 0 127.0.0.1:8080 0.0.0.0:*"
    [[ $SCENARIO == exposed ]] && echo "LISTEN 0 0 [::]:8080 [::]:*"
    return 0
  }
  export -f sleep apt-get useradd chown flock id uname systemctl ss
  bash "$@"' _ "$@" >"$T/out" 2>&1
  rc=$?
}
link(){ [[ -L "$B/$1" ]] && basename "$(readlink "$B/$1")" || echo none; }
check(){ if [[ "$2" == "$3" ]]; then echo "ok   $1"; else echo "FAIL $1: got '$2' want '$3'"; fail=1; fi; }

setup; run ok "$S/install.sh" "$S"
check "install ok: exit code" $rc 0
check "install ok: current is the new release" "$([[ $(link current) == 1.0.0-* ]] && echo new || link current)" new
check "install ok: previous" "$(link previous)" good
check "install ok: no unverified mark" "$([[ -e $B/current/.unverified ]] && echo marked || echo clean)" clean
rm -rf "$T"

for s in crashed silent exposed; do
  setup; run $s "$S/install.sh" "$S"
  check "install $s: fails" "$((rc != 0))" 1
  check "install $s: current restored" "$(link current)" good
  check "install $s: previous untouched" "$(link previous)" none
  if [[ $s == exposed ]]; then check "install exposed: disabled" "$(grep -c '^disable --now myapp$' "$T/calls")" 1; fi
  rm -rf "$T"
done

setup; run ok "$S/install.sh" "$S"; run ok "$S/manage.sh" rollback
check "rollback: exit code" $rc 0
check "rollback: current" "$(link current)" good
rm -rf "$T"

setup; run ok "$S/install.sh" "$S"; run silent "$S/manage.sh" rollback
check "rollback silent: fails" "$((rc != 0))" 1
check "rollback silent: links kept" "$(link previous)" good
rm -rf "$T"
exit $fail
```

跑完看一次 `git status`，stub 寫錯可能在工作目錄留下檔案。

## 先紅後綠

重現 → 寫測試看它失敗（原因要正確）→ 改程式 → 看它通過 → 跑完整測試。一寫就過的測試沒有證明任何事。

## 讓測試能失敗（mutation 檢查）

故意改壞被測行為，重跑，對應案例必須變紅，再還原。例如拿掉 loopback 檢查：

```bash
cp dist/common.sh /tmp/common.sh.bak
sed -i 's/grep -Evq/grep -Eq DISABLED_/' dist/common.sh
bash test_deploy.sh dist      # "install exposed" 必須 FAIL
cp /tmp/common.sh.bak dist/common.sh
```

負向案例要分得出三件事：對方明確拒絕（要有拒絕的證據）、拒絕狀態持續、根本沒跑起來（這算失敗或 `BLOCKED`）。

## 部署後核對（唯讀）

```bash
systemctl is-active myapp
ss -H -ltn | awk '{print $4}'; ss -H -lun | awk '{print $4}'
ls /opt/myapp/releases
readlink -f /opt/myapp/current /opt/myapp/previous
ls -a /opt/myapp/current | grep unverified || echo "verified"
sha256sum /opt/myapp/current/bin/*        # 與建置端的雜湊比對
journalctl -u myapp -n 50 --no-pager
```

## 確認沒有副作用

實驗前後各記一次，兩份要相同：

```bash
snapshot(){ ip -br link; ip -br addr; ip route; ip netns list; sudo nft list ruleset; }
snapshot > before.txt
# ...跑實驗...
snapshot > after.txt
diff before.txt after.txt && echo unchanged
```

重複部署前後，設定與身分檔案的雜湊應不變：

```bash
sudo sha256sum /etc/myapp/* > identities.before
# ...重新部署...
sudo sha256sum -c identities.before
```

## 抓包要對內容做斷言

只產生 PCAP 沒檢查內容，空檔案也會通過。

```bash
sudo tcpdump -i eth0 -U -w run.pcap & pid=$!
sleep 1
# ...跑測試流量...
sudo kill -INT $pid; wait $pid
has(){ [[ -n "$(tshark -r run.pcap -Y "$1" 2>/dev/null)" ]] && echo "ok   $1" || echo "FAIL $1"; }
has 'eapol'
has 'radius.code == 2'    # Access-Accept
has 'radius.code == 3'    # Access-Reject
has 'icmp.type == 8'      # echo request
has 'icmp.type == 0'      # echo reply
```

這只驗存在，不驗順序與歸屬，報告要寫明。

## 實機故障注入

1. 取得 VM 快照或可丟棄的複本，保留主控台。
2. 一次注入一個故障。例如讓服務改聽對外位址：

```bash
sudo cp -a /etc/myapp/app.env /root/app.env.bak
sudo sed -i 's/^LISTEN=.*/LISTEN=0.0.0.0:8080/' /etc/myapp/app.env
sudo bash /opt/myapp/current/manage.sh repair; echo "rc=$?"   # 必須非 0
systemctl is-active myapp                                     # 必須 inactive
sudo cp -a /root/app.env.bak /etc/myapp/app.env && sudo rm /root/app.env.bak
sudo bash /opt/myapp/current/manage.sh repair                 # 必須恢復
```

「回報成功但實際對外監聽」這類問題，只有實機注入看得出來。

## 驗證拒絕路徑時不要動真實設定

指紋不符要能擋下。用改錯的值跑一次，預期結束碼非 0，而且沒有留下任何主機金鑰檔。以 [01-deployment.md](01-deployment.md) 的 `deploy.bat` 為例，把複本的 `FP` 改成錯的：

```bat
copy deploy.bat deploy_wrongpin.bat
rem edit FP in deploy_wrongpin.bat, then:
deploy_wrongpin.bat
echo rc=%errorlevel%
if exist known_hosts_deploy echo FAIL: host key file left behind
del deploy_wrongpin.bat
```

如果工具把狀態存在使用者目錄，用暫存目錄啟動它，真實設定就不會被覆寫：

```bat
set "LOCALAPPDATA=%TEMP%\isolated-profile"
rem run the enroll command with a wrong fingerprint in this window, then close it
```

私鑰權限應該只有目前使用者：

```bat
icacls "%USERPROFILE%\.ssh\id_ed25519"
```

## 回報

- 記錄候選 commit、環境版本、產出物 SHA-256：

```bash
git rev-parse --short HEAD; uname -r; . /etc/os-release; echo "$PRETTY_NAME"; sha256sum dist/bin/* dist/*.sh
```

- 改了程式就重跑；沒重跑的項目降為 `PARTIAL`，註明在哪個舊版本測的。
- 狀態只用 `PASS`、`PASS（有限制）`、`PARTIAL`、`FAIL`、`BLOCKED`、`NOT_RUN`。
- 用測試輔助工具部署，不等於驗過使用者實際執行的指令。兩者分開記。

## 單一測試入口

- 離線檢查一律走 `node tests/run.js [--browser]`（Windows 的 `verify.bat` 呼叫它）。新增檢查加在它的清單，不另寫啟動腳本。
- WebUI 測試的假資料與頁面組裝放 `tests/support/ui_fixtures.js`，不要在各測試裡重抄。
- `NOT_RUN` 不是通過：`manage-dispatch` 與 `pki` 只在 Linux 執行。
- Windows 的 `cargo test` 不編譯 `cfg(unix)` 程式碼。`linux-typecheck` 用 `cargo check --target x86_64-unknown-linux-gnu` 補上（需先 `rustup target add`）；它只檢查型別，不執行測試。
- 預期「會失敗」的檢查要確認失敗原因，並留一個應該成功的對照；否則 CRL 壞掉也會被當成撤銷成功（`tests/test_pki.sh`）。
