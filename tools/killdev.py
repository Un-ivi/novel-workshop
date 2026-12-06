import subprocess
targets = ["novel-workshop.exe", "cargo.exe", "31728", "17412", "30152"]
for t in targets:
    r = subprocess.run(["taskkill", "/F", "/PID" if t.isdigit() else "/IM", t], capture_output=True)
    print(t, "->", r.returncode, r.stdout.decode("gbk", "ignore").strip()[:80] or r.stderr.decode("gbk", "ignore").strip()[:80])
