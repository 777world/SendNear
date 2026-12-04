package com.sendnear.preview;
import java.util.*;
final class PresentationText {
    private static final Map<String,String> FR=new HashMap<>();
    static {
        FR.put("receive","Recevoir");
        FR.put("send","Envoyer");
        FR.put("activity","Activité");
        FR.put("history","Historique");
        FR.put("settings","Paramètres");
        FR.put("appearance","Apparence");
        FR.put("general","Général");
        FR.put("receiving","Réception");
        FR.put("connection","Connexion");
        FR.put("desktop integration","Intégration Windows");
        FR.put("system integration","Intégration système");
        FR.put("about","À propos");
        FR.put("this device","Cet appareil");
        FR.put("trusted device","Appareil de confiance");
        FR.put("nearby devices","Appareils à proximité");
        FR.put("selection","Sélection");
        FR.put("system","Système");
        FR.put("light","Clair");
        FR.put("dark","Sombre");
        FR.put("theme","Thème");
        FR.put("accent color","Couleur d’accentuation");
        FR.put("pure black in dark mode","Noir pur en mode sombre");
        FR.put("interface animations","Animations de l’interface");
        FR.put("discovery animations","Animations de détection");
        FR.put("choose receive folder","Choisir le dossier de réception");
        FR.put("reset receive folder","Réinitialiser le dossier");
        FR.put("enable trusted quick receive","Activer la réception rapide de confiance");
        FR.put("disable trusted quick receive","Désactiver la réception rapide");
        FR.put("explicit approval is required.","Une approbation explicite est requise.");
        FR.put("quick receive enabled for the verified device only.","Réception rapide réservée à l’appareil vérifié.");
        FR.put("trust a verified device card","Faire confiance à une carte vérifiée");
        FR.put("no saved device","Aucun appareil enregistré");
        FR.put("one saved device","Un appareil enregistré");
        FR.put("find nearby devices","Rechercher les appareils proches");
        FR.put("rename device","Renommer l’appareil");
        FR.put("pair with a qr code","Associer avec un code QR");
        FR.put("visible to nearby devices","Visible pour les appareils proches");
        FR.put("visible nearby","Visible à proximité");
        FR.put("everyone on this network","Tous sur ce réseau");
        FR.put("hidden from everyone","Masqué pour tous");
        FR.put("security details","Détails de sécurité");
        FR.put("hide security details","Masquer les détails de sécurité");
        FR.put("copy identity (advanced)","Copier l’identité (avancé)");
        FR.put("forget device","Oublier l’appareil");
        FR.put("connection diagnostics","Diagnostic de connexion");
        FR.put("retry visibility","Réessayer la visibilité");
        FR.put("connect manually","Connexion manuelle");
        FR.put("connect by address","Connexion par adresse");
        FR.put("network port","Port réseau");
        FR.put("local control port (1024-65535)","Port de contrôle local (1024-65535)");
        FR.put("use port 1024-65535","Utiliser un port de 1024 à 65535");
        FR.put("show favorites","Afficher les favoris");
        FR.put("show all devices","Afficher tous les appareils");
        FR.put("device details","Détails de l’appareil");
        FR.put("add favorite","Ajouter aux favoris");
        FR.put("remove favorite","Retirer des favoris");
        FR.put("copy fingerprint","Copier l’empreinte");
        FR.put("security fingerprint","Empreinte de sécurité");
        FR.put("visual fingerprint","Empreinte visuelle");
        FR.put("status","État");
        FR.put("platform","Plateforme");
        FR.put("address","Adresse");
        FR.put("port","Port");
        FR.put("local ip","IP locale");
        FR.put("device name","Nom de l’appareil");
        FR.put("offline","Hors ligne");
        FR.put("not detected","Non détecté");
        FR.put("not listening","Inactif");
        FR.put("detected on local network","Détecté sur le réseau local");
        FR.put("manual route; verify on send","Adresse manuelle ; vérifier à l’envoi");
        FR.put("looking for devices","Recherche d’appareils");
        FR.put("open sendnear on another device on the same wi-fi.","Ouvrez SendNear sur un appareil connecté au même Wi-Fi.");
        FR.put("scan again","Rechercher à nouveau");
        FR.put("scan for devices","Rechercher les appareils");
        FR.put("scan a pairing code","Scanner un code d’association");
        FR.put("show pairing code","Afficher le code d’association");
        FR.put("show my qr code","Afficher mon code QR");
        FR.put("scan another device's qr code","Scanner le code QR d’un autre appareil");
        FR.put("enter local address","Saisir l’adresse locale");
        FR.put("my device qr code","Code QR de cet appareil");
        FR.put("connect a device","Connecter un appareil");
        FR.put("find device by local address","Rechercher par adresse locale");
        FR.put("verify device","Vérifier l’appareil");
        FR.put("use device","Utiliser l’appareil");
        FR.put("find device","Rechercher l’appareil");
        FR.put("find","Rechercher");
        FR.put("ready to receive","Prêt à recevoir");
        FR.put("files","Fichiers");
        FR.put("add files","Ajouter des fichiers");
        FR.put("media","Médias");
        FR.put("paste","Coller");
        FR.put("text","Texte");
        FR.put("folder","Dossier");
        FR.put("apps","Applications");
        FR.put("app packages","Paquets d’applications");
        FR.put("add text","Ajouter du texte");
        FR.put("paste clipboard","Coller le presse-papiers");
        FR.put("remove","Retirer");
        FR.put("select a nearby device","Choisir un appareil à proximité");
        FR.put("select what to send, then choose a nearby device.","Sélectionnez les fichiers, puis un appareil à proximité.");
        FR.put("open folder","Ouvrir le dossier");
        FR.put("delete history","Effacer l’historique");
        FR.put("no received files yet.","Aucun fichier reçu.");
        FR.put("save a copy","Enregistrer une copie");
        FR.put("save to phone","Enregistrer sur le téléphone");
        FR.put("file information","Informations du fichier");
        FR.put("received folders","Dossiers de réception");
        FR.put("downloads","Téléchargements");
        FR.put("pictures","Images");
        FR.put("videos","Vidéos");
        FR.put("approval required","Approbation requise");
        FR.put("no active transfers","Aucun transfert actif");
        FR.put("accept","Accepter");
        FR.put("decline","Refuser");
        FR.put("cancel","Annuler");
        FR.put("done","Terminé");
        FR.put("save","Enregistrer");
        FR.put("enable","Activer");
        FR.put("clear","Effacer");
        FR.put("forget","Oublier");
        FR.put("keep running in notification area","Rester actif dans la zone de notification");
        FR.put("launch at windows sign-in","Lancer à l’ouverture de session");
        FR.put("send from explorer context menu","Envoyer depuis le menu de l’Explorateur");
        FR.put("custom color","Couleur personnalisée");
        FR.put("custom accent","Accent personnalisé");
        FR.put("enter a hexadecimal color (#rrggbb)","Saisir une couleur hexadécimale (#RRGGBB)");
        FR.put("language","Langue");
        FR.put("privacy and security","Confidentialité et sécurité");
        FR.put("english","Anglais");
        FR.put("french","Français");
    }
    static String translate(String s,String lang){if(!"fr".equals(lang))return s;String t=FR.get(s.toLowerCase(Locale.ROOT));if(t!=null)return t;int colon=s.indexOf(':');if(colon>0){t=FR.get(s.substring(0,colon).toLowerCase(Locale.ROOT));if(t!=null)return t+s.substring(colon);}return s;}
}

final class CustomPalette {
    static int mix(int a,int b,double t){int out=0;for(int shift:new int[]{0,8,16})out|=((int)Math.round(((a>>shift)&255)*(1-t)+((b>>shift)&255)*t))<<shift;return out;}
    static double f(int c,int s){double x=((c>>s)&255)/255.0;return x<=.04045?x/12.92:Math.pow((x+.055)/1.055,2.4);}
    static double lum(int c){return .2126*f(c,16)+.7152*f(c,8)+.0722*f(c,0);}
    static double contrast(int a,int b){double l=lum(a),r=lum(b);return (Math.max(l,r)+.05)/(Math.min(l,r)+.05);}
    static int accent(int raw,boolean dark){int bg=dark?0x1b1a17:0xf2f0ea,target=dark?0xffffff:0;for(int i=0;i<=100;i++){int c=mix(raw,target,i/100.0);if(contrast(c,bg)>=4.5)return c;}return target;}
    static int gradientEnd(int color,int ink){int target=lum(ink)<lum(color)?0xffffff:0;int edge=mix(color,target,.11);return contrast(edge,ink)>=contrast(color,ink)?edge:color;}
    static int ink(int accent){return contrast(accent,0)>=contrast(accent,0xffffff)?0:0xffffff;}
}
