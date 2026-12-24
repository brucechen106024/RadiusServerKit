"""Isolated actual network tests. No interfaces/routes in the host namespace are modified."""
import argparse,grp,json,os,re,secrets,shutil,signal,subprocess,time,uuid
from pathlib import Path
from .configure import make_config,make_pki

DATA=Path("/var/lib/radiusserverkit")
REQUIRED=("ip","freeradius","radclient","openssl","nft","hostapd","hostapd_cli","wpa_supplicant","wpa_cli","ping","tcpdump")
def capabilities():
    return {"tools":{n:bool(shutil.which(n)) for n in (*REQUIRED,"eapol_test","tshark","modprobe")},
            "wireless_module":Path("/sys/module/mac80211_hwsim").is_dir(),
            "root":os.geteuid()==0,
            "note":"Kernel namespace capability is verified when a lab starts; wireless is not implemented in this alpha."}
def cmd(args,check=False,stdin=None,timeout=15):
    return subprocess.run([str(x) for x in args],input=stdin,text=True,capture_output=True,check=check,timeout=timeout)
def ns(name,args):return ["ip","netns","exec",name,*args]
def check(name,expected,actual,ok):
    return {"name":name,"expected":expected,"actual":actual,"status":"PASS" if ok else "FAIL"}
def wait_for(test,seconds=20):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        if test():return True
        time.sleep(.4)
    return False
