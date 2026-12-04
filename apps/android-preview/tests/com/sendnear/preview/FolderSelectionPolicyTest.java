package com.sendnear.preview;
public class FolderSelectionPolicyTest {
    public static void main(String[] args){
        String[] blocked={".ssh",".git",".env",".DS_Store","~$report.DOCX","~$budget.xlsm","~$slides.PPTX"};
        for(String name:blocked)if(!FolderSelectionPolicy.skip(name,false))throw new AssertionError(name);
        for(String name:new String[]{"readme.txt","report.docx","~$ordinary.txt","normal.pdf","name.with.dot"})if(FolderSelectionPolicy.skip(name,false))throw new AssertionError(name);
        if(!FolderSelectionPolicy.skip(".git",true)||FolderSelectionPolicy.skip("~$folder.docx",true))throw new AssertionError("directory handling");
        System.out.println("PASS Android implicit folder privacy policy (14 cases)");
    }
}
