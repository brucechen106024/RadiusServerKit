"""Package reproducible source excluding credentials, caches and local configuration."""
from pathlib import Path
import zipfile
ROOT=Path(__file__).resolve().parents[1]
VERSION=(ROOT/"VERSION").read_text().strip()
OUTPUT=ROOT.parent/f"RadiusServerKit-v{VERSION}-source.zip"
with zipfile.ZipFile(OUTPUT,"w",zipfile.ZIP_DEFLATED) as z:
    for p in sorted(ROOT.rglob("*")):
        if not p.is_file() or p.is_symlink(): continue
        rel=p.relative_to(ROOT)
        if any(x in {".git",".venv","__pycache__"} for x in rel.parts):continue
        if p.suffix in {".key",".pem",".p12",".pcap",".pyc"} or rel.as_posix()=="config/targets.json":continue
        if rel.parts[0]=="build" and rel.as_posix()!="build/reports/unit-tests.txt":continue
        z.write(p,"RadiusServerKit/"+rel.as_posix())
with zipfile.ZipFile(OUTPUT) as z:
    assert z.testzip() is None
    print(OUTPUT,len(z.namelist()),"files")