class Lab:
    def __init__(self,mode,keep=False):
        self.mode=mode;self.keep=keep;self.id=uuid.uuid4().hex[:12]
        self.auth="rsk-a-"+self.id;self.client="rsk-c-"+self.id
        self.dir=DATA/"labs"/self.id;self.processes=[];self.created=[]
        self.secret=secrets.token_hex(24);self.password=secrets.token_hex(16)
        self.cases=[]
    def start(self):
        self.dir.mkdir(parents=True,mode=0o750)
        os.chown(self.dir,0,grp.getgrnam("freerad").gr_gid)
        os.chmod(self.dir.parent,0o755)
        (self.dir/"owner.json").write_text(json.dumps({"id":self.id,"namespaces":[self.auth,self.client]}))
        for name in [self.auth]+([self.client] if self.mode=="wired" else []):
            cmd(["ip","netns","add",name],check=True);self.created.append(name)
            cmd(["ip","-n",name,"link","set","lo","up"],check=True)
        # Private test CA + test RADIUS database, never connected to the production service.
        make_pki(self.dir/"pki",lab=True)
        make_config(self.dir/"raddb",self.dir/"pki",True,self.secret,self.password)
        (self.dir/"secret").write_text(self.secret+"\n");os.chmod(self.dir/"secret",0o600)
        validate=cmd(ns(self.auth,["freeradius","-XC","-d",self.dir/"raddb"]),timeout=40)
        self.cases.append(check("radius_config","exit 0",validate.returncode,validate.returncode==0))
        if validate.returncode:
            (self.dir/"config.log").write_text(validate.stdout+validate.stderr);raise RuntimeError("RADIUS configuration validation failed")
        p=self.spawn(self.auth,"radius",["freeradius","-f","-l","stdout","-d",self.dir/"raddb"])
        ready=wait_for(lambda:p.poll() is None and "1812" in cmd(ns(self.auth,["ss","-H","-lun"])).stdout)
        self.cases.append(check("radius_listener","UDP 1812",ready,ready))
        if not ready: raise RuntimeError("RADIUS listener failed")
    def spawn(self,net,name,args):
        with (self.dir/(name+".log")).open("wb") as log:
            p=subprocess.Popen([str(x) for x in ns(net,args)],stdout=log,stderr=subprocess.STDOUT,start_new_session=True)
        self.processes.append(p);return p
    def direct(self):
        for label,pw,expect in [("valid_password",self.password,"Access-Accept"),("invalid_password",secrets.token_hex(12),"Access-Reject")]:
            packet=f'User-Name = "lab-user"\nUser-Password = "{pw}"\nMessage-Authenticator = 0x00\n'
            result=cmd(ns(self.auth,["radclient","-r","1","-t","4","-S",self.dir/"secret","127.0.0.1:1812","auth"]),stdin=packet,timeout=12)
            out=result.stdout+result.stderr
            # Never store radclient output: it may contain password material.
            actual=next((x for x in ("Access-Accept","Access-Reject","Access-Challenge") if x in out),"No response")
            self.cases.append(check(label,expect,actual,actual==expect))
        if shutil.which("eapol_test"):
            conf=self.dir/"eapol.conf";conf.write_text(self.supplicant_config());os.chmod(conf,0o600)
            # eapol_test requires -s on command line. Only disposable isolated lab secret is used.
            result=cmd(ns(self.auth,["eapol_test","-c",conf,"-a","127.0.0.1","-s",self.secret,"-t","20"]),timeout=30)
            self.cases.append(check("direct_eap_tls","SUCCESS","SUCCESS" if result.returncode==0 and "SUCCESS" in result.stdout else "FAILED",result.returncode==0 and "SUCCESS" in result.stdout))
        else:self.cases.append({"name":"direct_eap_tls","status":"BLOCKED","reason":"eapol_test executable unavailable"})
    def supplicant_config(self):
        return f"""ap_scan=0
network={{
 key_mgmt=IEEE8021X
 eap=TLS
 identity="lab-client"
 ca_cert="{self.dir}/pki/ca.pem"
 domain_suffix_match="radiusserverkit"
 client_cert="{self.dir}/pki/client.pem"
 private_key="{self.dir}/pki/client.key"
 eapol_flags=0
}}
"""
    def wired(self):
        # Create both endpoints directly inside private namespaces (no host network change).
        cmd(["ip","link","add","rska0","netns",self.auth,"type","veth","peer","name","rskc0","netns",self.client],check=True)
        for net,dev,address in ((self.auth,"rska0","198.18.0.1/30"),(self.client,"rskc0","198.18.0.2/30")):
            cmd(["ip","-n",net,"addr","add",address,"dev",dev],check=True);cmd(["ip","-n",net,"link","set",dev,"up"],check=True)
        mac=json.loads(cmd(["ip","-n",self.client,"-j","link","show","rskc0"],check=True).stdout)[0]["address"]
        cmd(ns(self.auth,["nft","add","table","inet","rsk"]),check=True)
        cmd(ns(self.auth,["nft","add","chain","inet","rsk","gate","{ type filter hook input priority 0; policy accept; }"]),check=True)
        def gate(allow):
            # Atomic replacement within namespace. EAPOL is L2 and unaffected.
            rules='flush chain inet rsk gate\n'+('' if allow else 'add rule inet rsk gate iifname "rska0" drop\n')
            cmd(ns(self.auth,["nft","-f","-"]),stdin=rules,check=True)
        def ping():return cmd(ns(self.client,["ping","-c","1","-W","1","198.18.0.1"])).returncode==0
        gate(False);self.cases.append(check("preauth_data_plane","blocked","allowed" if (p:=ping()) else "blocked",not p))
        capture=self.spawn(self.auth,"capture",["tcpdump","-i","any","-Z","root","-w",self.dir/"wired.pcap"])
        hdir=self.dir/"hostap";hdir.mkdir();wdir=self.dir/"wpa";wdir.mkdir()
        h=self.dir/"hostapd.conf";h.write_text(f"""interface=rska0
driver=wired
ieee8021x=1
eap_server=0
auth_server_addr=127.0.0.1
auth_server_port=1812
auth_server_shared_secret={self.secret}
ctrl_interface={hdir}
""");os.chmod(h,0o600)
        w=self.dir/"wpa.conf";w.write_text("ctrl_interface="+str(wdir)+"\n"+self.supplicant_config());os.chmod(w,0o600)
        hp=self.spawn(self.auth,"hostapd",["hostapd",h])
        if not wait_for(lambda:hp.poll() is None and (hdir/"rska0").exists(),10):raise RuntimeError("hostapd wired failed")
        wp=self.spawn(self.client,"supplicant",["wpa_supplicant","-D","wired","-i","rskc0","-c",w])
        def authorized():
            r=cmd(ns(self.auth,["hostapd_cli","-p",hdir,"-i","rska0","sta",mac]))
            return r.returncode==0 and "[AUTHORIZED]" in r.stdout
        passed=wait_for(authorized,30)
        self.cases.append(check("wired_eap_tls","AUTHORIZED",passed,passed))
        # Fail closed: open the test gate only on real authenticator authorization.
        if passed:
            gate(True);self.cases.append(check("postauth_data_plane","allowed","allowed" if (p:=ping()) else "blocked",p))
            cmd(ns(self.client,["wpa_cli","-p",wdir,"-i","rskc0","logoff"]))
            deauth=wait_for(lambda:not authorized(),15);gate(False)
            self.cases.append(check("logoff_authenticator","unauthorized",deauth,deauth))
            self.cases.append(check("logoff_data_plane","blocked","allowed" if (p:=ping()) else "blocked",not p))
        else:
            self.cases.append(check("failed_auth_fail_closed","blocked","allowed" if (p:=ping()) else "blocked",not p))
        # Not a production event controller: one-shot gate validation only.
        gate(False)
    def close(self):
        for p in reversed(self.processes):
            if p.poll() is not None:continue
            try:os.killpg(p.pid,signal.SIGTERM);p.wait(4)
            except (ProcessLookupError,subprocess.TimeoutExpired):
                if p.poll() is None:os.killpg(p.pid,signal.SIGKILL);p.wait()
        for name in reversed(self.created):cmd(["ip","netns","del",name])
    def report(self):
        # A BLOCKED test cannot count as success.
        status="FAIL" if any(c["status"]=="FAIL" for c in self.cases) else "BLOCKED" if any(c["status"]=="BLOCKED" for c in self.cases) else "PASS"
        result={"run_id":self.id,"mode":self.mode,"status":status,"cases":self.cases,
                "evidence_retained":self.keep,"limitations":["wired gate is one-shot proof, not continuous multi-client NAC","wireless, CoA, VLAN, SQL, advanced EAP not yet implemented"]}
        reports=DATA/"reports";reports.mkdir(exist_ok=True)
        path=reports/(self.id+".json");path.write_text(json.dumps(result,indent=2));os.chown(path,0,grp.getgrnam("rskweb").gr_gid);os.chmod(path,0o640)
        return result
