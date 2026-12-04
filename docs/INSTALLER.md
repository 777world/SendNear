# Windows installation

The Windows 0.4.1 candidate is a self-contained, per-user x64 installer. Its native Slate interface uses the approved SendNear icon and a single window. Uninstallation shows real removal progress, then a brief Goodbye acknowledgement and automatic exit. The close button cancels confirmation without removing the application. Silent removal omits the acknowledgement.

## Rebuild

From the repository root, prepare the current Windows release-candidate payload as described in BUILD.md. Use NSIS 3.13 and Visual C++ x86 build tools:

    python scripts/build_windows_installer.py --makensis <path-to-makensis.exe>

Add --qa to build the isolated test installer. The builder compiles the native style plugin from source, generates the exact owned-file manifest, and checks that the packaged engine matches the current release engine. Do not use the QA installer as a distribution artifact.

## Verified on 2026-12-04

- Isolated QA install and interactive uninstall: one visible uninstaller window, same-window Goodbye at 1.10 s, automatic process exit at 1.78 s after confirmation.
- All 538 inventoried application files removed; unrelated test file and data outside the application inventory retained.
- Uninstall registry entry removed; confirmation close button cancels without removing the app.
- Silent uninstall and isolated QA cleanup passed.

Reproduce after building the QA package:

    python scripts/test_goodbye_uninstaller.py
    python scripts/test_goodbye_close_button.py

The timings describe one local QA run, not a performance guarantee. The normal installer compiled successfully; production Authenticode signing, clean-system upgrade testing, and the release gates in RELEASE.md remain outstanding. The Android internal APK is not a production-signed release. No credentials or generated binaries belong in Git.
