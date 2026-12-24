"""Generate managed RADIUS configuration from distro templates, without touching them."""
import argparse,os,re,secrets,shutil,subprocess
from pathlib import Path
def execute(args,**kw):
    return subprocess.run([str(a) for a in args],check=True,**kw)
def make_pki(base, lab=False):
    base=Path(base);base.mkdir(parents=True,exist_ok=True);os.chmod(base,0o750)
    if (base/"ca.key").exists():
        if not all((base/n).is_file() for n in (("ca.pem","server.pem","server.key","client.pem","client.key") if lab else ("ca.pem","server.pem","server.key"))):
            raise RuntimeError("Incomplete existing PKI; refusing automatic replacement")
        return
    old=os.umask(0o077)
    try:
        execute(["openssl","req","-x509","-newkey","rsa:3072","-nodes","-days","3650","-subj","/CN=RadiusServerKit Isolated CA","-addext","basicConstraints=critical,CA:TRUE","-addext","keyUsage=critical,keyCertSign,cRLSign","-keyout",base/"ca.key","-out",base/"ca.pem"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        for name,eku in ([("server","serverAuth"),("client","clientAuth")] if lab else [("server","serverAuth")]):
            cn="radiusserverkit" if name=="server" else "lab-client"
            execute(["openssl","req","-new","-newkey","rsa:2048","-nodes","-subj",f"/CN={cn}","-keyout",base/f"{name}.key","-out",base/f"{name}.csr"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            ext=base/f"{name}.ext";ext.write_text("basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage="+eku+"\n"+("subjectAltName=DNS:radiusserverkit\n" if name=="server" else ""))
            execute(["openssl","x509","-req","-in",base/f"{name}.csr","-CA",base/"ca.pem","-CAkey",base/"ca.key","-CAcreateserial","-days","365","-sha256","-extfile",ext,"-out",base/f"{name}.pem"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            ext.unlink()
    finally:os.umask(old)
    import grp
    group=grp.getgrnam("freerad").gr_gid
    for name in ("ca.pem","server.pem","server.key"):
        os.chown(base/name,0,group);os.chmod(base/name,0o640)
    os.chown(base,0,group)
def make_config(dest,pki,lab=False,secret=None,password=None):
    source=Path("/etc/freeradius/3.0")
    dest=Path(dest);pki=Path(pki)
    if dest.exists(): raise RuntimeError("Refusing to overwrite existing managed configuration")
    shutil.copytree(source,dest,symlinks=True)
    for p in dest.rglob("*"):
        if p.is_symlink():
            target=Path(os.readlink(p))
            if target.is_absolute() and target.is_relative_to(source):
                p.unlink();p.symlink_to(os.path.relpath(dest/target.relative_to(source),p.parent))
    secret=secret or secrets.token_hex(32)
    (dest/"clients.conf").write_text("client rsk_loopback {\n ipaddr = 127.0.0.1\n secret = "+secret+"\n require_message_authenticator = yes\n}\n")
    for file in ("default","inner-tunnel"):
        p=dest/"sites-available"/file
        if p.exists():
            s=p.read_text();s=re.sub(r"(?m)^(\s*ipaddr\s*=\s*)\*\s*$",r"\g<1>127.0.0.1",s);s=re.sub(r"(?m)^(\s*ipv6addr\s*=\s*)::\s*$",r"\g<1>::1",s);p.write_text(s)
    eap=dest/"mods-available"/"eap"
    eap.write_text(f"""eap {{
 default_eap_type = tls
 timer_expire = 60
 ignore_unknown_eap_types = no
 tls-config tls-common {{
  private_key_file = {pki}/server.key
  certificate_file = {pki}/server.pem
  ca_file = {pki}/ca.pem
  tls_min_version = "1.2"
 }}
 tls {{ tls = tls-common }} 
 ttls {{
  tls = tls-common
  default_eap_type = mschapv2
  copy_request_to_tunnel = no
  use_tunneled_reply = no
  virtual_server = "inner-tunnel"
  require_client_cert = no
 }}
 peap {{
  tls = tls-common
  default_eap_type = mschapv2
  copy_request_to_tunnel = no
  use_tunneled_reply = no
  virtual_server = "inner-tunnel"
  require_client_cert = no
 }}
 mschapv2 {{ }}
}}
""")
    auth=dest/"mods-config/files/authorize"
    auth.write_text(f'lab-user Cleartext-Password := "{password}"\n' if lab and password else "# No default production password users.\n")
    # Keep runtime files for lab separate from service.
    if lab:
        runtime=dest.parent/"runtime";runtime.mkdir(exist_ok=True)
        rad=dest/"radiusd.conf";s=rad.read_text()
        for key in ("logdir","run_dir","radacctdir"):
            s=re.sub(r"(?m)^\s*"+key+r"\s*=.*$",f"{key} = {runtime}",s)
        rad.write_text(s)
    import grp
    gid=grp.getgrnam("freerad").gr_gid
    for p in [dest,*dest.rglob("*")]:
        if p.is_symlink():continue
        os.chown(p,0,gid)
        os.chmod(p,0o750 if p.is_dir() else 0o640)
    if lab:os.chown(runtime,0,gid);os.chmod(runtime,0o770)
    return secret

def main():
    p=argparse.ArgumentParser();p.add_argument("config");p.add_argument("pki");a=p.parse_args()
    make_pki(a.pki); make_config(a.config,a.pki)
if __name__=="__main__":main()