def main():
    p=argparse.ArgumentParser();p.add_argument("mode",choices=["preflight","direct","wired","wireless"]);p.add_argument("--keep",action="store_true",help="Retain private evidence; virtual interfaces always cleaned")
    a=p.parse_args()
    if a.mode=="preflight":print(json.dumps(capabilities(),indent=2));return 0
    if a.mode=="wireless":print(json.dumps({"status":"BLOCKED","reason":"wireless runner not implemented"}));return 2
    if os.geteuid()!=0:print("Root required");return 2
    if any(not shutil.which(n) for n in REQUIRED if a.mode=="wired" or n in {"ip","freeradius","radclient","openssl"}):
        print(json.dumps({"status":"BLOCKED","reason":"missing required tools","capabilities":capabilities()}));return 2
    os.umask(0o077);lab=Lab(a.mode,a.keep)
    def interrupted(signum,frame): raise KeyboardInterrupt("Lab interrupted")
    signal.signal(signal.SIGTERM,interrupted)
    signal.signal(signal.SIGINT,interrupted)
    try:
        lab.start();lab.direct() if a.mode=="direct" else lab.wired()
    except (Exception,KeyboardInterrupt) as e:
        lab.cases.append({"name":"runner","status":"FAIL","reason":str(e)[:500]})
    finally:
        lab.close()
    result=lab.report()
    if not a.keep:shutil.rmtree(lab.dir,ignore_errors=True)
    print(json.dumps(result,indent=2));return 0 if result["status"]=="PASS" else 1
if __name__=="__main__":raise SystemExit(main())
