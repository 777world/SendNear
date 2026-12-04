from pathlib import Path
p=Path(__file__).with_name('test_goodbye_uninstaller.py')
s=p.read_text(encoding='utf-8')
prefix=s.split("start=time.monotonic();u.PostMessageW")[0]
exec(compile(prefix,str(p),'exec'),globals())
u.PostMessageW(h,0x111,0x534D,close)
assert k.WaitForSingleObject(handle,5000)==0, 'X did not close confirmation'
k.CloseHandle(handle)
assert marker.exists() and (d/'SendNear.exe').exists(), 'X unexpectedly removed app'
print('PASS X closes confirmation without uninstalling',flush=True)
subprocess.run([str(d/'Uninstall.exe'),'/S'],check=True,timeout=30)
deadline=time.monotonic()+10
while marker.exists() and time.monotonic()<deadline:time.sleep(.05)
assert not marker.exists() and not (d/'SendNear.exe').exists()
assert sentinel.read_text()=='retain'
sentinel.unlink();d.rmdir()
print('PASS silent removal and QA cleanup',flush=True)
