# egui_icons

[![egui_ver](https://img.shields.io/badge/egui-0.36-blue)](https://github.com/emilk/egui)
[![Latest version](https://img.shields.io/crates/v/egui_icons.svg)](https://crates.io/crates/egui_icons)
[![Documentation](https://docs.rs/egui_icons/badge.svg)](https://docs.rs/egui_icons)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-success.svg)](https://github.com/rust-secure-code/safety-dance/)
[![License](https://img.shields.io/crates/l/egui_icons.svg)](https://crates.io/crates/egui_icons)

Material Icons and Pictogrammers Material Design Icons (MDI) font integration for [egui](https://github.com/emilk/egui).

[content]:<>

## Overview

`egui_icons` bundles comprehensive icon sets directly into your `egui` application:

1. **Google Material Symbols (Rounded)** – Official modern Material Symbols with Filled and Outlined variants.
   - Catalog: [Google Fonts Material Symbols](https://fonts.google.com/icons)
2. **Pictogrammers Material Design Icons (MDI)** – Over 7,000+ community icons including extensive brand logos, hardware, development symbols, and UI controls.
   - Catalog: [Pictogrammers MDI](https://pictogrammers.com/library/mdi/) / [pictogrammers.github.io](https://pictogrammers.github.io/)

---

## Quickstart

### 1. Add dependency

In your `Cargo.toml`:

```toml
[dependencies]
egui_icons = "0.8"
```

### 2. Initialize in your app

Register the fonts during application setup:

```rust,ignore
fn new(cc: &eframe::CreationContext<'_>) -> Self {
    // Register Material Symbols and Pictogrammers MDI fonts:
    egui_icons::initialize(&cc.egui_ctx);

    Self::default()
}
```

### 3. Use icons in UI

Icons implement conversion into `egui::WidgetText`, `egui::RichText`, and `&str`, allowing direct use in widgets:

```rust,no_run
use egui_icons::icons::*;

fn my_ui(ui: &mut egui::Ui) {
    // Google Material Symbols (Filled by default)
    ui.button(ICON_ADD);
    ui.label(ICON_SETTINGS);

    // Pictogrammers MDI Icons (Universal ICON_* or dedicated MDI_* namespace)
    ui.button(MDI_ACCOUNT);
    ui.button(MDI_GITHUB);
    ui.label(ICON_REACT);

    // Custom formatting with RichText
    ui.label(ICON_FAVORITE.rich_text().size(20.0).color(egui::Color32::RED));

    // Frameless helper button
    egui_icons::icon_button(ui, ICON_SEARCH);
}
```

---

## Icon Namespaces

All icons are exported in `egui_icons::icons::*` using uppercase snake-case identifiers:

| Identifier Prefix | Source | Description & Examples |
| :--- | :--- | :--- |
| `ICON_<NAME>` | Universal | Unified namespace containing both Google Material Symbols and Pictogrammers MDI. E.g., `ICON_HOME`, `ICON_EDIT`, `ICON_GITHUB`, `ICON_RUST`. |
| `MDI_<NAME>` | Pictogrammers MDI | Dedicated namespace specifically for Pictogrammers MDI icons to avoid any naming conflict. E.g., `MDI_ACCOUNT`, `MDI_BLUETOOTH`, `MDI_DATABASE`. |

---

## Features

| Feature | Description | Default |
| :--- | :--- | :---: |
| `filled` | Includes Google Material Symbols Filled font variant. | **Yes** |
| `outline` | Includes Google Material Symbols Outline font variant. | No |
| `compressed` | Compresses embedded fonts using DEFLATE at compile time. | No |

### Using Outlined Variants

Enable the `outline` feature in your `Cargo.toml`:

```toml
[dependencies]
egui_icons = { version = "0.8", features = ["outline"] }
```

Then switch styles using `.outlined()` or `.filled()`:

```rust,ignore
use egui_icons::icons::*;

fn my_ui(ui: &mut egui::Ui) {
    ui.button(ICON_STAR);             // Filled (default)
    ui.button(ICON_STAR.outlined());    // Outlined
}
```

### Compression (`compressed`)

- Embeds fonts compressed via DEFLATE, expanding at runtime to minimize native binary size.
- **Note on WASM**: Not recommended for WebAssembly targets, as transport compression (gzip/brotli) is already applied by web servers and decompression code adds overhead.

---

## Advanced Font Setup

If you prefer custom font registration rather than calling `initialize(&ctx)`:

```rust,no_run
let ctx = egui::Context::default();

// Add individual font inserts with custom priority / settings:
ctx.add_font(egui_icons::font_insert());
#[cfg(all(feature = "filled", feature = "outline"))]
ctx.add_font(egui_icons::font_insert_outlined());
ctx.add_font(egui_icons::font_insert_mdi());
```

---

## Icon Catalogs & Attribution

- **Google Material Symbols**: [https://fonts.google.com/icons](https://fonts.google.com/icons) (Licensed under [Apache License 2.0](http://www.apache.org/licenses/LICENSE-2.0))
- **Pictogrammers Material Design Icons**: [https://pictogrammers.com/library/mdi/](https://pictogrammers.com/library/mdi/) / [https://pictogrammers.github.io/](https://pictogrammers.github.io/) (Licensed under [SIL Open Font License 1.1 / Apache 2.0](https://pictogrammers.github.io/))
- **egui_icons**: Licensed under [MIT](https://crates.io/crates/egui_icons).
