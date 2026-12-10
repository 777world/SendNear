package com.sendnear.preview;

/** Fixed, owner-approved public links. No network action until explicit tap. */
final class ProjectLinks {
    private ProjectLinks() {}
    enum Destination {
        REPOSITORY("https://github.com/777world/SendNear"),
        RELEASES("https://github.com/777world/SendNear/releases"),
        SUPPORT("https://www.paypal.com/paypalme/aceevisuals"),
        SECURITY("https://github.com/777world/SendNear/blob/main/SECURITY.md");
        final String url;
        Destination(String url){this.url=url;}
    }
    static final String PRIVACY="SendNear discovers devices on your local network. Files are encrypted in transit and verified before publication. Receive approval is required unless you explicitly authorize quick receive. Favorites do not grant trust. Transfer history and preferences are stored locally. No cloud account is required.";
}
