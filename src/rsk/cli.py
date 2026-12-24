import argparse,getpass,json,sys
from . import remote

def main(argv=None):
    p=argparse.ArgumentParser(prog="radius")
    p.add_argument("action",choices=["connect","check","deploy","update","status","test","lab-preflight","lab-direct","lab-wired","lab-wired-keep","lab-clean","report","rollback","repair","reset","uninstall","webui"])
    p.add_argument("--host");p.add_argument("--username");p.add_argument("--port",type=int,default=22);p.add_argument("--fingerprint")
    p.add_argument("--password",action="store_true",help="Prompt for SSH password; never pass plaintext as argument")
    p.add_argument("--sudo-password",action="store_true",help="Prompt for sudo password")
    p.add_argument("--confirm",action="store_true")
    a=p.parse_args(argv)
    if a.action=="webui":
        from .local_ui import start
        return start()
    try:
        t=remote.validate_target(vars(a)) if a.host else remote.load_target()
        password=getpass.getpass("SSH password: ") if a.password or a.action=="connect" else None
        sudo=getpass.getpass("sudo password: ") if a.sudo_password else None
        if a.action=="connect": result=remote.provision_key(t,password)
        elif a.action in {"deploy","update"}:
            if not a.confirm: raise ValueError("Review check output, then use --confirm")
            result=remote.deploy(t,sudo,password)
        else: result=remote.operate(t,a.action,sudo,password,a.confirm)
        print(json.dumps(result,indent=2,ensure_ascii=False));return 0 if result["exit_code"]==0 else 1
    except Exception as exc:
        print(json.dumps({"status":"ERROR","error":str(exc)},ensure_ascii=False),file=sys.stderr);return 1

if __name__=="__main__": sys.exit(main())
