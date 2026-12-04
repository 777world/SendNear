// Native visual skin for the NSIS wizard. Installation remains entirely in NSIS.
#define UNICODE
#define _UNICODE
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <windowsx.h>
#include <commctrl.h>
#include <dwmapi.h>
#include <uxtheme.h>
#pragma comment(lib,"comctl32.lib")
#pragma comment(lib,"dwmapi.lib")
#pragma comment(lib,"uxtheme.lib")
// Match the application's dark Slate tokens (raised, ink, secondary, accent, line).
static constexpr COLORREF Bg=RGB(27,26,23), Fg=RGB(243,240,233), Muted=RGB(164,157,145), Accent=RGB(198,210,229), Stroke=RGB(46,44,39), AccentInk=RGB(16,24,32), Sunken=RGB(32,31,27), Soft=RGB(40,47,58);
static HBRUSH background;
static HFONT buttonFont, bodyFont, headingFont;
static bool removing=false;
static HWND wizard, progressWindow, closeButton;
static constexpr int CloseId=0x534D;
static int installedPercent=0;
static bool completing=false,skipLaunch=false;
static constexpr UINT ProgressMessage=WM_APP+41;
static constexpr UINT_PTR FinishTimer=0x534E, ControlsTimer=0x534F;
static int px(HWND h,int n){return MulDiv(n,GetDpiForWindow(h),96);}
static void text(HDC dc,RECT r,const wchar_t* s,COLORREF c,HFONT f,UINT align){
  HGDIOBJ old=SelectObject(dc,f);SetBkMode(dc,TRANSPARENT);SetTextColor(dc,c);
  DrawTextW(dc,s,-1,&r,align|DT_SINGLELINE|DT_VCENTER|DT_NOPREFIX);SelectObject(dc,old);
}
static void rounded(HDC dc,RECT r,COLORREF fill,COLORREF edge,int radius){
  HBRUSH brush=CreateSolidBrush(fill);HPEN pen=CreatePen(PS_SOLID,1,edge);
  auto b=SelectObject(dc,brush);auto p=SelectObject(dc,pen);
  RoundRect(dc,r.left,r.top,r.right,r.bottom,radius,radius);
  SelectObject(dc,p);SelectObject(dc,b);DeleteObject(pen);DeleteObject(brush);
}
static LRESULT CALLBACK Progress(HWND h,UINT msg,WPARAM w,LPARAM l,UINT_PTR id,DWORD_PTR){
  if(msg==WM_NCDESTROY){if(progressWindow==h)progressWindow=nullptr;RemoveWindowSubclass(h,Progress,id);return DefSubclassProc(h,msg,w,l);}
  if(msg==WM_ERASEBKGND||msg==WM_NCPAINT)return 1;
  if(msg==WM_PAINT){
    PAINTSTRUCT ps{};HDC target=BeginPaint(h,&ps);RECT r{};GetClientRect(h,&r);
    HDC dc=CreateCompatibleDC(target);
    HBITMAP bitmap=CreateCompatibleBitmap(target,r.right,r.bottom);
    if(!dc||!bitmap){if(bitmap)DeleteObject(bitmap);if(dc)DeleteDC(dc);EndPaint(h,&ps);return 0;}
    auto previous=SelectObject(dc,bitmap);FillRect(dc,&r,background);
    const int iconSize=px(h,32);
    HICON icon=reinterpret_cast<HICON>(SendMessageW(wizard,WM_GETICON,ICON_SMALL,0));
    if(!icon)icon=reinterpret_cast<HICON>(GetClassLongPtrW(wizard,GCLP_HICON));
    if(icon)DrawIconEx(dc,0,0,icon,iconSize,iconSize,0,nullptr,DI_NORMAL);
    RECT title{px(h,46),0,r.right,px(h,32)};
    const bool goodbye=removing&&installedPercent==100;
    text(dc,title,goodbye?L"Goodbye":removing?L"Removing SendNear":L"Installing SendNear",Fg,headingFont,DT_LEFT);
    if(goodbye){
      RECT message{0,px(h,66),r.right,px(h,90)};
      text(dc,message,L"SendNear has been uninstalled.",Fg,bodyFont,DT_LEFT);
      RECT kept{0,px(h,95),r.right,px(h,119)};
      text(dc,kept,L"Your received files and preferences are kept.",Muted,bodyFont,DT_LEFT);
      BitBlt(target,0,0,r.right,r.bottom,dc,0,0,SRCCOPY);
      SelectObject(dc,previous);DeleteObject(bitmap);DeleteDC(dc);EndPaint(h,&ps);return 0;
    }
    wchar_t label[32]{};wsprintfW(label,L"%d%%",installedPercent);
    RECT info{0,px(h,66),r.right,px(h,90)};
    text(dc,info,removing?L"Removing files":L"Copying application files",Muted,bodyFont,DT_LEFT);
    text(dc,info,label,Fg,bodyFont,DT_RIGHT);
    int height=px(h,6);
    RECT track{0,px(h,100),r.right,px(h,100)+height};
    rounded(dc,track,Soft,Soft,height);
    if(installedPercent){RECT bar=track;bar.right=bar.left+(bar.right-bar.left)*installedPercent/100;rounded(dc,bar,Accent,Accent,height);}
    BitBlt(target,0,0,r.right,r.bottom,dc,0,0,SRCCOPY);
    SelectObject(dc,previous);DeleteObject(bitmap);DeleteDC(dc);EndPaint(h,&ps);return 0;
  }
  LRESULT result=DefSubclassProc(h,msg,w,l);
  if(msg==PBM_SETPOS||msg==PBM_DELTAPOS||msg==PBM_STEPIT||msg==PBM_SETRANGE||msg==PBM_SETRANGE32)InvalidateRect(h,nullptr,FALSE);
  return result;
}
static LRESULT CALLBACK Skin(HWND h,UINT msg,WPARAM w,LPARAM l,UINT_PTR id,DWORD_PTR){
  if(msg==WM_NCDESTROY){RemoveWindowSubclass(h,Skin,id);return DefSubclassProc(h,msg,w,l);}
  if(h==wizard&&msg==ProgressMessage){
    int value=static_cast<int>(w);
    if(value>=installedPercent&&value<=100){
      installedPercent=value;
      if(IsWindow(progressWindow))InvalidateRect(progressWindow,nullptr,FALSE);
      // Only the successful end of the NSIS section sends 100. Wait until
      // the native wizard has enabled Next; never navigate on a fake timer.
      if(value==100&&IsWindow(progressWindow)){
        if(removing){
          SetWindowTextW(h,L"SendNear Uninstall - Goodbye");
          RedrawWindow(progressWindow,nullptr,nullptr,RDW_INVALIDATE|RDW_UPDATENOW);
          SetTimer(h,FinishTimer,750,nullptr);
        }else SetTimer(h,FinishTimer,40,nullptr);
      }
    }
    return 0;
  }
  if(h==wizard&&msg==WM_TIMER&&w==ControlsTimer){
    // nsDialogs initializes the host buttons after Apply returns. Restore
    // visibility only once the real custom page's action is available.
    HWND next=GetDlgItem(h,1), cancel=GetDlgItem(h,2);
    wchar_t label[64]{};GetWindowTextW(next,label,64);
    const bool done=lstrcmpW(label,L"Done")==0;
    if(done){KillTimer(h,ControlsTimer);return 0;}
    const bool open=lstrcmpW(label,L"Open SendNear")==0;
    if(IsWindowEnabled(next)&&(done||open||lstrcmpW(label,L"Install")==0||
       lstrcmpW(label,L"Repair")==0||lstrcmpW(label,L"Uninstall")==0)){
      KillTimer(h,ControlsTimer);
      ShowWindow(next,SW_SHOW);
      ShowWindow(cancel,done?SW_HIDE:SW_SHOW);
      if(open)EnableWindow(cancel,TRUE);
      RedrawWindow(h,nullptr,nullptr,RDW_INVALIDATE|RDW_ALLCHILDREN|RDW_UPDATENOW);
    }
    return 0;
  }
  if(h==wizard&&msg==WM_TIMER&&w==FinishTimer){
    if(installedPercent!=100||(!removing&&!IsWindow(progressWindow))){KillTimer(h,FinishTimer);return 0;}
    HWND next=GetDlgItem(h,1);wchar_t label[64]{};GetWindowTextW(next,label,64);
    if(removing){
      // Native completion enables Close/Next only after the worker returns.
      if(IsWindowEnabled(next)){
        KillTimer(h,FinishTimer);
        PostMessageW(h,WM_COMMAND,MAKEWPARAM(1,BN_CLICKED),reinterpret_cast<LPARAM>(next));
      }
      return 0;
    }
    if(IsWindowEnabled(next)&&(lstrcmpW(label,L"Next >")==0||lstrcmpW(label,L"&Next >")==0)){
      KillTimer(h,FinishTimer);
      // Also restore visibility as a keyboard/mouse fallback if posting fails.
      ShowWindow(next,SW_SHOW);
      PostMessageW(h,WM_COMMAND,MAKEWPARAM(1,BN_CLICKED),reinterpret_cast<LPARAM>(next));
    }
    return 0;
  }
  if(h==wizard&&msg==WM_COMMAND&&LOWORD(w)==CloseId){
    if(IsWindowEnabled(closeButton)){
      if(completing){skipLaunch=true;PostMessageW(h,WM_COMMAND,MAKEWPARAM(1,BN_CLICKED),reinterpret_cast<LPARAM>(GetDlgItem(h,1)));}
      else if(!IsWindow(progressWindow))PostMessageW(h,WM_COMMAND,MAKEWPARAM(2,BN_CLICKED),reinterpret_cast<LPARAM>(GetDlgItem(h,2)));
    }
    return 0;
  }
  if(h==wizard&&msg==WM_COMMAND&&LOWORD(w)==2&&completing){
    skipLaunch=true;PostMessageW(h,WM_COMMAND,MAKEWPARAM(1,BN_CLICKED),reinterpret_cast<LPARAM>(GetDlgItem(h,1)));return 0;
  }
  if(h==wizard&&msg==WM_NCHITTEST){
    POINT point{GET_X_LPARAM(l),GET_Y_LPARAM(l)};ScreenToClient(h,&point);
    if(point.y>=0&&point.y<px(h,16))return HTCAPTION;
  }
  if(h!=wizard&&msg==WM_LBUTTONDOWN&&GET_Y_LPARAM(l)<px(h,16)){
    ReleaseCapture();SendMessageW(wizard,WM_NCLBUTTONDOWN,HTCAPTION,0);return 0;
  }
  if(msg==WM_CTLCOLORDLG||msg==WM_CTLCOLORSTATIC||msg==WM_CTLCOLORBTN){
    HDC dc=reinterpret_cast<HDC>(w);SetBkMode(dc,TRANSPARENT);SetTextColor(dc,Fg);SetBkColor(dc,Bg);return reinterpret_cast<LRESULT>(background);
  }
  if(msg==WM_ERASEBKGND){RECT r{};GetClientRect(h,&r);FillRect(reinterpret_cast<HDC>(w),&r,background);return 1;}
  if(msg==WM_PAINT){
    PAINTSTRUCT ps{};HDC dc=BeginPaint(h,&ps);FillRect(dc,&ps.rcPaint,background);EndPaint(h,&ps);return 0;
  }
  if(msg==WM_DRAWITEM){
    auto* item=reinterpret_cast<DRAWITEMSTRUCT*>(l);
    if(item&&item->CtlType==ODT_BUTTON){
      RECT r=item->rcItem;HDC dc=item->hDC;FillRect(dc,&r,background);InflateRect(&r,-1,-1);
      if(item->CtlID==CloseId){
        const bool disabled=(item->itemState&ODS_DISABLED)!=0,pressed=(item->itemState&ODS_SELECTED)!=0;
        if(pressed)rounded(dc,r,Sunken,Stroke,px(h,8));
        const int x=(r.left+r.right)/2,y=(r.top+r.bottom)/2,d=px(h,5);
        HPEN pen=CreatePen(PS_SOLID,px(h,2),disabled?Stroke:Muted);
        HGDIOBJ old=SelectObject(dc,pen);
        MoveToEx(dc,x-d,y-d,nullptr);LineTo(dc,x+d+1,y+d+1);
        MoveToEx(dc,x+d,y-d,nullptr);LineTo(dc,x-d-1,y+d+1);
        SelectObject(dc,old);DeleteObject(pen);
        if(item->itemState&ODS_FOCUS)DrawFocusRect(dc,&r);
        return TRUE;
      }
      wchar_t buttonLabel[64]{};GetWindowTextW(item->hwndItem,buttonLabel,64);
      bool primary=item->CtlID==1||lstrcmpW(buttonLabel,L"Done")==0,disabled=(item->itemState&ODS_DISABLED)!=0,pressed=(item->itemState&ODS_SELECTED)!=0;
      COLORREF fill=disabled?Sunken:primary?(pressed?RGB(174,187,207):Accent):(pressed?Soft:Sunken);
      rounded(dc,r,fill,primary?fill:Stroke,px(h,10));
      wchar_t label[128]{};GetWindowTextW(item->hwndItem,label,128);
      text(dc,r,label,disabled?Muted:primary?AccentInk:Fg,buttonFont,DT_CENTER);
      if((item->itemState&ODS_FOCUS)&&!disabled){InflateRect(&r,-4,-4);DrawFocusRect(dc,&r);}
      return TRUE;
    }
  }
  return DefSubclassProc(h,msg,w,l);
}
static BOOL CALLBACK Visit(HWND h,LPARAM){
  wchar_t cls[80]{};GetClassNameW(h,cls,80);
  if(lstrcmpiW(cls,L"#32770")==0){SetWindowLongPtrW(h,GWL_STYLE,GetWindowLongPtrW(h,GWL_STYLE)|WS_CLIPCHILDREN);SetWindowSubclass(h,Skin,1,0);}
  if(lstrcmpiW(cls,L"msctls_progress32")==0){
    progressWindow=h;SetWindowSubclass(h,Progress,2,0);SetWindowTheme(h,L"",L"");
    SetWindowLongPtrW(h,GWL_STYLE,GetWindowLongPtrW(h,GWL_STYLE)&~WS_BORDER);
    SetWindowLongPtrW(h,GWL_EXSTYLE,GetWindowLongPtrW(h,GWL_EXSTYLE)&~(WS_EX_CLIENTEDGE|WS_EX_STATICEDGE));
    HWND p=GetParent(h);RECT r{};GetClientRect(p,&r);
    for(HWND sibling=GetWindow(p,GW_CHILD);sibling;sibling=GetWindow(sibling,GW_HWNDNEXT)){
      if(sibling!=h)ShowWindow(sibling,SW_HIDE);
    }
    SetWindowPos(h,nullptr,px(p,24),px(p,28),r.right-px(p,48),px(p,130),SWP_NOZORDER|SWP_NOACTIVATE|SWP_FRAMECHANGED);
    InvalidateRect(h,nullptr,FALSE);
  }
  if(lstrcmpiW(cls,L"SysListView32")==0||lstrcmpiW(cls,L"RichEdit20W")==0)ShowWindow(h,SW_HIDE);
  return TRUE;
}
static void apply(HWND h,bool uninstall){
  removing=uninstall;
  if(!IsWindow(h))return;
  KillTimer(h,FinishTimer);KillTimer(h,ControlsTimer);
  if(!background)background=CreateSolidBrush(Bg);
  if(!buttonFont)buttonFont=CreateFontW(-px(h,14),0,0,0,FW_SEMIBOLD,FALSE,FALSE,FALSE,DEFAULT_CHARSET,0,0,CLEARTYPE_QUALITY,DEFAULT_PITCH,L"Segoe UI");
  if(!bodyFont)bodyFont=CreateFontW(-px(h,13),0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,0,0,CLEARTYPE_QUALITY,DEFAULT_PITCH,L"Segoe UI");
  if(!headingFont)headingFont=CreateFontW(-px(h,23),0,0,0,FW_SEMIBOLD,FALSE,FALSE,FALSE,DEFAULT_CHARSET,0,0,CLEARTYPE_QUALITY,DEFAULT_PITCH,L"Segoe UI");
  BOOL dark=TRUE;DwmSetWindowAttribute(h,20,&dark,sizeof dark);
  SetWindowLongPtrW(h,GWL_STYLE,GetWindowLongPtrW(h,GWL_STYLE)|WS_CLIPCHILDREN);
  SetWindowSubclass(h,Skin,1,0);
  if(wizard!=h){
    wizard=h;RECT r{};GetWindowRect(h,&r);
    int width=px(h,408),height=px(h,254);
    SetWindowLongPtrW(h,GWL_STYLE,GetWindowLongPtrW(h,GWL_STYLE)&~(WS_CAPTION|WS_THICKFRAME|WS_MINIMIZEBOX|WS_MAXIMIZEBOX));
    SetWindowLongPtrW(h,GWL_EXSTYLE,GetWindowLongPtrW(h,GWL_EXSTYLE)&~(WS_EX_DLGMODALFRAME|WS_EX_CLIENTEDGE|WS_EX_WINDOWEDGE));
    SetWindowPos(h,nullptr,r.left+(r.right-r.left-width)/2,r.top+(r.bottom-r.top-height)/2,width,height,SWP_NOZORDER|SWP_NOACTIVATE|SWP_FRAMECHANGED);
    DWORD corners=2;DwmSetWindowAttribute(h,33,&corners,sizeof corners);
    COLORREF border=Stroke;DwmSetWindowAttribute(h,34,&border,sizeof border);
  }
  RECT r{};GetClientRect(h,&r);int margin=px(h,20),height=px(h,38),y=r.bottom-height-margin;
  HWND next=GetDlgItem(h,1),cancel=GetDlgItem(h,2),back=GetDlgItem(h,3);
  wchar_t nextText[64]{};GetWindowTextW(next,nextText,64);
  bool installing=lstrcmpW(nextText,L"Installing...")==0;
  completing=lstrcmpW(nextText,L"Open SendNear")==0;
  const bool removed=lstrcmpW(nextText,L"Done")==0;
  if(installing){installedPercent=0;ShowWindow(next,SW_HIDE);ShowWindow(cancel,SW_HIDE);}
  else{ShowWindow(next,SW_SHOW);ShowWindow(cancel,SW_SHOW);if(completing)EnableWindow(cancel,TRUE);}
  if(removed){ShowWindow(next,SW_HIDE);ShowWindow(cancel,SW_HIDE);}
  if(IsWindow(back))ShowWindow(back,SW_HIDE);
  HWND buttons[]={next,cancel};
  for(HWND b:buttons){
    if(!IsWindow(b))continue;
    SetWindowLongPtrW(b,GWL_STYLE,(GetWindowLongPtrW(b,GWL_STYLE)&~BS_TYPEMASK)|BS_OWNERDRAW);
    SendMessageW(b,WM_SETFONT,reinterpret_cast<WPARAM>(buttonFont),TRUE);
  }
  SetWindowPos(next,nullptr,r.right-margin-px(h,148),y,px(h,148),height,SWP_NOZORDER|SWP_NOACTIVATE);
  SetWindowPos(cancel,nullptr,margin,y,px(h,92),height,SWP_NOZORDER|SWP_NOACTIVATE);
  // The embedded NSIS page is a direct child dialog. Preserve the real controls and state.
  for(HWND child=GetWindow(h,GW_CHILD);child;child=GetWindow(child,GW_HWNDNEXT)){
    wchar_t cls[32]{};GetClassNameW(child,cls,32);
    if(lstrcmpiW(cls,L"#32770")==0)SetWindowPos(child,nullptr,0,0,r.right,removed?r.bottom:y-px(h,12),SWP_NOZORDER|SWP_NOACTIVATE);
    if(GetDlgCtrlID(child)==1256)ShowWindow(child,SW_HIDE);
    if(lstrcmpiW(cls,L"Static")==0&&GetDlgCtrlID(child)!=1256)ShowWindow(child,SW_HIDE);
  }
  EnumChildWindows(h,Visit,0);
  if(removing&&progressWindow){ShowWindow(next,SW_HIDE);ShowWindow(cancel,SW_HIDE);}
  if(!installing&&(!progressWindow||removed)){
    // All page content is laid out in DIP, independent of dialog font units.
    for(HWND child=GetWindow(h,GW_CHILD);child;child=GetWindow(child,GW_HWNDNEXT)){
      wchar_t cls[32]{};GetClassNameW(child,cls,32);if(lstrcmpiW(cls,L"#32770")!=0)continue;
      for(HWND control=GetWindow(child,GW_CHILD);control;control=GetWindow(control,GW_HWNDNEXT)){
        wchar_t label[256]{},kind[32]{};GetWindowTextW(control,label,256);GetClassNameW(control,kind,32);
        if(removed&&lstrcmpiW(kind,L"Button")==0&&lstrcmpW(label,L"Done")==0){
          SetWindowLongPtrW(control,GWL_STYLE,(GetWindowLongPtrW(control,GWL_STYLE)&~BS_TYPEMASK)|BS_OWNERDRAW);
          SendMessageW(control,WM_SETFONT,reinterpret_cast<WPARAM>(buttonFont),TRUE);
          SetWindowPos(control,nullptr,r.right-margin-px(h,148),y,px(h,148),height,SWP_NOZORDER|SWP_NOACTIVATE);
          ShowWindow(control,SW_SHOW);EnableWindow(control,TRUE);
          continue;
        }
        if(lstrcmpiW(kind,L"Static")!=0)continue;
        int x=24,top=0,w=360,ht=24;HFONT font=bodyFont;
        if((GetWindowLongPtrW(control,GWL_STYLE)&SS_TYPEMASK)==SS_ICON){top=28;w=32;ht=32;}
        else if(lstrcmpW(label,L"SendNear")==0||lstrcmpW(label,L"Installed")==0||lstrcmpW(label,L"Remove SendNear?")==0||lstrcmpW(label,L"Removed")==0){x=70;top=28;w=290;ht=32;font=headingFont;}
        else if(lstrcmpW(label,L"Share files with nearby devices.")==0||lstrcmpW(label,L"Open SendNear to start sharing.")==0||lstrcmpW(label,L"Received files and preferences are kept.")==0||lstrcmpW(label,L"Your received files and preferences are kept.")==0){top=82;}
        else if(lstrcmpW(label,L"Windows x64  /  0.4.1")==0){top=125;}
        else continue;
        SetWindowPos(control,nullptr,px(h,x),px(h,top),px(h,w),px(h,ht),SWP_NOZORDER|SWP_NOACTIVATE);
        SendMessageW(control,WM_SETFONT,reinterpret_cast<WPARAM>(font),TRUE);
      }
    }
  }
  if(!IsWindow(closeButton)){
    closeButton=CreateWindowExW(0,L"BUTTON",L"Close",WS_CHILD|WS_TABSTOP|BS_OWNERDRAW,
      0,0,0,0,h,reinterpret_cast<HMENU>(static_cast<INT_PTR>(CloseId)),GetModuleHandleW(nullptr),nullptr);
  }
  if(IsWindow(closeButton)){
    EnableWindow(closeButton,!installing&&!IsWindow(progressWindow));
    SetWindowPos(closeButton,HWND_TOP,r.right-px(h,42),px(h,10),px(h,32),px(h,32),
      SWP_NOACTIVATE|(installing||IsWindow(progressWindow)?SWP_HIDEWINDOW:SWP_SHOWWINDOW));
  }
  if(!installing&&!progressWindow)SetTimer(h,ControlsTimer,80,nullptr);
  RedrawWindow(h,nullptr,nullptr,RDW_INVALIDATE|RDW_ALLCHILDREN);
}

extern "C" __declspec(dllexport) void __cdecl Apply(HWND h,int,wchar_t*,void*,void*){apply(h,false);}
extern "C" __declspec(dllexport) void __cdecl ApplyUninstall(HWND h,int,wchar_t*,void*,void*){apply(h,true);}

struct StackNode{StackNode* next;wchar_t text[1];};
extern "C" __declspec(dllexport) void __cdecl ShouldLaunch(HWND,int size,wchar_t*,StackNode** top,void*){
  if(!top||size<2)return;
  auto* node=static_cast<StackNode*>(GlobalAlloc(GPTR,sizeof(StackNode)+static_cast<size_t>(size)*sizeof(wchar_t)));
  if(!node)return;
  node->text[0]=skipLaunch?L'0':L'1';node->text[1]=0;node->next=*top;*top=node;
}
