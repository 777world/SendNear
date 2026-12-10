"""Verify the icon resources of a freshly built Windows executable without executing it."""
import ctypes as C,struct,io,sys
from ctypes import wintypes as W
from pathlib import Path
from PIL import Image,ImageChops
from prepare_brand_resources import ROOT,verify_overlay
from build_windows_brand_icon import ICO,SIZES,frames
k=C.WinDLL("kernel32",use_last_error=True)
k.LoadLibraryExW.argtypes=[W.LPCWSTR,W.HANDLE,W.DWORD];k.LoadLibraryExW.restype=W.HMODULE
k.FindResourceW.argtypes=[W.HMODULE,C.c_void_p,C.c_void_p];k.FindResourceW.restype=W.HRSRC
k.LoadResource.argtypes=[W.HMODULE,W.HRSRC];k.LoadResource.restype=W.HGLOBAL
k.SizeofResource.argtypes=[W.HMODULE,W.HRSRC];k.SizeofResource.restype=W.DWORD
k.LockResource.argtypes=[W.HGLOBAL];k.LockResource.restype=C.c_void_p
k.FreeLibrary.argtypes=[W.HMODULE];k.FreeLibrary.restype=W.BOOL
CB=C.WINFUNCTYPE(W.BOOL,W.HMODULE,C.c_void_p,C.c_void_p,C.c_ssize_t)
k.EnumResourceNamesW.argtypes=[W.HMODULE,C.c_void_p,CB,C.c_ssize_t];k.EnumResourceNamesW.restype=W.BOOL
def main():
    verify_overlay()
    exe=Path(sys.argv[1]).resolve(strict=True)
    expected=frames(ICO)
    h=k.LoadLibraryExW(str(exe),None,0x2|0x20)
    if not h:raise C.WinError(C.get_last_error())
    try:
        def get(name,typ):
            r=k.FindResourceW(h,name,typ)
            if not r:raise C.WinError(C.get_last_error())
            n=k.SizeofResource(h,r);ptr=k.LockResource(k.LoadResource(h,r))
            if not ptr or n==0:raise RuntimeError("Resource unavailable")
            return C.string_at(ptr,n)
        groups=[]
        @CB
        def add(h,typ,name,lp):
            # Copy bytes while a string-name pointer remains valid.
            groups.append(get(name,14))
            return True
        if not k.EnumResourceNamesW(h,14,add,0):raise C.WinError(C.get_last_error())
        for group in groups:
            reserved,typ,count=struct.unpack_from("<HHH",group)
            if (reserved,typ,count)!=(0,1,len(SIZES)):continue
            entries=[struct.unpack_from("<BBBBHHIH",group,6+i*14) for i in range(count)]
            if {e[0] or 256 for e in entries}!=set(SIZES):continue
            for w,hgt,colors,res,planes,bpp,n,num in entries:
                size=w or 256
                data=get(num,3)
                assert len(data)==n and (hgt or 256)==size
                # Reconstruct a one-frame ICO container to support PNG or DIB.
                packet=struct.pack("<HHHBBBBHHII",0,1,1,w,hgt,colors,0,planes,bpp,n,22)+data
                with Image.open(io.BytesIO(packet)) as im:
                    actual=im.convert("RGBA")
                    assert actual.size==(size,size)
                    assert actual.tobytes()==expected[size].tobytes(),f"Executable frame {size}px differs"
            print("PASS executable contains all ten exact decoded approved icon frames:",exe,flush=True)
            return
        raise RuntimeError("No complete approved executable icon group")
    finally:k.FreeLibrary(h)
if __name__=="__main__":main()
