# Online racing and setup

## Join from Discord

Open a trusted `https://acstuff.ru/s/q:race/online/join?httpPort=…&ip=…` link. Allow the browser to open Content Manager Linux when the page requests `acmanager://`. The app opens a new Online window. Alternatively paste the HTTPS invitation in Online. This does not change the default browser. For a local installation use the user desktop file in `packaging/arch/cm-practice.desktop` with an absolute Exec path to the release binary and register it for `x-scheme-handler/acmanager`.

1. Opening or pasting a valid invitation automatically requests the public /INFO endpoint. It exposes the client's IP. Server details use plain HTTP. Verify the host and event against the organizer's details.
2. Review the car list, track layout and CSP requirement. Refresh the library after installing content. An installed folder does not prove that versions or checksums match. A detected patch build does not prove Proton loaded it.
3. Confirm the game's configuration directory once in Settings. After [Steam setup](README.md#drive-a-practice-session), **Join server** opens Assetto Corsa through Steam if needed. Leave the launcher idle. You can cancel while waiting up to 90 seconds for its menu. Cancellation leaves Steam and the launcher open. Drive rechecks the invitation and launch service before changing race.ini. Start from offline Practice without saved server credentials.
4. Select the car you registered and a skin. Save your own SteamID64 and driver name once under **Settings → Online driver**. These are stored in local webview storage. Choose **Forget driver** to remove them. Edits on the join form apply only to that session. Enter a server-specific password only in the app if required. Invite credentials are ignored. Confirm the assigned split before selecting Join server.
5. Verify the connection in the simulator. Process detection cannot prove admission. Exit normally and leave Content Manager running until recovery finishes. If interrupted, use Drive to restore the original configuration. If a private online file changed in place, close the official launcher, choose Check status and review the conflict before deciding whether to discard the edits. A changed or redirected destination remains blocked.

Online launch is experimental. It supports direct-join servers with a public IPv4 address and an HTTP port, using the installed vanilla launcher's REMOTE fields. It does not book a slot, provide an anti-cheat client, authenticate with a league or guarantee admission. The current app stores the temporary online race.ini with mode 0600 and restores the previous snapshot when the simulator exits and the file still matches. An interrupted launch can leave credentials in race.ini. Game, browser or Proton logs can retain connection information. Never share those files.

## Championships

