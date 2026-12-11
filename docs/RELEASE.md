# Release preparation

Development builds and release candidates are separate. Never publish an internal signer, debugging capability, device log, or unsigned artifact as a release.

## Android

Build both locked native targets. The release build accepts an explicit application ID, version name, version code and target SDK. For the initial sideload candidate, the locally tested provisional configuration is:

    python scripts/build_android_preview.py --unsigned-release --application-id com.sendnear.app --version-name 0.11.0-rc.1 --version-code 12 --target-sdk 33

This creates a non-debuggable, aligned candidate in the ignored build directory without modifying the internal APK or generating a signing key. The Java and JNI namespaces stay unchanged; Android component names remain fully qualified, and MediaStore ownership is checked against the running application ID. Omitting the identity options produces a legacy preview candidate that cannot pass production signing.

The repository owner must choose the permanent application identifier, version policy, distribution channel, and release signing identity. The provisional application ID is separate from the preview app, so its app-private preferences and trust data will not migrate automatically. This is not a store-ready package; confirm the permanent identity and target policy before distribution. For Google Play, meet its current target API and app bundle requirements and configure Play App Signing.

For a privately provisioned release keystore outside the repository, record its certificate SHA-256 separately. Supply the keystore and alias to `scripts/sign_android_release.py` with `--expected-signer`, `--application-id` and `--min-target-sdk`. Provide the two password environment variables named in the script via the local signing environment, never a command argument or committed file. The signer must differ from the internal signer. The script checks alignment, certificate identity, signature and manifest; it refuses existing signed output. Do not replace an installed development app with a differently signed candidate without an explicit migration and backup plan.

## GitHub release signing environment

The repository has an `android-release` environment restricted to the `main` branch. Do not expose signing secrets to pull-request jobs. Provision the dedicated release keystore outside the repository, retain an owner-controlled encrypted recovery copy, and configure environment secrets only after validating its public certificate fingerprint. Reserved secret names are `SENDNEAR_RELEASE_KEYSTORE_B64`, `SENDNEAR_RELEASE_STORE_PASSWORD` and `SENDNEAR_RELEASE_KEY_PASSWORD`. The alias and pinned public certificate fingerprint are not private keys. Never upload the internal debug keystore. The existing protected GitHub workflow `.github/workflows/sign-android-release.yml` signs a reviewed unsigned candidate attached to a draft release on the exact main-branch commit. For v0.4.3 it verifies Android 0.12.0 (versionCode 14, target SDK 33) and pins the previous v0.4.2 public APK certificate. The protected environment performs signing without exporting secrets. It attaches the verified signed APK to the draft, removes the unsigned candidate, and never publishes automatically.

## Windows

Build a clean release payload into `dist/SendNear-release-candidate-win-x64`, with source symbols and local QA material excluded. Verify the engine and package hashes, required WinUI resources, dependency inventory and notices. Provision a trusted publisher code-signing certificate in the signing account's certificate store. Run `scripts/Sign-WindowsRelease.ps1` for the application executable, managed assembly and engine DLL, explicitly supplying the certificate thumbprint, trusted Windows SDK SignTool and HTTPS RFC 3161 timestamp URL. It validates the signer, signature and timestamp before replacing the unsigned candidate file. Regenerate the installer payload and owned-file list from the signed payload, then sign the installer and test install, upgrade and uninstall on a clean isolated Windows system. The historical internal installer is not a release package.

## Final artifact verification

After the permanent Android application identifier, version and target policy are selected, run python scripts/verify_release_artifacts.py --help. Supply the signed APK, signed Windows application, signed engine and signed installer; the paths to official build tools and Java; expected public signer SHA-256 fingerprints; and the approved minimum Android target SDK. The verifier checks manifest identity and non-debug status, APK v2/v3 signature, alignment, both native ABIs, Windows Authenticode and timestamp, and writes a new checksum manifest only if every check passes. It accepts no signing credentials. It deliberately rejects preview application IDs and internal versions. This verification is not a substitute for matching source, independent security review or installation testing.

## Release gates

Do not distribute until independent review, complete real-device interruption/resume coverage, storage/permission fault tests, dependency and binary inventory, installation lifecycle, signature verification and a versioned update policy pass. Publish only intentionally approved signed artifacts and matching checksums. No automatic public upload is configured.

Official references: Android Developers — Sign your app and Access media files from shared storage; Microsoft Learn — SignTool and Time Stamping Authenticode Signatures.

## v0.4.3 distribution record

On December 11, 2026 the owner explicitly authorized public distribution of the reviewed Windows 0.4.3 unsigned installer and Android 0.12.0 APK. Both required source-check runs passed. The Android APK uses the original production signer and all 40 non-signature ZIP entries match the reviewed candidate. The Windows file is visibly labeled UNSIGNED; no security settings or verification gates were disabled. This release-specific exception does not certify Windows signing, upgrade or full crash/recovery acceptance, and does not change the signing policy for future releases. Both older-phone and newer-phone APK assets contain identical signed bytes; Android 8/9 was not physically tested. See the public release notes and SHA256SUMS.txt.
