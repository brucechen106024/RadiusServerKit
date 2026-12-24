"""Read-only alpha management API; nginx owns authentication. Bind loopback only."""
import json,re,subprocess
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from .lab import capabilities
ROOT=Path(__file__).resolve().parents[1]
REPORTS=Path("/var/lib/radiusserverkit/reports")
SERVICES=("rsk-radius","rsk-web","rsk-nginx","mariadb")
def status():
    return {"services":{s:subprocess.run(["systemctl","is-active",s],capture_output=True,text=True,timeout=5).stdout.strip() or "unknown" for s in SERVICES},
            "capabilities":capabilities(),"mode":"loopback / SSH tunnel","version":(ROOT.parent/"VERSION").read_text().strip(),
            "limitations":["Read-only WebUI alpha","Use Windows SSH controller for privileged deployment and lab runs","Physical NAS, SQL authorization, production PKI lifecycle and wireless not implemented"]}
def reports():
    entries=[]
    for p in sorted(REPORTS.glob("*.json"),key=lambda x:x.stat().st_mtime,reverse=True)[:100]:
        if not re.fullmatch(r"[0-9a-f]{12}\.json",p.name) or p.is_symlink():continue
        try:entries.append(json.loads(p.read_text()))
        except (OSError,ValueError):continue
    return entries
class Handler(BaseHTTPRequestHandler):
    def log_message(self,*args):pass
    def reply(self,obj,code=200,content_type="application/json",attachment=None):
        raw=json.dumps(obj,ensure_ascii=False).encode() if content_type=="application/json" else obj.encode("utf-8")
        self.send_response(code);self.send_header("Content-Type",content_type);self.send_header("Content-Length",str(len(raw)))
        self.send_header("Cache-Control","no-store");self.send_header("Content-Security-Policy","default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'");self.send_header("X-Content-Type-Options","nosniff")
        if attachment:self.send_header("Content-Disposition",f'attachment; filename="{attachment}"')
        self.end_headers();self.wfile.write(raw)
    def do_GET(self):
        if self.path=="/":return self.reply((ROOT/"webui/index.html").read_text(),content_type="text/html; charset=utf-8")
        if self.path=="/api/status":return self.reply(status())
        if self.path=="/api/reports":return self.reply(reports())
        match=re.fullmatch(r"/api/report/([0-9a-f]{12})",self.path)
        if match:
            p=REPORTS/(match.group(1)+".json")
            if p.is_file() and not p.is_symlink():return self.reply(json.loads(p.read_text()),attachment=p.name)
        return self.reply({"error":"Not found"},404)
    def do_POST(self):return self.reply({"error":"Read-only API in this alpha"},405)
if __name__=="__main__":ThreadingHTTPServer(("127.0.0.1",8000),Handler).serve_forever()
