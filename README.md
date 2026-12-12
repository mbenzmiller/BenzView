[ENTIRELY VIBE-CODED]

BenzView

A fast, lightweight desktop comic and manga reader built in Rust with eframe/egui.

Features

• Format Support: Opens .cbz, .zip, .cbr, .rar, .7z, image folders, or standalone images (JPG, PNG, WebP, BMP, and animated GIFs).
• Flexible Reading Modes: Single-page view, 2-page spread mode with automatic height normalization, Cover Page offset, and Manga Mode (right-to-left).
• Smooth Performance: Keeps ZIP archives open in memory and preloads adjacent pages asynchronously on a background thread.
• Viewing & Inspection Tools: Fit-to-Window/Width/Height/Original scaling, smooth zoom and pan, 90° rotation, and a hold-to-zoom Magnifier Loupe.
• Quick Workflow: Drag-and-drop file/folder opening, clipboard copy (Ctrl+C) for single pages or combined spreads, and automatic reading progress & settings persistence.

Installation


Prerequisites

• Rust & Cargo
• Optional: 7z (p7zip / 7zip) on your PATH for .7z, .cbr, and .rar archives.

Build from Source

bash
git clone https://github.com/mbenzmiller/benzview.git
cd <your-repo>
cargo build --release
install -m 755 target/release/benzview ~/.local/bin/benzview

Usage

Launch the app from your terminal or pass a file or folder directly:
bash
benzview
benzview /path/to/volume.cbz
Use code with caution.
You can also drag and drop any supported archive, image, or folder directly onto the window.

Keyboard & Mouse Shortcuts


Action	Shortcut
Next / Previous Page
	Right / Left Arrow, Space / Backspace, Mouse Wheel
Single / 2-Page Spread
	1 / 2
Toggle Manga Mode (RTL)
	M
Toggle Cover Page Offset
	C
Fit Window / Width / Height / Original
	W / H / E / O
Zoom In / Out / Reset
	+ / - / 0 (or Ctrl + Scroll)
Rotate Left / Right
	[ / ]
Magnifier Loupe
	Hold Z or Right-Click
Copy Current Page / Spread
	Ctrl+C
Fullscreen
	F or F11
Open File / Folder
	Ctrl+O / Ctrl+Shift+O
