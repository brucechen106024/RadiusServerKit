from __future__ import annotations
import base64, hashlib, io, json, os, re, shlex, tarfile, tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
STATE = Path(os.environ.get("LOCALAPPDATA", str(Path.home()))) / "RadiusServerKit"
VERSION = (ROOT/"VERSION").read_text().strip()
HOST = re.compile(r"^[a-zA-Z0-9:.][a-zA-Z0-9:._-]{0,252}$")
USER = re.compile(r"^[a-zA-Z_][a-zA-Z0-9_.-]{0,63}$")
FP = re.compile(r"^SHA256:[A-Za-z0-9+/]{43}$")

def validate_target(target):
    host, user = str(target.get("host","")), str(target.get("username",""))
    port = int(target.get("port",22))
    if not HOST.fullmatch(host) or not USER.fullmatch(user) or not 1<=port<=65535:
        raise ValueError("Invalid SSH target")
    fingerprint = str(target.get("fingerprint","")).strip()
    if fingerprint and not FP.fullmatch(fingerprint):
        raise ValueError("Expected OpenSSH SHA256 fingerprint")
    return {"host":host,"username":user,"port":port,"fingerprint":fingerprint}

def key_path(target):
    t=validate_target(target)
    key=hashlib.sha256(f"{t['username']}@{t['host']}:{t['port']}".encode()).hexdigest()[:24]
    return STATE/"keys"/key

def save_target(target):
    t=validate_target(target)
    STATE.mkdir(parents=True, exist_ok=True)
    p=STATE/"target.json"; tmp=p.with_suffix(".tmp"); tmp.write_text(json.dumps(t,indent=2)); os.replace(tmp,p)

def load_target():
    return validate_target(json.loads((STATE/"target.json").read_text()))

def fingerprint(key):
    return "SHA256:"+base64.b64encode(hashlib.sha256(key.asbytes()).digest()).decode().rstrip("=")

def client(target, password=None, key_only=False):
    import paramiko
    t=validate_target(target)
    if not t["fingerprint"]:
        raise ValueError("Provide verified SSH server fingerprint first (via Ubuntu console)")
    class Pinned(paramiko.MissingHostKeyPolicy):
        def missing_host_key(self, client, hostname, key):
            actual=fingerprint(key)
            if actual != t["fingerprint"]:
                raise paramiko.SSHException(f"Host key mismatch: received {actual}; connection refused")
    ssh=paramiko.SSHClient()
    ssh.set_missing_host_key_policy(Pinned())
    k=key_path(t)
    ssh.connect(t["host"],port=t["port"],username=t["username"],password=password,
                key_filename=str(k) if k.exists() else None,allow_agent=not key_only,look_for_keys=False,
                timeout=15,banner_timeout=15,auth_timeout=20)
    return ssh

def run(ssh, args, sudo_password=None, timeout=900, root=False):
    command=shlex.join([str(a) for a in args])
    if root:
        command=("sudo -n -- " if sudo_password is None else "sudo -S -p '' -- ")+command
    stdin,stdout,stderr=ssh.exec_command(command,timeout=timeout,get_pty=False)
    if root and sudo_password is not None:
        stdin.write(sudo_password+"\n"); stdin.flush()
    stdin.channel.shutdown_write()
    # Drain both streams concurrently to avoid SSH channel deadlock.
    import concurrent.futures
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        a=pool.submit(stdout.read); b=pool.submit(stderr.read)
        out=a.result().decode("utf-8","replace"); err=b.result().decode("utf-8","replace")
    return {"exit_code":stdout.channel.recv_exit_status(),"stdout":out,"stderr":err}

def provision_key(target,password):
    import paramiko
    t=validate_target(target); k=key_path(t)
    k.parent.mkdir(parents=True,exist_ok=True)
    if not k.exists():
        key=paramiko.RSAKey.generate(3072)
        key.write_private_key_file(str(k))
        os.chmod(k,0o600)
        if os.name=="nt":
            import getpass,subprocess
            # Keep key usable for noninteractive deployment, but constrain it to this user.
            result=subprocess.run(["icacls",str(k),"/inheritance:r","/grant:r",getpass.getuser()+":F"],capture_output=True)
            if result.returncode:
                k.unlink(missing_ok=True); raise RuntimeError("Unable to restrict private key ACL")
    else: key=paramiko.RSAKey.from_private_key_file(str(k))
    public=f"{key.get_name()} {key.get_base64()} RadiusServerKit"
    with client(t,password) as ssh:
        shell='umask 077; mkdir -p "$HOME/.ssh"; chmod 700 "$HOME/.ssh"; touch "$HOME/.ssh/authorized_keys"; chmod 600 "$HOME/.ssh/authorized_keys"; grep -Fqx -- "$1" "$HOME/.ssh/authorized_keys" || printf "%s\\n" "$1" >> "$HOME/.ssh/authorized_keys"'
        result=run(ssh,["sh","-c",shell,"sh",public])
        if result["exit_code"]: return result
    with client(t,key_only=True) as ssh:
        result=run(ssh,["id"])
    if result["exit_code"]==0: save_target(t)
    return result

def create_bundle(path):
    with tarfile.open(path,"w:gz") as tar:
        for rel in ("VERSION","server","scripts"):
            p=ROOT/rel
            for item in ([p] if p.is_file() else sorted(p.rglob("*"))):
                if item.is_file() and not item.is_symlink() and "__pycache__" not in item.parts:
                    tar.add(item,arcname=str(item.relative_to(ROOT)),recursive=False)

def deploy(target, sudo_password=None, password=None):
    with client(target,password) as ssh, tempfile.TemporaryDirectory() as td:
        archive=Path(td)/"release.tar.gz"; create_bundle(archive)
        digest=hashlib.sha256(archive.read_bytes()).hexdigest()
        result=run(ssh,["mktemp","-d","/tmp/rsk-deploy.XXXXXXXX"])
        if result["exit_code"]: return result
        remote=result["stdout"].strip()
        if not re.fullmatch(r"/tmp/rsk-deploy\.[A-Za-z0-9]+",remote): raise RuntimeError("Invalid staging path")
        try:
            with ssh.open_sftp() as sftp: sftp.put(str(archive),remote+"/release.tar.gz")
            verify=run(ssh,["sha256sum",remote+"/release.tar.gz"])
            if verify["exit_code"] or verify["stdout"].split()[0]!=digest: raise RuntimeError("Upload integrity failed")
            unpack=run(ssh,["tar","-xzf",remote+"/release.tar.gz","-C",remote])
            if unpack["exit_code"]: return unpack
            return run(ssh,["bash",remote+"/scripts/install.sh",remote],sudo_password,timeout=1800,root=True)
        finally:
            run(ssh,["rm","-rf","--",remote])

ALLOWED={"status","check","test","lab-preflight","lab-direct","lab-wired","lab-wired-keep","lab-clean","rollback","repair","uninstall","reset","report"}
def operate(target, action, sudo_password=None, password=None, confirm=False):
    if action not in ALLOWED: raise ValueError("Unsupported operation")
    if action in {"uninstall","reset","rollback","repair","lab-clean"} and not confirm:
        raise ValueError("Explicit confirmation required")
    with client(target,password) as ssh:
        if action=="check":
            return run(ssh,["sh","-c",'cat /etc/os-release; uname -m; uname -r; command -v apt-get; command -v systemctl; df -h /; ss -lntup'])
        return run(ssh,["bash","/opt/radiusserverkit/current/scripts/manage.sh",action],sudo_password,root=action not in {"status","report"},timeout=900)
