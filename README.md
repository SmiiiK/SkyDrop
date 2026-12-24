<div align="center">

<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/hero-dark.webp">
<img src="docs/hero-light.webp" width="100%" alt="SkyDrop: a file dropped on a Mac flies to an Android phone in a small plane and lands by parachute">
</picture>

# SkyDrop: send files between Mac, Windows, Android and iPhone

**Like AirDrop, but for all your devices.** Drop a file on one, it lands on the other.<br>
Straight over your Wi-Fi, free, with no account, no cloud and no cable.

<a href="../../releases/latest"><img src="docs/button-windows.svg" height="52" alt="Download for Windows"></a>
<a href="../../releases/latest"><img src="docs/button-mac.svg" height="52" alt="Download for Mac"></a>
<a href="../../releases/latest"><img src="docs/button-android.svg" height="52" alt="Download for Android"></a>
<a href="#use-a-browser"><img src="docs/button-browser.svg" height="52" alt="Use it on iPhone or in any browser"></a>

</div>

## What is SkyDrop?

SkyDrop is a small app that moves photos, videos, files and text from one device to another when they are on the same Wi-Fi. Install it on a Mac, a Windows PC or an Android phone, type a 6-digit code once, and that's it: your devices recognise each other from then on.

No iPhone app is needed: an iPhone, or a computer that isn't yours, simply opens a page in its browser.

<div align="center">
<img src="docs/devices.png" width="100%" alt="SkyDrop on a Mac, an Android tablet, an Android phone and an iPhone">
</div>

## What it does

<table>
<tr>
<td width="46%"><img src="docs/open.webp" width="100%" alt="Animation: a parcel lands by parachute, a click opens it and three files come out"></td>
<td>

### Open your parcel

Files land in **Downloads**, already checked. Click the parcel and there they are.

- One file, a hundred, or a whole folder from a computer
- Big videos welcome: tested with a 4.5 GB file
- Nothing is ever overwritten

</td>
</tr>
<tr>
<td>

### Text flies too

Copy a link, an address or a message, then click the sheet of paper. It folds into a **paper plane** and reaches the other device, ready to paste.

- The text is never displayed or saved
- Handy for a long link or a Wi-Fi password

</td>
<td width="54%"><img src="docs/text.webp" width="100%" alt="Animation: a sheet of paper folds into a plane on a Mac, flies away and unfolds on a phone, ready to copy"></td>
</tr>
<tr>
<td width="46%"><img src="docs/resume.webp" width="100%" alt="Animation: the connection drops during a transfer, then the plane picks up where it left off"></td>
<td>

### Wi-Fi dropped? No problem

The plane waits, then **picks up where it left off**. You don't start again from zero.

- Full speed of your network
- Time left shown on big files

</td>
</tr>
</table>

