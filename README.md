<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="112" alt="">

# SkyDrop

**Send files from one device to another, straight over your Wi-Fi.**<br>
Mac, Windows, iPhone and Android. No account, no cloud, no cable.

<img src="docs/computer.png" width="860" alt="SkyDrop on a computer: the device list, a transfer in progress and a parcel received at night">

</div>

## At a glance

- **Fast**: files go directly from one device to the other, at the speed of your network.
- **Simple**: drop a file or a folder on the window. It leaves right away and lands in Downloads.
- **Link once**: a 6-digit code the first time, then nothing more to do.
- **Nothing to install on the phone**: it's a web page, served by your computer.
- **Dropouts are fine**: the transfer waits, then picks up where it left off.
- **Text too**: copy a link or some text, and it reaches the other device without ever being displayed.
- **Private**: everything is encrypted and nothing leaves your network.

SkyDrop speaks English and French, and follows your system's language.

<div align="center">
<img src="docs/sending.gif" width="300" alt="Animation: the plane picks up the parcel and flies away">
</div>

## Install

| Device | How |
| --- | --- |
| **Windows** 10 or 11 | Open the installer (`…-setup.exe`) |
| **Mac** (Apple silicon, macOS 12 or later) | Drag SkyDrop into Applications |
| **iPhone, iPad, Android** | Nothing to install, [a web page is all you need](#link-a-phone) |

The first time you open it, your computer asks a question or two. They are all explained in [Troubleshooting](#troubleshooting).

## Link two computers

1. Open SkyDrop on both computers, connected to the same network.
2. On either one, type the code shown by the other.

That's it. From then on, they find each other every time. Both need the same version of SkyDrop.

## Link a phone

<div align="center">
<img src="docs/phone.png" width="860" alt="The SkyDrop page on a phone: the code, the home screen, a transfer and a received parcel">
</div>

1. Connect the phone to the same Wi-Fi as the computer.
2. Find the address shown in SkyDrop, for example `192.168.1.20:47821`. If a device is already linked, click its name at the top, then **Link a device**.
3. Open that address in the phone's browser.
4. A [security warning](#phone-warning) appears. That's expected, continue.
5. Type the 6-digit code, then add the page to your bookmarks.

Keep the page open during a transfer. Each computer has its own address: with two computers, keep one bookmark for each.

## Use SkyDrop

**Send.** Drop files or folders on the window. On the phone, tap the big “+”.

**Choose the device.** Click the name at the top. The list holds up to 4 devices, and is also where you add or remove them.

**Receive.** On a computer, everything lands in Downloads; click the parcel to open it. On a phone, tap the parcel to save it: several files arrive together in a `.zip`.

**Send text.** Copy it, then click the small sheet of paper at the bottom right (or press Cmd+V / Ctrl+V in the window). On the other side, one click on the received sheet copies it. The limit is 1 MB.

**One transfer at a time.** This is by design: other devices see “Busy”, and their turn comes right after.

**If the connection drops.** The transfer resumes by itself. If SkyDrop was closed on the sending computer, send the same file again within 24 hours: it continues where it left off.

## Troubleshooting

<a id="phone-warning"></a>

<details>
<summary><b>iPhone: “This Connection Is Not Private”</b></summary>

<br>

This is expected. The connection is encrypted, but the page comes from your computer rather than a known website, so Safari can't verify its identity.

Tap **Show Details**, then **visit this website**, and confirm.

Do this at home, on your own Wi-Fi.
</details>

<details>
<summary><b>Android: “Your connection is not private”</b></summary>

<br>

Same reason as on iPhone. In Chrome, tap **Advanced**, then **Proceed to** the address.
</details>

<details>
<summary><b>iPhone: the page stays blank or never finishes loading</b></summary>

<br>

- Use the numeric address shown by SkyDrop. Safari silently blocks the page when it is opened with the computer's name (`….local`).
- Check that the phone is on the same Wi-Fi, without a VPN and not on a guest network.
</details>

<details>
<summary><b>The phone's bookmark no longer works</b></summary>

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
<summary><b>Windows: the firewall asks for permission</b></summary>

<br>

Tick **Private networks**, then click **Allow access**. Without it, other devices can't reach the PC.

Also check that your network is set to **private**: Settings → Network & internet → your connection → Network profile type.

If the window never appeared, or was refused: Windows Security → Firewall & network protection → Allow an app through firewall → SkyDrop → Private.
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
<summary><b>The two computers can't find each other</b></summary>

<br>

- Check that they are on the same network. A VPN or a guest Wi-Fi often prevents detection.
- Click **Enter the IP address** and type the one shown under the other computer's code.
- Check that both have the same version.
</details>

## Security

**Between two computers**
- TLS 1.3 connection. Each computer accepts only the other's certificate, remembered when they were linked.
- Linking uses SPAKE2 with the 6-digit code. Three mistakes destroy the code. The `spake2` library has not been independently audited; it is only used while linking.
- Every file is verified with BLAKE3 before it appears in Downloads. Nothing is ever overwritten.

**With a phone**
- Also TLS 1.3, and only a phone linked with a code can exchange anything.
- It is one step below, though: the browser can't prove that it is really talking to your computer, hence the warning. On a shared Wi-Fi (hotel, café), a targeted attack is possible, so avoid sending passwords there.

**Text**
- It is never displayed or written to disk, and a new text replaces the previous one.
- On Mac and Windows, it is marked confidential so that clipboard histories ignore it. A browser can't do that: on a phone, the text stays in the clipboard.

SkyDrop uses ports **TCP 47820** (computers) and **47821** (phones), and announces itself over mDNS (**UDP 5353**).

## Under the hood

SkyDrop is built with [Tauri 2](https://tauri.app), Rust and [Svelte](https://svelte.dev). Code comments are in French.

| Folder | Contents |
| --- | --- |
| `core/` | Network, files, linking and the phone page's server |
| `src-tauri/` | The desktop app |
| `src/` | The interface, for computers and phones |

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

GitHub also builds the Windows installer on every push: **Actions** tab → latest successful run → **Artifacts** → `SkyDrop-Windows`. For the Mac version: **Actions** → **Build** → **Run workflow**.
</details>

<details>
<summary><b>Develop and test</b></summary>

<br>

| Command | What it does |
| --- | --- |
| `npm run app` | Runs the app in development |
| `npm run dev`, then `/demo.html?en` | The interface alone, with fake devices |
| `cargo test -p skydrop-core` | Linking, transfers, dropouts, phone |
| `cargo test --release -p skydrop-core --test big -- --ignored --nocapture` | A 4.5 GB file |
| `cargo run --release -p skydrop-core --example peer -- <folder> [<address> <code>]` | A second “computer” in the terminal |

</details>
