# BenzView

A fast, lightweight manga and comic viewer written in Rust using `eframe` and `egui`.

BenzView provides a smooth reading experience with support for many archive formats and image types, optimized for both manga (RTL) and comics (LTR).

## Features

- **Extensive Format Support**: Read `.cbz`, `.zip`, `.cbr`, `.rar`, `.cb7`, `.7z` archives, as well as `.jpg`, `.png`, `.webp`, `.gif`, and `.bmp` images.
- **Manga/Comic Optimized**: 
    - Supports Right-to-Left (RTL) reading mode for manga.
    - Toggle between single page and two-page spread mode.
    - Cover page offset support.
- **Smooth Viewing**:
    - Smooth zooming and panning.
    - High-quality magnifying loupe for detail inspection.
    - Hardware-accelerated rendering.
- **User Friendly**:
    - Remembers your window size and reading history.
    - HUD with page progress and a bottom scrubber for quick navigation.
    - Drag and drop support for opening files and folders.
- **Clipboard Integration**: Copy current page images directly to your clipboard.

## Installation

You will need the [Rust toolchain](https://rustup.rs/) installed.

```bash
# Clone this repository
git clone https://github.com/yourusername/manga-reader.git
cd manga-reader

# Build and run
cargo run --release
```

## Usage

### Controls

| Key / Action | Description |
| :--- | :--- |
| **Left / Right Arrows** | Turn pages (adapts to RTL/LTR) |
| **Mouse Wheel** | Flip pages |
| **Ctrl + Mouse Wheel** | Zoom in / out |
| **Left-Click + Drag** | Pan zoomed page |
| **Double-Click / 0** | Reset zoom & pan |
| **2** | Toggle 1-Page / 2-Page Spread |
| **C** | Toggle Cover Page Offset |
| **R** | Toggle RTL (Manga) / LTR (Comic) mode |
| **W** | Cycle Fit modes (Window / Width / Height / Original) |
| **H** | Toggle HUD & bottom page scrubber |
| **F** | Toggle Fullscreen |
| **M** | Toggle click-to-turn-page |
| **S** | Toggle saving reading history |
| **[ / ]** | Rotate page 90° left / right |
| **F1 / ?** | Show/Hide help menu |
| **Ctrl + C** | Copy current image to clipboard |

### Mouse Controls

- **Right-Click + Hold**: Uses a 2.5x magnifying loupe for detailed viewing.
- **Drag**: Pan around when zoomed in.

## Contributing

Contributions are welcome! Please feel free to submit a Pull Request.

## License

[Specify your license here, e.g., MIT]
