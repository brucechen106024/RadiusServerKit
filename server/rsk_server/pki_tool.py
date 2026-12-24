"""Standalone OpenSSL PKI workspace. No automatic activation in production RADIUS."""
import argparse,os,re,subprocess,sys
from pathlib import Path
SAFE=re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$")
def name(value):
    if not SAFE.fullmatch(value): raise ValueError("Invalid certificate name")
    return value
def run(args,check=True):
    return subprocess.run([str(x) for x in args],check=check,capture_output=True,text=True)
def openssl(*args):return run(["openssl",*args])
def profile(root,role,server_name=None):
    root=Path(root)
    if role not in {"client","server"}:raise ValueError("Invalid certificate role")
    lines=["basicConstraints=critical,CA:FALSE","keyUsage=critical,digitalSignature,keyEncipherment","extendedKeyUsage="+("serverAuth" if role=="server" else "clientAuth")]
    if role=="server":
        if not server_name or not re.fullmatch(r"[A-Za-z0-9](?:[A-Za-z0-9.-]{0,251}[A-Za-z0-9])?",server_name):
            raise ValueError("Server DNS name required")
        lines.append("subjectAltName=DNS:"+server_name)
    return "\n".join(lines)+"\n"
def initialize(root,cn):
    cn=name(cn);root=Path(root).resolve()
    if any(c in str(root) for c in ("\n","\r","$","\"")):raise ValueError("Unsupported workspace path")
    if root.exists():raise ValueError("PKI workspace already exists; refusing overwrite")
    root.mkdir(parents=True,mode=0o700)
    os.chmod(root,0o700)
    for sub in ("issued","requests","private","newcerts"): (root/sub).mkdir(mode=0o700)
    for file,value in (("index.txt",""),("serial","1000\n"),("crlnumber","1000\n")):(root/file).write_text(value)
    openssl("req","-new","-x509","-newkey","rsa:3072","-nodes","-sha256","-days","3650","-subj","/CN="+cn,
            "-addext","basicConstraints=critical,CA:TRUE","-addext","keyUsage=critical,keyCertSign,cRLSign","-keyout",root/"private/ca.key","-out",root/"ca.pem")
    os.chmod(root/"private/ca.key",0o600)
    config=f"""[ ca ]
default_ca = CA_default
[ CA_default ]
dir = "{root}"
database = $dir/index.txt
new_certs_dir = $dir/newcerts
certificate = $dir/ca.pem
private_key = $dir/private/ca.key
serial = $dir/serial
crlnumber = $dir/crlnumber
default_md = sha256
default_days = 365
default_crl_days = 7
policy = policy_basic
unique_subject = no
copy_extensions = none
[ policy_basic ]
commonName = supplied
"""
    (root/"openssl.cnf").write_text(config)
def csr(root,identity,algorithm):
    identity=name(identity);root=Path(root)
    key=root/"private"/(identity+".key");req=root/"requests"/(identity+".csr")
    if key.exists() or req.exists():raise ValueError("Identity already exists")
    if algorithm=="RSA2048":openssl("genpkey","-algorithm","RSA","-pkeyopt","rsa_keygen_bits:2048","-out",key)
    elif algorithm=="RSA4096":openssl("genpkey","-algorithm","RSA","-pkeyopt","rsa_keygen_bits:4096","-out",key)
    elif algorithm in {"ECCP256","ECCP384"}:openssl("genpkey","-algorithm","EC","-pkeyopt","ec_paramgen_curve:"+("P-256" if algorithm=="ECCP256" else "P-384"),"-out",key)
    else:raise ValueError("Unsupported key type")
    os.chmod(key,0o600)
    openssl("req","-new","-key",key,"-subj","/CN="+identity,"-out",req)
    return req
def issue(root,identity,request,role,server_name=None):
    import tempfile
    root=Path(root);identity=name(identity);request=Path(request)
    cert=root/"issued"/(identity+".pem")
    if cert.exists():raise ValueError("Certificate already exists")
    openssl("req","-in",request,"-noout","-verify")
    with tempfile.NamedTemporaryFile(mode="w",suffix=".ext") as f:
        f.write(profile(root,role,server_name));f.flush()
        openssl("ca","-batch","-config",root/"openssl.cnf","-in",request,"-out",cert,"-extfile",f.name)
    return cert
def revoke(root,identity):
    root=Path(root);identity=name(identity)
    openssl("ca","-config",root/"openssl.cnf","-revoke",root/"issued"/(identity+".pem"))
    crl(root)
def crl(root):
    root=Path(root);openssl("ca","-config",root/"openssl.cnf","-gencrl","-out",root/"ca.crl.pem")
def verify(cert,ca,crl_path=None,purpose=None,intermediate=None):
    args=["verify","-CAfile",ca]
    if intermediate:args += ["-untrusted",intermediate]
    if crl_path:args += ["-CRLfile",crl_path,"-crl_check"]
    if purpose:args += ["-purpose",purpose]
    return run(["openssl",*args,cert],check=False)
def main():
    p=argparse.ArgumentParser();p.add_argument("--root",required=True);sub=p.add_subparsers(dest="action",required=True)
    z=sub.add_parser("init");z.add_argument("--cn",default="RSK-Private-CA")
    z=sub.add_parser("csr");z.add_argument("identity");z.add_argument("--algorithm",choices=["RSA2048","RSA4096","ECCP256","ECCP384"],default="ECCP256")
    z=sub.add_parser("issue");z.add_argument("identity");z.add_argument("--csr",required=True);z.add_argument("--role",choices=["client","server"],required=True);z.add_argument("--dns")
    z=sub.add_parser("revoke");z.add_argument("identity")
    sub.add_parser("crl")
    z=sub.add_parser("verify");z.add_argument("certificate");z.add_argument("--ca");z.add_argument("--crl");z.add_argument("--intermediate");z.add_argument("--purpose",choices=["sslclient","sslserver"])
    a=p.parse_args();root=Path(a.root);os.umask(0o077)
    try:
        if a.action=="init":initialize(root,a.cn)
        elif a.action=="csr":print(csr(root,a.identity,a.algorithm))
        elif a.action=="issue":print(issue(root,a.identity,a.csr,a.role,a.dns))
        elif a.action=="revoke":revoke(root,a.identity)
        elif a.action=="crl":crl(root)
        elif a.action=="verify":
            r=verify(a.certificate,a.ca or root/"ca.pem",a.crl,a.purpose,a.intermediate)
            print(r.stdout+r.stderr);return r.returncode
        return 0
    except (OSError,ValueError,subprocess.CalledProcessError) as exc:
        print(str(exc),file=sys.stderr);return 1
if __name__=="__main__":raise SystemExit(main())
