import subprocess, sys
d = subprocess.run(["tasklist", "/FO", "CSV", "/NH"], capture_output=True).stdout.decode("gbk", "ignore")
keys = ["novel", "rustc", "cargo", "msbuild", "link.exe", "node"]
hits = [l for l in d.splitlines() if any(k in l.lower() for k in keys)]
print("\n".join(hits[:25]) if hits else "NO MATCH")
