package com.sendnear.preview;
import android.app.Instrumentation;
import android.content.*;
import android.database.Cursor;
import android.net.Uri;
import android.os.*;
import android.provider.MediaStore;
import java.io.*;
import java.util.*;
import org.json.*;

/** Separate internal instrumentation APK; never included in the app. */
public final class DestinationRecoveryTest extends Instrumentation {
    private Bundle arguments;
    private static final String HASH="6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85";
    @Override public void onCreate(Bundle args){super.onCreate(args);arguments=args;start();}
    static void check(boolean v,String message){if(!v)throw new AssertionError(message);}
    private static JSONObject row(SharedPreferences records,String name)throws Exception{
        for(Map.Entry<String,?> e:records.getAll().entrySet()){
            if(!(e.getValue() instanceof String))continue;
            try{JSONObject r=new JSONObject((String)e.getValue());if(name.equals(r.optString("name")))return r;}catch(JSONException ignored){}
        }
        throw new IOException("Fixture record missing");
    }
    private static boolean hidden(ContentResolver resolver,Uri uri)throws Exception{
        try(Cursor c=resolver.query(uri,new String[]{MediaStore.MediaColumns.IS_PENDING},null,null,null)){check(c!=null&&c.moveToFirst(),"missing URI");return c.getInt(0)==1;}
    }
    @Override public void onStart(){
        Bundle result=new Bundle();
        try{
            check("ranchu".equals(Build.HARDWARE)||"goldfish".equals(Build.HARDWARE),"emulator required");
            Context ctx=getTargetContext();ContentResolver resolver=ctx.getContentResolver();
            SharedPreferences prefs=ctx.getSharedPreferences("published-inbox-v1",Context.MODE_PRIVATE);
            String token=arguments.getString("token","");check(token.matches("[a-f0-9]{32}"),"unique fixture required");
            String full="SendNear-Recovery-"+token+"-full.bin",shortName="SendNear-Recovery-"+token+"-short.bin";
            if("cleanup".equals(arguments.getString("phase"))){
                String prior=arguments.getString("prior","");
                check(prior.matches("SendNear-Recovery-QA-[a-f0-9]{8}\\.bin"),"only synthetic prior fixture");
                int count=0;
                for(Map.Entry<String,?> e:prefs.getAll().entrySet())if(DirectReceive.isPendingKey(e.getKey())){
                    JSONObject r=new JSONObject((String)e.getValue());
                    check(prior.equals(r.getString("name")),"unrelated pending file");count++;
                }
                check(count==1,"expected one known pending test row");
                String summary=DirectReceive.recover(resolver,prefs);
                check(!DirectReceive.hasPending(prefs),summary);
                result.putString("stream","PASS prior interrupted synthetic allocation: "+summary+"\n");finish(-1,result);return;
            }
            if("interrupt".equals(arguments.getString("phase"))){
                check(!DirectReceive.hasPending(prefs),"Existing pending receives; refusing fault test");
                for(String name:new String[]{full,shortName}){
                    DirectReceive receive=new DirectReceive(resolver,prefs,token,3,null);
                    int fd=receive.prepare(name,3,HASH);check(fd>=3,"no direct descriptor");
                    try(OutputStream out=new ParcelFileDescriptor.AutoCloseOutputStream(ParcelFileDescriptor.fromFd(fd))){
                        out.write(name.equals(full)?new byte[]{97,98,99}:new byte[]{97});
                    }
                    check(hidden(resolver,Uri.parse(row(prefs,name).getString("uri"))),"premature publication");
                }
                // Intentional abrupt exit on the dedicated test target only.
                System.out.println("QA_CHECKPOINT_CREATED");
                android.os.Process.killProcess(android.os.Process.myPid());return;
            }
            check("recover".equals(arguments.getString("phase")),"invalid phase");
            Uri fullUri=Uri.parse(row(prefs,full).getString("uri")),shortUri=Uri.parse(row(prefs,shortName).getString("uri"));
            check(hidden(resolver,fullUri)&&hidden(resolver,shortUri),"not hidden after process restart");
            String summary=DirectReceive.recover(resolver,prefs);
            check(summary.equals("Recovered 1 file(s); discarded 1 incomplete file(s); retained 0 for review."),summary);
            check(!hidden(resolver,fullUri),"not published");check(!DirectReceive.hasPending(prefs),"pending records remain");
            check(row(prefs,full).getString("uri").equals(fullUri.toString()),"URI changed");
            try(InputStream input=resolver.openInputStream(fullUri)){check(input.read()==97&&input.read()==98&&input.read()==99&&input.read()==-1,"bytes changed");}
            try(Cursor c=resolver.query(shortUri,new String[]{MediaStore.MediaColumns.SIZE},null,null,null)){check(c==null||!c.moveToFirst(),"short row retained");}
            check(DirectReceive.recover(resolver,prefs).startsWith("Recovered 0 file(s)"),"not idempotent");
            result.putString("stream","PASS process death, hidden complete/short rows, same-URI recovery, exact bytes, idempotent retry\n");
            finish(-1,result);
        }catch(Throwable e){result.putString("stream","FAIL "+e+"\n");finish(0,result);}
    }
}