Open [LFM races](https://lowfuelmotorsport.com/racing/official) in your browser. Select the original Assetto Corsa, check the series' current requirements and register there. Use your assigned split's invitation. The [official joining instructions](https://support.lowfuelmotorsport.com/hc/lfm/en/articles/join-your-lfm-race-in-acc-assetto-corsa-or-lmu) distinguish practice servers from race servers. The [content guide](https://support.lowfuelmotorsport.com/hc/lfm/en/articles/install-the-cars-tracks-and-dlc-required-for-your-series) explains AC Sync. The [Linux LFM App](https://flathub.org/en/apps/com.lowfuelmotorsport.LFMApp) runs separately.

## Mods

Drop up to 16 local ZIP or 7z files onto any tab. The app scans each archive in turn and displays its destinations, entry count and unpacked size. Check the source and review any executable code warnings. **Install & enable** applies only to the displayed archive. Skip moves to the next package, and Cancel all dismisses pending reviews. The app refreshes the library after installation. If you change an archive or its review expires, drop it again. The scan checks structure and supported file types. It cannot certify that a mod is safe.

Close the game and launcher first. Confirm the destination, open Mods and choose Download & inspect CSP. The app checks the official [CSP 0.2.11 archive](https://acstuff.club/patch/) against a pinned SHA-256 digest. Review the package and choose Install & enable only if you trust the code. The app uses the dwrite override for its own simulator launches when CSP is detected. Global Steam options are unchanged.

For tracks, the review lists optional PDFs and attributed backup AI lines that stay in the archive. A backup line requires the active AI file in the same layout.

The Mods picker also lists trusted archives you place in ~/Downloads. Both formats accept a single outer folder above content. The 7z importer uses /usr/bin/bsdtar from libarchive. Allow temporary disk space for a private installation copy and for uncompressed 7z contents. Cars and tracks can use new folders under content/cars or content/tracks with a KN5 model. A single standalone car folder is also accepted when it includes ui/ui_car.json, data.acd or data/car.ini, and a top-level KN5 model other than collider.kn5. The supported LFM Toyota Supra GT4 Cup Evo package includes four CSP Lua scripts and two nested DDS texture packs. These extras require an exact match to the locally reviewed ZIP by SHA-256. The checksum identifies that download and does not authenticate the publisher. Unrecognized scripted mods, arbitrary DLLs, overlays, RAR and replacement of existing folders are unsupported. Package moves are reversible. Disable parks the managed roots in .cm-addons inside the game installation. Enable moves them back. A changed folder identity or a name collision blocks the move. The installer retains disabled files and the downloaded patch archive. It does not manage an existing third-party installation.

The CSP panel edits the installed module configuration files. Per-user CSP overrides may take precedence.

### Real Penalty

The installer recognizes the exact [Real Penalty 1.05.01 client ZIP](https://www.patreon.com/DavideBolognesi/posts/real-penalty-app-92150073?l=en-GB) by SHA-256. In Mods, select the downloaded archive and choose **Inspect archive**. Read the warning before installation. The app allows servers to provide compiled code to execute on your computer. Enable it only for servers you trust.

Close the game and launcher before installing or toggling the package. The installer backs up `cfg/python.ini` under `practice-244210/real-penalty` before changes. It manages the Python app directory and 22 icons. Online displays local activation when detected. Server acceptance must be checked in game. After connecting to a trusted server using this plugin, open **Real Penalty - Settings** in the right sidebar. If disconnected, save `logs/py_log.txt` and any logs in `apps/python/RealPenalty/logs` before trying again.

### CSP startup errors under Wine

On this CachyOS 11 installation, keep the original CSP 0.2.11 mapping when using **CSP · Wine 11 symbol helper (Joakoali)**. The helper supplies public symbols from the local matching acs.pdb. The app checks the helper, game, mapping and Proton DLL before using it for Drive and Online. Steam launch options stay unchanged. The helper is a separate local install and is not bundled in the CSP ZIP or the patch.

To disable it, exit the simulator and launcher, resolve pending recovery, then choose **Mods → CSP · Wine 11 symbol helper (Joakoali) → Disable**. Enable it again from the same panel. If Steam updates the game or Proton files, check compatibility before rebuilding. Do not reuse the generated table for another game build. The [helper source and MIT license](https://github.com/Joakoali/ac-csp-wine-dbghelp/tree/46844f59acc0ebd0c2340ce3782c893c5f42be7e) document the dependencies. This build used the installed 64-bit Proton dbghelp.dll and a reproducible linker timestamp of zero.

The line `All 2373 functions were found successfully` in this build's CSP log means symbol lookup succeeded. A later pixel shader crash is a separate graphics problem. Drive retains Steam’s Direct3D and DXGI overrides while applying the CSP overrides.

CSP also loads fonts by filename. In this game’s Proton prefix, the previously missing `verdana.ttf` and `verdanai.ttf` use local Noto Sans Regular and Italic. The game supplies `segoeui.ttf`. These three local copies are separate from the helper. Their original installation hashes are recorded in `practice-244210/csp-fonts.json`. Disabling the helper leaves those copies in place.

### Alternative for installations without the symbol helper

If the dialog reports a missing symbol such as `INIReader::cache`, close the simulator and the official launcher. In Mods, choose **Back up & apply Wine workaround**. This [community workaround](https://github.com/ac-custom-shaders-patch/acc-extension-config/issues/316) removes only the final `[NAMES_WINE]` section from the verified stock CSP 0.2.11 `extension/config/data_alt_mapping.ini`. A generic initialization failure alone does not identify the cause.

Reopen the official launcher and test offline Practice through Drive before trying an invite. To undo the change, close the simulator and launcher, then choose **Restore original CSP mapping** in Mods. An external edit blocks automatic restoration. The private backup is under `practice-244210/addons/wine-mapping` in the app state directory.

## Settings

Use the official launcher to map steering and pedals before tuning force feedback. The controls page shows the saved input method and axis assignment status. Use Oversteer for supported Linux device settings. Start with low force and test away from a rated session.

Settings writes require the game and official launcher closed. Each page backs up its own INI and edits only the selected fields. Reload discards unsaved changes. Restore backup applies only when the file still matches the saved edit. The LUT importer accepts up to 128 KiB of input|output points with strictly increasing inputs from zero to one and non-decreasing outputs in the unit interval. It saves a separate content-addressed curve. Restoring the INI does not delete the imported file.

### Custom Shaders Patch

In **Settings → Custom Shaders Patch**, select a module and search its controls. Defaults load into the editor. Use **Back up & save** to write changes, or **Reload** to discard them. This editor targets build 3465. It reads descriptions from installed INIs and validates supported numeric values against the pinned release. Some settings depend on other modules, hardware or a compatible renderer. The editor leaves scripts and hidden parameters alone.

| Module                | Controls | Module        | Controls |
| --------------------- | -------: | ------------- | -------: |
| General optimizations |       24 | Smart Shadows |       18 |
| Extra FX              |       42 | Grass FX      |        6 |
| Lighting FX           |       13 | Weather FX    |       20 |
| Graphics adjustments  |       53 | Particles FX  |       40 |
| Reflections FX        |        3 | Smart Mirror  |       19 |
| Fake Shadows FX       |        2 | FFB Tweaks    |        6 |
| Tyres FX              |        2 | Windscreen FX |        6 |
| Brake Disc FX         |        3 | Neck FX       |       44 |
| Track adjustments     |       15 | GUI           |       63 |
| DXGI                  |       11 | **Total**     |  **390** |

The [catalog](src-tauri/src/library/drive/settings/csp-3465.txt) lists the module, INI key, original value and supported choices or range for every setting. Rebuild it with `python3 scripts/csp_catalog.py /path/to/csp-0.2.11.zip`.

### Display and frame rate

The Ryzen 5700G preset stages 1600×900 stretched with a 40 FPS cap and lower rendering costs. Other presets adjust quality without changing resolution. Save a custom profile locally to reuse it. **Settings → Exposure** edits the active filter, so changes affect all sessions using that filter. For dynamic light brightness open **Custom Shaders Patch → Lighting FX**.

Open **Settings → Video** after closing the simulator and the official launcher. The frame limiter saves the frame interval and the launcher's slider together. Unlimited uses the launcher's Off position. A cap cannot guarantee a minimum frame rate.

For native Steam and Gamescope, install the helper with `install -Dm755 scripts/cm_gamescope.py ~/.local/bin/cm-gamescope`. Use this Steam launch option for a 2560×1080 output, replacing the output size with your monitor resolution if different.

```
"$HOME/.local/bin/cm-gamescope" 2560x1080 %command%
```

The helper reads the game's video.ini on each launch, using the selected resolution, window mode, scaling, filter and optional virtual refresh rate. It retains Proton logging and the Steam launcher service. Fit preserves proportions, stretch fills the monitor and fill crops. Virtual refresh controls Gamescope's nested display. It does not change the physical monitor refresh rate. Return to the previous Steam launch options to disable the helper.
