using System;
using System.IO;

namespace SendNear.Preview;

// Apply only to implicitly discovered descendants of a selected folder.
// Explicit file-picker choices remain under user control.
internal static class FolderSelectionPolicy {
    internal static bool Skip(string name,FileAttributes attributes){
        if(string.IsNullOrEmpty(name))return false;
        if(name.StartsWith(".",StringComparison.Ordinal)||(attributes&(FileAttributes.Hidden|FileAttributes.System))!=0)return true;
        if((attributes&FileAttributes.Directory)!=0||!name.StartsWith("~$",StringComparison.Ordinal))return false;
        return Path.GetExtension(name).ToLowerInvariant() is ".doc" or ".docx" or ".docm" or ".xls" or ".xlsx" or ".xlsm" or ".ppt" or ".pptx" or ".pptm";
    }
}
