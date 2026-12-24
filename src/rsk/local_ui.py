"""Loopback-only deployment UI. Shared CLI operations run in a background worker."""
import json,secrets,threading,webbrowser
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from . import remote

PAGE=Path(__file__).with_name("local.html")
def start():
    token=secrets.token_urlsafe(32); job={"state":"idle"}; lock=threading.Lock()
    def work(data):
        try:
            t=remote.validate_target(data)
            action=data["action"]; password=data.get("password") or None; sudo=data.get("sudo") or None
            if action=="connect": result=remote.provision_key(t,password)
            elif action in {"deploy","update"}:
                if data.get("confirm") is not True: raise ValueError("Review and confirm deployment")
                result=remote.deploy(t,sudo,password)
            else: result=remote.operate(t,action,sudo,password,data.get("confirm") is True)
            state="done" if result["exit_code"]==0 else "failed"
            with lock: job.update(state=state,result=result)
        except Exception as e:
            with lock: job.update(state="failed",result={"error":str(e)})
        finally:
            data.clear()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args): pass
        def reply(self,data,code=200,ctype="application/json"):
            raw=json.dumps(data,ensure_ascii=False).encode() if ctype=="application/json" else data.encode()
            self.send_response(code); self.send_header("Content-Type",ctype); self.send_header("Content-Length",str(len(raw)))
            self.send_header("Cache-Control","no-store");self.send_header("X-Content-Type-Options","nosniff");self.send_header("Referrer-Policy","no-referrer");self.end_headers();self.wfile.write(raw)
        def local(self):
            return self.headers.get("Host")==f"127.0.0.1:{self.server.server_port}"
        def do_GET(self):
            if not self.local(): return self.reply({"error":"Invalid host"},403)
            if self.path=="/":
                target={}
                try: target=remote.load_target()
                except (OSError,ValueError): pass
                return self.reply(PAGE.read_text(encoding="utf-8").replace("__TOKEN__",token).replace("__TARGET__",json.dumps(target).replace("<","\\u003c")),ctype="text/html; charset=utf-8")
            if self.path=="/api/job" and self.headers.get("X-RSK-Token")==token:
                with lock: return self.reply(dict(job))
            return self.reply({"error":"Not found"},404)
        def do_POST(self):
            if not self.local() or self.headers.get("Origin")!=f"http://127.0.0.1:{self.server.server_port}" or self.headers.get("X-RSK-Token")!=token or self.path!="/api/job":
                return self.reply({"error":"Forbidden"},403)
            try:
                length=int(self.headers.get("Content-Length","0"))
                if not 1<=length<=8192: raise ValueError("Invalid request size")
                data=json.loads(self.rfile.read(length))
                remote.validate_target(data)
                if data["action"] not in remote.ALLOWED|{"connect","deploy","update"}: raise ValueError("Unknown action")
                with lock:
                    if job["state"]=="running": return self.reply({"error":"Job in progress"},409)
                    job.clear(); job["state"]="running"
                threading.Thread(target=work,args=(data,),daemon=True).start()
                return self.reply({"state":"running"},202)
            except Exception as e: return self.reply({"error":str(e)},400)
    with ThreadingHTTPServer(("127.0.0.1",0),Handler) as http:
        url=f"http://127.0.0.1:{http.server_port}/";print(url);webbrowser.open(url)
        try: http.serve_forever()
        except KeyboardInterrupt: pass
    return 0
