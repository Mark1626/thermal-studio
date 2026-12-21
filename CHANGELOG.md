# Changelog

Notable changes to Thermal Studio, newest first. Each version's section is also its release notes on GitHub.

## 0.1.0 - 2026-12-21

The first release: a desktop app for Apple silicon Macs and an Android app for printing notes, photos and QR codes on the Seznik MiniX (a LuckJingle S1) 58 mm thermal printer over Bluetooth. Both apps share the same core, so a print comes out the same from either.

### Added

- **Markdown notes** with a live preview, in English and Tamil. The fonts are built in, so a note looks the same on every device. A fenced code block marked `qr` prints as a QR code.
- **Photos** prepared for thermal paper: Photo, Line art and Sketch presets, 15 dithering algorithms, and controls for levels, gamma, contrast, brightness, sharpening, rotation and cropping.
- **QR codes** for links, with an optional caption. They're drawn dot for dot so phone cameras read them reliably.
- **Templates**, notes with a few blanks to fill in. A Wi-Fi card, a checklist, a jar label and a contact card are built in. A calendar tracker and an action item tracker can be added from the official collection, and others from an `https://` link or a file. Added templates work offline.
- **Bluetooth printing** with no pairing needed. Choose your printer once and it's remembered. You can set the print density and the paper fed out afterwards, check the printer's battery and status, and prints longer than 200 mm ask before using the paper.
- **On Android**, share images, links or text to Thermal Studio from other apps. A shared link opens as a QR code with the page's title as its caption. HEIC and AVIF photos are supported.
- **On macOS**, drop an image, Markdown or template file onto the window to open it.
- A `thermal` command-line tool for previews and printing, for those who build from source.
