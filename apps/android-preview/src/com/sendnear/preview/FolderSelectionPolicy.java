package com.sendnear.preview;

import java.util.Locale;

/** Only implicit descendants are filtered; explicit selections are unchanged. */
final class FolderSelectionPolicy {
    static boolean skip(String name, boolean directory){
        if(name==null||name.isEmpty())return false;
        if(name.startsWith("."))return true;
        if(directory||!name.startsWith("~$"))return false;
        int dot=name.lastIndexOf('.');
        if(dot<0)return false;
        switch(name.substring(dot).toLowerCase(Locale.ROOT)){
            case ".doc":case ".docx":case ".docm":case ".xls":case ".xlsx":case ".xlsm":case ".ppt":case ".pptx":case ".pptm":return true;
            default:return false;
        }
    }
}
