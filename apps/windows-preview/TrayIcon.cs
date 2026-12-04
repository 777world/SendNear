using System;
using System.IO;
using System.Runtime.InteropServices;
using Microsoft.UI.Xaml;

namespace SendNear.Preview;

// A native notification-area icon. No external package or browser runtime.
internal sealed class TrayIcon : IDisposable {
    private const uint Message=0x8000+23, Add=0, Delete=2;
    private readonly IntPtr hwnd, icon;
    private readonly Action show, hide, quit;
    private readonly Subclass callback;
    private readonly uint taskbarCreated;
    private bool added, disposed;
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    private struct NotifyData {
        public uint cbSize; public IntPtr hWnd; public uint uID,uFlags,uCallbackMessage;public IntPtr hIcon;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=128)] public string szTip;
        public uint dwState,dwStateMask;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=256)]public string szInfo;
        public uint uTimeout;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=64)]public string szInfoTitle;
        public uint dwInfoFlags;public Guid guidItem;public IntPtr hBalloonIcon;
    }
    [StructLayout(LayoutKind.Sequential)]private struct Point{public int X,Y;}
    private delegate IntPtr Subclass(IntPtr hwnd,uint msg,UIntPtr wp,IntPtr lp,UIntPtr id,UIntPtr data);
    [DllImport("comctl32.dll")]private static extern bool SetWindowSubclass(IntPtr h,Subclass p,UIntPtr id,UIntPtr data);
    [DllImport("comctl32.dll")]private static extern bool RemoveWindowSubclass(IntPtr h,Subclass p,UIntPtr id);
    [DllImport("comctl32.dll")]private static extern IntPtr DefSubclassProc(IntPtr h,uint msg,UIntPtr wp,IntPtr lp);
    [DllImport("shell32.dll",CharSet=CharSet.Unicode)]private static extern bool Shell_NotifyIcon(uint msg,ref NotifyData d);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]private static extern IntPtr LoadImage(IntPtr h,string path,uint type,int x,int y,uint flags);
    [DllImport("user32.dll")]private static extern bool DestroyIcon(IntPtr h);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]private static extern uint RegisterWindowMessage(string value);
    [DllImport("user32.dll")]private static extern IntPtr CreatePopupMenu();
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]private static extern bool AppendMenu(IntPtr menu,uint flags,UIntPtr id,string label);
    [DllImport("user32.dll")]private static extern uint TrackPopupMenu(IntPtr menu,uint flags,int x,int y,int reserved,IntPtr h,IntPtr rect);
    [DllImport("user32.dll")]private static extern bool DestroyMenu(IntPtr menu);
    [DllImport("user32.dll")]private static extern bool GetCursorPos(out Point p);
    [DllImport("user32.dll")]private static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")]private static extern bool PostMessage(IntPtr h,uint msg,UIntPtr wp,IntPtr lp);
    public TrayIcon(Window window,Action show,Action hide,Action quit){
        hwnd=WinRT.Interop.WindowNative.GetWindowHandle(window);this.show=show;this.hide=hide;this.quit=quit;
        callback=Handle;taskbarCreated=RegisterWindowMessage("TaskbarCreated");
        icon=LoadImage(IntPtr.Zero,Path.Combine(AppContext.BaseDirectory,"Assets","SendNear.ico"),1,0,0,0x10|0x40);
        if(icon==IntPtr.Zero)throw new IOException("Cannot load SendNear tray icon");
        if(!SetWindowSubclass(hwnd,callback,(UIntPtr)23,UIntPtr.Zero)){DestroyIcon(icon);throw new IOException("Cannot attach notification area");}
        if(!Install()){Dispose();throw new IOException("Cannot display notification icon");}
    }
    private NotifyData Data()=>new(){cbSize=(uint)Marshal.SizeOf<NotifyData>(),hWnd=hwnd,uID=23,uFlags=1|2|4,uCallbackMessage=Message,hIcon=icon,szTip="SendNear",szInfo="",szInfoTitle=""};
    private bool Install(){var d=Data();added=Shell_NotifyIcon(Add,ref d);return added;}
    private IntPtr Handle(IntPtr h,uint msg,UIntPtr wp,IntPtr lp,UIntPtr id,UIntPtr data){
        if(!disposed&&msg==taskbarCreated){added=false;if(!Install())show();return IntPtr.Zero;}
        if(!disposed&&msg==Message){
            long code=lp.ToInt64();if(code==0x202||code==0x203){show();return IntPtr.Zero;}
            if(code==0x205){var menu=CreatePopupMenu();if(menu!=IntPtr.Zero)try{
                AppendMenu(menu,0,(UIntPtr)1,"Open SendNear");AppendMenu(menu,0,(UIntPtr)2,"Hide window");AppendMenu(menu,0x800,UIntPtr.Zero,"");AppendMenu(menu,0,(UIntPtr)3,"Exit SendNear");
                GetCursorPos(out var p);SetForegroundWindow(hwnd);uint selected=TrackPopupMenu(menu,0x100|2,p.X,p.Y,0,hwnd,IntPtr.Zero);
                PostMessage(hwnd,0,UIntPtr.Zero,IntPtr.Zero);
                if(selected==1)show();else if(selected==2)hide();else if(selected==3)quit();
            }finally{DestroyMenu(menu);}return IntPtr.Zero;}
        }
        return DefSubclassProc(h,msg,wp,lp);
    }
    public void Dispose(){if(disposed)return;disposed=true;if(added){var d=Data();Shell_NotifyIcon(Delete,ref d);}RemoveWindowSubclass(hwnd,callback,(UIntPtr)23);DestroyIcon(icon);}
}
