import io,json,os,sys,tarfile,tempfile,unittest
from pathlib import Path
from unittest.mock import patch
ROOT=Path(__file__).resolve().parents[1]
sys.path[:0]=[str(ROOT/"src"),str(ROOT/"server")]
from rsk import remote
from rsk_server import lab,configure

class TargetTests(unittest.TestCase):
    def test_valid(self):
        self.assertEqual(remote.validate_target({"host":"192.168.1.2","username":"ubuntu","port":"22"})["port"],22)
    def test_shell_injection(self):
        for host in ("x;id","x\nwhoami","-oProxyCommand=x","x/y",""):
            with self.subTest(host=host),self.assertRaises(ValueError):
                remote.validate_target({"host":host,"username":"ubuntu"})
        for name in ("ubuntu;id","a b","", "-root"):
            with self.subTest(name=name),self.assertRaises(ValueError):remote.validate_target({"host":"localhost","username":name})
    def test_bad_port(self):
        with self.assertRaises(ValueError):remote.validate_target({"host":"localhost","username":"ubuntu","port":0})
    def test_bad_fingerprint(self):
        with self.assertRaises(ValueError):remote.validate_target({"host":"localhost","username":"ubuntu","fingerprint":"abc"})
    def test_no_secret_in_config(self):
        with tempfile.TemporaryDirectory() as td,patch.object(remote,"STATE",Path(td)):
            remote.save_target({"host":"localhost","username":"ubuntu","password":"not-saved","sudo":"not-saved"})
            self.assertNotIn("not-saved",(Path(td)/"target.json").read_text())
    def test_key_is_per_target(self):
        a=remote.key_path({"host":"localhost","username":"ubuntu"})
        b=remote.key_path({"host":"localhost","username":"bob"})
        self.assertNotEqual(a,b)
    def test_mutation_requires_confirmation(self):
        with self.assertRaises(ValueError):remote.operate({"host":"localhost","username":"ubuntu"},"uninstall")
    def test_allowlist(self):
        with self.assertRaises(ValueError):remote.operate({}, "rm -rf /")
    def test_bundle_no_private_files(self):
        with tempfile.TemporaryDirectory() as td:
            p=Path(td)/"release.tgz";remote.create_bundle(p)
            with tarfile.open(p) as t:
                names=t.getnames()
                self.assertIn("scripts/install.sh",names)
                self.assertIn("server/webui/index.html",names)
                self.assertNotIn("config/targets.json",names)
                self.assertFalse(any(x.endswith((".pyc",".key",".pem")) or ".." in Path(x).parts for x in names))

class LabTests(unittest.TestCase):
    def test_capabilities_real(self):
        result=lab.capabilities();self.assertIn("freeradius",result["tools"]);self.assertIsInstance(result["root"],bool)
    def test_case_result(self):
        self.assertEqual(lab.check("example","allow","deny",False)["status"],"FAIL")
    def test_config_uses_tls_name_verification(self):
        l=lab.Lab("wired");s=l.supplicant_config()
        self.assertIn('domain_suffix_match="radiusserverkit"',s);self.assertIn("eap=TLS",s)
    def test_report_blocked_not_pass(self):
        with tempfile.TemporaryDirectory() as td,patch.object(lab,"DATA",Path(td)),patch("grp.getgrnam",return_value=type("G",(),{"gr_gid":os.getgid()})()),patch("os.chown"):
            l=lab.Lab("direct");l.cases=[{"name":"EAP","status":"BLOCKED"}]
            self.assertEqual(l.report()["status"],"BLOCKED")
    @unittest.skipUnless(__import__("shutil").which("openssl"),"OpenSSL not installed")
    def test_real_pki_chain(self):
        with tempfile.TemporaryDirectory() as td,patch("grp.getgrnam",return_value=type("G",(),{"gr_gid":os.getgid()})()),patch("os.chown"):
            base=Path(td)/"pki";configure.make_pki(base,lab=True)
            import subprocess
            r=subprocess.run(["openssl","verify","-CAfile",str(base/"ca.pem"),str(base/"server.pem"),str(base/"client.pem")],capture_output=True,text=True)
            self.assertEqual(r.returncode,0,r.stderr)
            r=subprocess.run(["openssl","verify","-purpose","sslclient","-CAfile",str(base/"ca.pem"),str(base/"server.pem")],capture_output=True,text=True)
            self.assertNotEqual(r.returncode,0)
            self.assertEqual((base/"ca.key").stat().st_mode&0o777,0o600)


class PKILifecycleTests(unittest.TestCase):
    @unittest.skipUnless(__import__("shutil").which("openssl"),"OpenSSL not installed")
    def test_issue_and_crl(self):
        from rsk_server import pki_tool
        with tempfile.TemporaryDirectory() as td:
            root=Path(td)/"ca"
            pki_tool.initialize(root,"Test-CA")
            req=pki_tool.csr(root,"camera01","ECCP256")
            cert=pki_tool.issue(root,"camera01",req,"client")
            pki_tool.crl(root)
            self.assertEqual(pki_tool.verify(cert,root/"ca.pem",root/"ca.crl.pem","sslclient").returncode,0)
            pki_tool.revoke(root,"camera01")
            self.assertNotEqual(pki_tool.verify(cert,root/"ca.pem",root/"ca.crl.pem","sslclient").returncode,0)
            with self.assertRaises(ValueError):pki_tool.csr(root,"bad\nname","RSA2048")
if __name__=="__main__":unittest.main()
