package com.sendnear.preview;

import android.content.ContentValues;
import android.content.Context;
import android.content.SharedPreferences;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteOpenHelper;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.Map;
import java.util.Set;

/** App-private transactional direct-receive ledger. Legacy preferences remain untouched. */
final class DirectJournal {
    private static final String TABLE="ledger";
    private static final String MIGRATED="migration-v1";
    private static final String PENDING="direct-pending:";
    private static final String HISTORY="direct-file:";
    private static final String HIDDEN="hidden:"+HISTORY;
    private final Helper helper;
    private final SharedPreferences legacy;
    private boolean initialized;

    private static final class Helper extends SQLiteOpenHelper {
        Helper(Context context){super(context,"direct-receive-v1.db",null,1);}
        @Override public void onConfigure(SQLiteDatabase db){
            super.onConfigure(db);
            // Keep rollback journaling and a single connection. Do not relax durability.
            db.disableWriteAheadLogging();
            db.execSQL("PRAGMA synchronous=FULL");
            try(Cursor cursor=db.rawQuery("PRAGMA synchronous",null)){
                if(!cursor.moveToFirst()||cursor.getInt(0)<2)throw new IllegalStateException("Direct ledger durability unavailable");
            }
        }
        @Override public void onCreate(SQLiteDatabase db){
            db.execSQL("CREATE TABLE ledger (k TEXT PRIMARY KEY NOT NULL, v TEXT NOT NULL) WITHOUT ROWID");
        }
        @Override public void onUpgrade(SQLiteDatabase db,int oldVersion,int newVersion){
            throw new IllegalStateException("Unsupported direct ledger upgrade");
        }
    }
    DirectJournal(Context context,SharedPreferences legacy){
        this.helper=new Helper(context.getApplicationContext());
        this.legacy=legacy;
    }
    static boolean directKey(String key){
        return key.startsWith(PENDING)||key.startsWith(HISTORY)||key.startsWith(HIDDEN);
    }
    private static void checkKey(String key){
        if(!directKey(key)||!key.matches("(?:direct-pending:|direct-file:|hidden:direct-file:)[a-f0-9]{32}"))
            throw new IllegalArgumentException("Invalid direct ledger key");
    }
    private synchronized SQLiteDatabase db(){
        SQLiteDatabase db=helper.getWritableDatabase();
        if(initialized)return db;
        db.beginTransaction();
        try{
            if(!exists(db,MIGRATED)){
                for(Map.Entry<String,?> entry:legacy.getAll().entrySet()){
                    String key=entry.getKey();
                    if(!directKey(key))continue;
                    checkKey(key);
                    Object value=entry.getValue();
                    if(key.startsWith(HIDDEN)&&value instanceof Boolean){
                        put(db,key,Boolean.toString((Boolean)value),SQLiteDatabase.CONFLICT_IGNORE);
                    }else if(value instanceof String){
                        put(db,key,(String)value,SQLiteDatabase.CONFLICT_IGNORE);
                    }else throw new IllegalStateException("Invalid legacy direct ledger value");
                }
                put(db,MIGRATED,"1",SQLiteDatabase.CONFLICT_ABORT);
            }
            db.setTransactionSuccessful();
        }finally{db.endTransaction();}
        initialized=true;
        return db;
    }
    private static boolean exists(SQLiteDatabase db,String key){
        try(Cursor c=db.query(TABLE,new String[]{"k"},"k=?",new String[]{key},null,null,null)){
            return c.moveToFirst();
        }
    }
    private static void put(SQLiteDatabase db,String key,String value,int conflict){
        ContentValues values=new ContentValues();
        values.put("k",key);values.put("v",value);
        long result=db.insertWithOnConflict(TABLE,null,values,conflict);
        // WITHOUT ROWID tables do not provide a meaningful inserted row ID.
        // CONFLICT_ABORT/REPLACE throw on failure; IGNORE is migration-only.
        if(result==-1&&conflict!=SQLiteDatabase.CONFLICT_IGNORE&&!exists(db,key))
            throw new IllegalStateException("Direct ledger write failed");
    }
    boolean contains(String key){checkKey(key);return exists(db(),key);}
    int pendingCount(){
        try(Cursor c=db().rawQuery("SELECT COUNT(*) FROM ledger WHERE k>=? AND k<?",new String[]{PENDING,"direct-pending;"})){
            if(!c.moveToFirst())throw new IllegalStateException("Direct ledger count unavailable");
            return c.getInt(0);
        }
    }
    Map<String,String> pending(){return rows(PENDING,"direct-pending;");}
    private Map<String,String> rows(String lower,String upper){
        Map<String,String> result=new LinkedHashMap<>();
        try(Cursor c=db().query(TABLE,new String[]{"k","v"},"k>=? AND k<?",new String[]{lower,upper},null,null,"k")){
            while(c.moveToNext())result.put(c.getString(0),c.getString(1));
        }
        return result;
    }
    Map<String,String> visibleHistory(){
        Map<String,String> result=new LinkedHashMap<>();
        try(Cursor c=db().rawQuery("SELECT h.k,h.v FROM ledger h WHERE h.k>=? AND h.k<? AND NOT EXISTS (SELECT 1 FROM ledger x WHERE x.k='hidden:'||h.k AND x.v='true')",new String[]{HISTORY,"direct-file;"})){
            while(c.moveToNext())result.put(c.getString(0),c.getString(1));
        }
        return result;
    }
    Editor edit(){return new Editor(this);}
    static final class Editor {
        private final DirectJournal journal;
        private final Map<String,String> writes=new LinkedHashMap<>();
        private final Set<String> removals=new LinkedHashSet<>();
        private boolean used;
        Editor(DirectJournal journal){this.journal=journal;}
        Editor putString(String key,String value){
            checkKey(key);if(used||value==null)throw new IllegalStateException("Invalid direct ledger edit");
            writes.put(key,value);removals.remove(key);return this;
        }
        Editor remove(String key){
            checkKey(key);if(used)throw new IllegalStateException("Direct ledger edit already committed");
            writes.remove(key);removals.add(key);return this;
        }
        boolean commit(){
            if(used)throw new IllegalStateException("Direct ledger edit already committed");
            used=true;SQLiteDatabase db=journal.db();
            db.beginTransaction();
            try{
                for(String key:removals)db.delete(TABLE,"k=?",new String[]{key});
                for(Map.Entry<String,String> item:writes.entrySet())
                    put(db,item.getKey(),item.getValue(),SQLiteDatabase.CONFLICT_REPLACE);
                db.setTransactionSuccessful();
            }finally{db.endTransaction();}
            return true;
        }
    }
}