- **Fast**: files go directly from one device to the other, without going through the internet.
- **Private**: everything is encrypted, and nothing leaves your network. [How it works](#security)
- **Link once**: a 6-digit code the first time, then nothing more to do. Up to 4 devices.
- **Simple**: one window, no settings, day and night. In English and French.

## Install

Get the file for your device on the **[download page](../../releases/latest)**.

| | Works on | How to install |
| --- | --- | --- |
| **Windows** | Windows 10 or 11 | Open the `.exe` file |
| **Mac** | Apple silicon, macOS 12 or later | Open the `.dmg`, drag SkyDrop into Applications |
| **Android** | Phone, tablet or handheld console, Android 8 or later | [Open the `.apk` file](#install-android) |
| **Browser** | iPhone, iPad, or any computer | Nothing to install, [open a page](#use-a-browser) |

The first time you open the app, your system may ask a question or two. They are all explained in [Troubleshooting](#troubleshooting).

<a id="install-android"></a>

**On Android**, SkyDrop isn't on the Play Store. Copy the `.apk` to the device and tap it. Android asks you to allow installs from the app you opened it with: accept, then go back and tap **Install**. To update, install the new `.apk` over the old one: your linked devices are kept.

## Link two apps

Mac, Windows and Android, in any combination.

1. Open SkyDrop on both devices, connected to the same network.
2. On either one, type the code shown by the other.

That's it. From then on, they find each other every time.

## Use a browser

For an iPhone, or a computer where you'd rather not install anything. The page is served by a device that has the app: a Mac, a PC or an Android phone.

<div align="center">
<img src="docs/browser.png" width="860" alt="The SkyDrop page in a browser: the code and the home screen on an iPhone, a transfer on a computer">
</div>

1. Connect to the same network as the device that has the app.
2. In the app, find the address under **Browser**, for example `192.168.1.20:47821`. If a device is already linked, click its name at the top, then **Link a device**.
3. Open that address in the browser.
4. A [security warning](#browser-warning) appears. That's expected, continue.
5. Type the 6-digit code, then add the page to your bookmarks.

Keep the page open during a transfer. Each page belongs to one device: to reach two computers, keep one bookmark for each.

## Use SkyDrop

**Send.**
- Mac and Windows: drop files or folders on the window.
- Android: tap the big “+”, or use **Share → SkyDrop** from any app. Folders can't be sent from Android.
- Browser: click the big “+”, or drop files on the page.

**Choose the device.** Click the name at the top. The list holds up to 4 devices, and is also where you add or remove them.

**Receive.** In the app, everything lands in Downloads; click the parcel to see it. In a browser, click the parcel to save it: several files arrive together in a `.zip`.

On Android, SkyDrop must be open to receive. Once a transfer has started, you can switch to another app or turn the screen off.

**Send text.** Copy it, then click the small sheet of paper at the bottom right (or press Cmd+V / Ctrl+V in the app). On the other side, one click on the received sheet copies it. The limit is 1 MB.

**One transfer at a time.** This is by design: other devices see “Busy”, and their turn comes right after.

**If the connection drops.** The transfer resumes by itself. If the sending app was closed, send the same file again within 24 hours: it continues where it left off.

## Questions

<details>
<summary><b>How do I send files from Android to Mac, or from Mac to Android?</b></summary>

<br>

Install SkyDrop on both and link them with the code. On Android, tap “+” or use **Share → SkyDrop**. On the Mac, drop the file on the window.
</details>

<details>
<summary><b>How do I transfer files between an iPhone and a Windows PC?</b></summary>

<br>

Install SkyDrop on the PC, then [open its page in Safari](#use-a-browser) on the iPhone. Photos and videos go both ways, without iTunes and without a cable.
</details>

<details>
<summary><b>Is there an AirDrop for Windows?</b></summary>

<br>

AirDrop itself only works between Apple devices. SkyDrop does the same job between Windows, Mac, Android and iPhone. It is a separate app: it doesn't appear in the AirDrop menu.
</details>

<details>
<summary><b>Does it need the internet?</b></summary>

<br>

No. Both devices only need to be on the same Wi-Fi or wired network.
</details>

<details>
<summary><b>Is it free? Are there ads?</b></summary>

<br>

It is free, without ads, account or tracking.
</details>

## Troubleshooting

<a id="browser-warning"></a>

<details>
<summary><b>Safari: “This Connection Is Not Private”</b></summary>

<br>

This is expected. The connection is encrypted, but the page comes from your own device rather than a known website, so Safari can't verify its identity.

Tap **Show Details**, then **visit this website**, and confirm.

Do this at home, on your own Wi-Fi.
</details>

<details>
<summary><b>Chrome, Edge or Firefox: the connection is not private or not secure</b></summary>

<br>

Same reason as in Safari. Click **Advanced**, then **Proceed to** the address (**Accept the Risk and Continue** in Firefox).
</details>

<details>
<summary><b>iPhone: the page stays blank or never finishes loading</b></summary>

<br>

- Use the numeric address shown by SkyDrop. Safari silently blocks the page when it is opened with the computer's name (`….local`).
- Check that the phone is on the same Wi-Fi, without a VPN and not on a guest network.
</details>

<details>
<summary><b>The browser's bookmark no longer works</b></summary>

<br>

Your router may have given the computer a new address. Open the one shown in SkyDrop, type a new code and save the bookmark again.

To avoid this, reserve the computer's address in your router's settings (often called “static DHCP lease” or “address reservation”).
</details>

<details>
<summary><b>Windows: blue “Windows protected your PC” screen</b></summary>

<br>

SkyDrop isn't signed with a paid certificate. Click **More info**, then **Run anyway**.
</details>

<details>
<summary><b>Windows: the firewall permission</b></summary>

<br>

At the end of the installation, SkyDrop asks to be allowed through the firewall, then Windows asks you to confirm. Say yes: without it, other devices can't reach the PC. Only devices on your own network are allowed, never the internet. Windows shows an unknown publisher, because SkyDrop isn't signed with a paid certificate.

If you said no, run the installer again: it asks once more. You need an administrator account on the PC.
</details>

<details>
<summary><b>Android: “Update needed”, or a warning during installation</b></summary>

<br>

- **Update needed**: SkyDrop's screen relies on *Android System WebView*. Update it in the Play Store, then open SkyDrop again.
- **Unknown app, Play Protect**: Google doesn't know SkyDrop, since it isn't on the Play Store. Choose **More details**, then **Install anyway**.
- **Files permission**: only asked on Android 10 and earlier, to write to Downloads.
</details>

<details>
<summary><b>Mac: macOS refuses to open SkyDrop</b></summary>

<br>

This only happens with a downloaded copy, because SkyDrop isn't signed with a paid certificate.

Try to open it once, then go to System Settings → Privacy & Security → **Open Anyway**.
</details>

<details>
<summary><b>Mac: permissions to accept</b></summary>

<br>

macOS may ask for access to the **local network** and to the **Downloads** folder: accept both. SkyDrop is only ready once you have answered.

To change this later: System Settings → Privacy & Security → Local Network, or Files & Folders.

If the Mac's firewall is on: System Settings → Network → Firewall → Options → add SkyDrop with “Allow incoming connections”.
</details>

<details>
<summary><b>Two devices can't find each other</b></summary>

<br>

- Check that they are on the same network. A VPN or a guest Wi-Fi often prevents detection.
- Click **Enter the IP address** and type the one shown under the other device's code.
- On Android, keep SkyDrop on screen.
- Check that both have a recent version.
</details>

## Security

**Between two apps** (Mac, Windows, Android)
- TLS 1.3 connection. Each device accepts only the other's certificate, remembered when they were linked.
- Linking uses SPAKE2 with the 6-digit code. Three mistakes destroy the code. The `spake2` library has not been independently audited; it is only used while linking.
- Every file is verified with BLAKE3 before it appears in Downloads. Nothing is ever overwritten.

**With a browser**
- Also TLS 1.3, and only a browser linked with a code can exchange anything.
- It is one step below, though: the browser can't prove that it is really talking to your device, hence the warning. On a shared Wi-Fi (hotel, café), a targeted attack is possible, so avoid sending passwords there.

**Text**
- It is never displayed or written to disk, and a new text replaces the previous one.
- In the app, it is marked confidential, so that Mac and Windows clipboard histories ignore it and Android doesn't show it on screen. A browser can't do that: the text stays in the clipboard like any other.

SkyDrop uses ports **TCP 47820** (apps) and **47821** (browsers), and announces itself over mDNS (**UDP 5353**).

## Under the hood

SkyDrop is built with [Tauri 2](https://tauri.app), Rust and [Svelte](https://svelte.dev). Code comments are in French.

| Folder | Contents |
| --- | --- |
| `core/` | Network, files, linking and the browser page's server |
| `src-tauri/` | The app: `desktop.rs` for Mac and Windows, `android.rs` and `gen/android/` for Android |
| `src/` | The interface, shared by the apps and the browser page |

<details>
<summary><b>Build SkyDrop</b></summary>

<br>

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) (LTS) and:
- on Mac, Apple's tools: `xcode-select --install`
- on Windows, the [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/), with “Desktop development with C++” ticked

```bash
npm install
npm run app:build
```

The result is in `target/release/bundle/`. On Windows, use the installer: notifications only display properly for an installed app.

**Android**, from a Mac. You also need a JDK 17, the Android SDK (platform 36, NDK 28) and the Rust targets:

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi
npm run android
```

The `.apk` is signed with the key in `~/.skydrop-android/`, which is not in this repository. An update only installs over a version signed with the same key.

GitHub also builds the Windows installer on every push: **Actions** tab → latest successful run → **Artifacts** → `SkyDrop-Windows`. For the Mac version: **Actions** → **Build** → **Run workflow**.
</details>

<details>
<summary><b>Develop and test</b></summary>

<br>

| Command | What it does |
| --- | --- |
| `npm run app` | Runs the app in development |
| `npm run dev`, then `/demo.html?en` | The interface alone, with fake devices (`?en&tactile` for Android) |
| `cargo test -p skydrop-core` | Linking, transfers, dropouts, browser |
| `cargo test --release -p skydrop-core --test big -- --ignored --nocapture` | A 4.5 GB file |
| `cargo run --release -p skydrop-core --example peer -- <folder> [<address> <code>]` | A second “computer” in the terminal |

</details>
