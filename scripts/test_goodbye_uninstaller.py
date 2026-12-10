import ctypes as c, ctypes.wintypes as w, os, subprocess, time, json, winreg
from pathlib import Path
root=Path(__file__).resolve().parents[1]
qa=Path(os.environ.get('SENDNEAR_INSTALLER_QA_PATH',str(root/'dist/SendNear-Setup-0.4.1-slate-goodbye-qa.exe'))).resolve(strict=True)
folder=Path(os.environ.get('SENDNEAR_INSTALLER_QA_INVENTORY',str(root/'tooling/installer-slate-goodbye'))).resolve(strict=True)
assert qa.parent==(root/'dist').resolve() and qa.name.endswith('-qa.exe')
assert folder.parent==(root/'tooling').resolve() and folder.name.startswith('installer-')
d=Path(os.environ['LOCALAPPDATA'])/'Programs/SendNear-Installer-QA'
assert not d.exists(), 'QA folder occupied'
subprocess.run([str(qa),'/S'],check=True,timeout=60)
marker=d/'.sendnear-owned-0.4.1'
assert marker.exists()
sentinel=d/'unrelated.txt'
sentinel.write_text('retain')
u=c.WinDLL('user32',use_last_error=True)
k=c.WinDLL('kernel32',use_last_error=True)
u.GetDlgItem.argtypes=[w.HWND,c.c_int];u.GetDlgItem.restype=w.HWND
u.PostMessageW.argtypes=[w.HWND,w.UINT,w.WPARAM,w.LPARAM]
u.GetWindowTextW.argtypes=[w.HWND,w.LPWSTR,c.c_int]
u.GetWindowThreadProcessId.argtypes=[w.HWND,c.POINTER(w.DWORD)]
u.IsWindowVisible.argtypes=[w.HWND]
k.OpenProcess.argtypes=[w.DWORD,w.BOOL,w.DWORD];k.OpenProcess.restype=w.HANDLE
k.WaitForSingleObject.argtypes=[w.HANDLE,w.DWORD];k.WaitForSingleObject.restype=w.DWORD
k.GetExitCodeProcess.argtypes=[w.HANDLE,c.POINTER(w.DWORD)]
k.CloseHandle.argtypes=[w.HANDLE]
CB=c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
def title(h):
 b=c.create_unicode_buffer(256);u.GetWindowTextW(h,b,256);return b.value
def windows():
 out=[]
 @CB
 def visit(h,_):
  if u.IsWindowVisible(h):
   pid=w.DWORD();u.GetWindowThreadProcessId(h,c.byref(pid));out.append((h,pid.value,title(h)))
  return True
 u.EnumWindows(visit,0)
 return out
p=subprocess.Popen([str(d/'Uninstall.exe')])
deadline=time.monotonic()+15
while time.monotonic()<deadline:
 matches=[(h,pid) for h,pid,t in windows() if t.startswith('SendNear Installer QA Uninstall') and title(u.GetDlgItem(h,1)).replace('&','')=='Uninstall']
 if len(matches)==1:break
 time.sleep(.02)
else:raise AssertionError('QA confirmation not found')
h,pid=matches[0]
handle=k.OpenProcess(0x100000|0x1000,False,pid)
assert handle
close=u.GetDlgItem(h,0x534D)
assert close and u.IsWindowVisible(close), 'Missing visible close X'
print('PASS confirmation and top-right X present',flush=True)
start=time.monotonic();u.PostMessageW(h,0x111,1,u.GetDlgItem(h,1))
seen=False;maximum=0
while time.monotonic()-start<20:
 current=[(hw,t) for hw,owner,t in windows() if owner==pid]
 maximum=max(maximum,len(current))
 assert len(current)<=1, current
 if any(t=='SendNear Uninstall - Goodbye' for _,t in current):
  assert current[0][0]==h
  if not seen: print(f'PASS same-window Goodbye at {(time.monotonic()-start)*1000:.0f} ms',flush=True)
  seen=True
 if k.WaitForSingleObject(handle,0)==0:break
 time.sleep(.015)
else:raise AssertionError('uninstaller timeout')
code=w.DWORD();assert k.GetExitCodeProcess(handle,c.byref(code));k.CloseHandle(handle)
assert code.value==0,code.value
assert seen,'Goodbye not observed'
print(f'PASS automatic exit in {(time.monotonic()-start)*1000:.0f} ms; max visible windows {maximum}',flush=True)
inventory=json.loads((folder/'payload.json').read_text())
assert all(not (d/item['path']).exists() for item in inventory)
assert sentinel.read_text()=='retain'
assert not marker.exists() and not (d/'Uninstall.exe').exists()
try:
 with winreg.OpenKey(winreg.HKEY_CURRENT_USER,r'Software\Microsoft\Windows\CurrentVersion\Uninstall\SendNear-Installer-QA'):raise AssertionError('Uninstall registration remains')
except FileNotFoundError:pass
sentinel.unlink();d.rmdir()
print(f'PASS {len(inventory)} payload files removed, unrelated file preserved, registration removed',flush=True)
