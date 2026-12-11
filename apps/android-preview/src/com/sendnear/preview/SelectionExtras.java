package com.sendnear.preview;
import android.content.*;
import android.content.pm.*;
import android.database.Cursor;
import android.net.Uri;
import android.provider.DocumentsContract;
import java.io.*;
import java.util.*;
import java.util.zip.*;
import org.json.*;

/** Export only explicitly selected launcher-visible application binaries or document trees. */
final class SelectionExtras {
 static final long LIMIT=64L*1024*1024*1024, RESERVE=128L*1024*1024;
 static final class App {
  final String id,label,version;final long size,updated;final boolean split;
  App(PackageManager pm,PackageInfo p){
   ApplicationInfo a=p.applicationInfo;id=a.packageName;label=a.loadLabel(pm).toString();version=p.versionName==null?"":p.versionName;updated=p.lastUpdateTime;
   long n=new File(a.sourceDir).length();split=a.splitSourceDirs!=null&&a.splitSourceDirs.length>0;
   if(split)for(String s:a.splitSourceDirs)n+=new File(s).length();size=n;
  }
 }
 static List<App> apps(Context c){
  PackageManager pm=c.getPackageManager();Set<String> seen=new HashSet<>();List<App> result=new ArrayList<>();
  for(ResolveInfo r:pm.queryIntentActivities(new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER),0)){
   String id=r.activityInfo.packageName;if(!seen.add(id))continue;
   try{PackageInfo p=pm.getPackageInfo(id,0);if((p.applicationInfo.flags&ApplicationInfo.FLAG_SYSTEM)==0)result.add(new App(pm,p));}catch(PackageManager.NameNotFoundException ignored){}
  }
  result.sort(Comparator.comparing((App a)->a.label,String.CASE_INSENSITIVE_ORDER).thenComparing(a->a.id));return result;
 }
 static String safe(String s)throws IOException{
  if(s==null||s.isEmpty()||s.equals(".")||s.equals("..")||s.length()>200||s.matches(".*[\\\\/:*?\"<>|\\p{Cntrl}].*")||s.endsWith(".")||s.endsWith(" "))throw new IOException("Unsupported filename");
  if(s.split("\\.",2)[0].toUpperCase(Locale.ROOT).matches("CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9]"))throw new IOException("Reserved filename");return s;
 }
 static final class Budget {
  long left;int count;final Set<String> names=new HashSet<>();
  Budget(Context c,long total)throws IOException{left=Math.min(LIMIT-total,c.getCacheDir().getUsableSpace()-RESERVE);if(left<=0)throw new IOException("Not enough space");}
  void entry(String n)throws IOException{if(++count>10000||!names.add(n.toLowerCase(Locale.ROOT)))throw new IOException("Too many entries or conflicting names");}
  void copy(InputStream in,OutputStream out)throws IOException{if(in==null)throw new IOException("Cannot read selection");byte[] b=new byte[262144];int n;while((n=in.read(b))!=-1){left-=n;if(left<0)throw new IOException("Selection exceeds storage or transfer limit");out.write(b,0,n);}}
 }
 static ArrayList<JSONObject> stageApps(Context c,List<App> list,int existing,long total)throws Exception{
  if(list.isEmpty()||existing+list.size()>128)throw new IOException("Select up to 128 files per batch");
  ArrayList<JSONObject> result=new ArrayList<>();List<File> created=new ArrayList<>();boolean done=false;
  try{
   for(App item:list){
    PackageInfo p=c.getPackageManager().getPackageInfo(item.id,0);if(p.lastUpdateTime!=item.updated)throw new IOException("App changed; select again");
    ApplicationInfo a=p.applicationInfo;boolean split=a.splitSourceDirs!=null&&a.splitSourceDirs.length>0;
    File f=File.createTempFile("send-",split?".zip":".apk",c.getCacheDir());created.add(f);Budget budget=new Budget(c,total);
    if(!split){try(InputStream in=new FileInputStream(a.sourceDir);OutputStream out=new FileOutputStream(f)){budget.copy(in,out);}}
    else{try(ZipOutputStream z=new ZipOutputStream(new FileOutputStream(f))){
     z.setLevel(0);List<String> paths=new ArrayList<>();paths.add(a.sourceDir);paths.addAll(Arrays.asList(a.splitSourceDirs));
     for(int i=0;i<paths.size();i++){String n=i==0?"base.apk":safe(new File(paths.get(i)).getName());budget.entry(n);z.putNextEntry(new ZipEntry(n));try(InputStream in=new FileInputStream(paths.get(i))){budget.copy(in,z);}z.closeEntry();}
    }}
    if(c.getPackageManager().getPackageInfo(item.id,0).lastUpdateTime!=item.updated)throw new IOException("App updated during export");
    if(f.length()>LIMIT-total)throw new IOException("Transfer exceeds 64 GiB");total+=f.length();
    result.add(new JSONObject().put("path",f.getAbsolutePath()).put("name",safe(item.id)+(split?"-splits.zip":".apk")));
   }done=true;return result;
  }finally{if(!done)for(File f:created)f.delete();}
 }
 static JSONObject stageFolder(Context c,Uri tree,long total)throws Exception{
  if(!"content".equals(tree.getScheme())||!DocumentsContract.isTreeUri(tree))throw new IOException("Invalid folder");
  String id=DocumentsContract.getTreeDocumentId(tree);Uri doc=DocumentsContract.buildDocumentUriUsingTree(tree,id);String name;
  try(Cursor cur=c.getContentResolver().query(doc,new String[]{DocumentsContract.Document.COLUMN_DISPLAY_NAME},null,null,null)){
   if(cur==null||!cur.moveToFirst())throw new IOException("Cannot read folder");name=safe(cur.getString(0));
  }
  File f=File.createTempFile("send-",".zip",c.getCacheDir());boolean done=false;
  try{Budget budget=new Budget(c,total);
   try(ZipOutputStream z=new ZipOutputStream(new FileOutputStream(f))){z.setLevel(0);walk(c,tree,id,name+"/",z,budget,new HashSet<>(),0);}
   if(f.length()>LIMIT-total)throw new IOException("Transfer exceeds 64 GiB");
   JSONObject row=new JSONObject().put("path",f.getAbsolutePath()).put("name",name+".zip");done=true;return row;
  }finally{if(!done)f.delete();}
 }
 private static void walk(Context c,Uri tree,String id,String prefix,ZipOutputStream z,Budget b,Set<String> seen,int depth)throws Exception{
  if(depth>32||!seen.add(id))throw new IOException("Folder nesting or cycle limit");b.entry(prefix);z.putNextEntry(new ZipEntry(prefix));z.closeEntry();
  Uri children=DocumentsContract.buildChildDocumentsUriUsingTree(tree,id);
  try(Cursor cur=c.getContentResolver().query(children,new String[]{DocumentsContract.Document.COLUMN_DOCUMENT_ID,DocumentsContract.Document.COLUMN_DISPLAY_NAME,DocumentsContract.Document.COLUMN_MIME_TYPE},null,null,null)){
   if(cur==null)throw new IOException("Cannot enumerate folder");while(cur.moveToNext()){
    String child=cur.getString(0),display=cur.getString(1),mime=cur.getString(2);
    if(FolderSelectionPolicy.skip(display,DocumentsContract.Document.MIME_TYPE_DIR.equals(mime)))continue;
    String name=prefix+safe(display);
    if(DocumentsContract.Document.MIME_TYPE_DIR.equals(mime))walk(c,tree,child,name+"/",z,b,seen,depth+1);
    else{b.entry(name);z.putNextEntry(new ZipEntry(name));try(InputStream in=c.getContentResolver().openInputStream(DocumentsContract.buildDocumentUriUsingTree(tree,child))){b.copy(in,z);}z.closeEntry();}
   }
  }
 }
}
