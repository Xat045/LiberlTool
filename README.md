# LiberlTool

**English** · [Русский](README_RU.md)

Building, extraction and proofreading of texts for the Trails in the Sky remakes (PC, Steam): The Legend of Heroes: Trails in the Sky 1st Chapter and 2nd Chapter.

| Program | What it does |
|---|---|
| **LiberlTool** (`LiberlTool.exe`) | Unpacks the game's `.pac` archives into editable files and builds your edits back into changed `.pac` archives. |
| **LiberlCompare** (`LiberlCompare.exe`) | Shows the text of two languages side by side, with search, a dictionary, button icons, character portraits and automatic translation checks. It only reads translation files and never writes to them. |

The interface is in English and Russian. It starts in English; the **RU / EN** button at the bottom of LiberlTool and at the top of LiberlCompare switches the language, and the choice is remembered. LiberlCompare's checks and dictionary are built around a Russian translation: they treat Cyrillic text as translated and compare English against Russian.

Both programs need Windows and a graphics card with OpenGL 2 or later.

## Contents

- [Screenshots](#screenshots)
- [Quick start](#quick-start)
- [LiberlTool](#liberltool-1)
- [LiberlCompare](#liberlcompare)
- [Command line](#command-line)
- [Building from source](#building-from-source)
- [Credits](#credits)
- [License](#license)

## Screenshots

LiberlTool:

![LiberlTool main window](docs/screenshot_tool.jpg)

![Choosing what to decompile](docs/screenshot_tool_files.jpg)

![Choosing the file format: textures, tables, files without text](docs/screenshot_tool_format.jpg)

![Choosing the project folder structure](docs/screenshot_tool_folders.jpg)

LiberlCompare:

![Comparing two languages line by line](docs/screenshot_compare.jpg)

![Japanese text next to the translation, switched with the language buttons](docs/screenshot_compare_jp.jpg)

![Translation checks](docs/screenshot_checks.jpg)

## Quick start

1. Download the archives from [Releases](../../releases) and unpack them anywhere. `data.dat` must stay next to `LiberlCompare.exe`: it holds the game icons and portraits shown in the text.
2. In LiberlTool, choose the game folder under **Game folder or files**, or drop the folder or `.pac` files on the window. The archives are in `pac\steam`.
3. In the **What to decompile** window, tick what you need.
4. Set the **Project folder (for editing)** and, on the **Building** tab, the **Output folder**. The output folder must not be the game folder.
5. Click **Decompile all** and edit the files in the project folder.
6. Click **Build** and tick the folders in the **What to build** window.
7. Copy the result into the game folder, replacing the files.

Keep a copy of the originals: Steam may restore the changed archives when it verifies the game files.

Full guides: [LiberlTool](docs/ReadMe_LiberlTool.txt), [LiberlCompare](docs/ReadMe_LiberlCompare.txt). In Russian: [LiberlTool](docs/ReadMe_LiberlTool_RU.txt), [LiberlCompare](docs/ReadMe_LiberlCompare_RU.txt).

## LiberlTool

### Supported games

| Game | Detected by |
|---|---|
| Trails in the Sky 1st Chapter | `sora_1st.exe` |
| Trails in the Sky 2nd Chapter | `sora_2nd.exe`, or `2nd Chapter` / `Sky-2` in a project folder name |

The game is detected automatically, or you can choose it in the **Game** list. If nothing is detected, 1st Chapter is assumed. Each game has its own project and output folders.

### What becomes what

| Content | In the game | For editing | Edit with |
|---|---|---|---|
| Dialogues and scripts | `script_*.pac` → `.dat` | `.json` | Notepad++ or any text editor |
| Tables (items, quests, names and more) | `table_*.pac` → `.tbl` | `.xlsx`, or `.json` with all fields | Excel or WPS; a text editor for `.json` |
| Textures | `.dds` | `.png`, or `.dds` as it is | Any image editor; for `.dds`, one with DDS support |
| Models, effects, sounds | | as they are | |

Text is decompiled in all the game's languages: Japanese and common files (`script`, `table`), English (`_en`), German (`_de`), French (`_fr`), Spanish (`_es`), Korean (`_ko`) and Chinese (`_sc`, `_tc`). In 2nd Chapter, textures are additionally LZ4-compressed in the archive; this is handled both ways automatically.

Rules for editing:

- **Dialogues:** translate only the text of the lines. Keep the service codes in curly and angle brackets in place, and don't touch the service fields.
- **Tables:** on the `Text` sheet, edit column B, and don't delete or reorder rows.
- **Textures:** save with transparency; better not to change the size.

### Decompiling

The **What to decompile** window lists the archives by section: text for translation, textures, voices, music and sounds, models, video and other. For each one it shows what is inside (scenes, tables, images), the language and the size. At the bottom you see how much the unpacked files will take and roughly how long it will take.

- **Quick choices:** **Text only**, **Text+textures**, **All**, **Clear all**.
- **File format:** textures as `.png` or `.dds`, tables as `.xlsx` or `.json`, and whether files without text go into the project.
- **Folder structure:** **As in the game** keeps the game's `pac\steam` folder, with one folder per archive. **By section** creates the section folders and puts the archive folders into them; the build finds them by itself.
- **File mask:** decompile only specific files, for example `c0100, t_item, c01*`.
- **Your edits are safe:** files you have already edited are not overwritten when you decompile again.

### Building

Each project folder is built back into its `.pac` archive (`script_en` → `script_en.pac`), and only archives with changes are rebuilt. The archives are built from the game's originals, so the output folder must be a separate folder. Without edits, files build byte-for-byte identical to the originals.

Safety checks:

- Disk space is checked before writing.
- An archive is written through a temporary file, so if writing fails, the previous archive stays intact.
- After writing, the archive is opened again and every file is compared with the built one. A broken archive shows up in the log at once.

## LiberlCompare

### Loading

Each of the two fields accepts:

- the game folder itself (the one with `pac\steam`): the `script_*.pac` and `table_*.pac` archives are unpacked automatically, up to a minute the first time and from the cache after that;
- a LiberlTool project folder (`.json`, `.xlsx`);
- a translation mod with `.pac` archives.

Click **Load**, or drop the folders on the window. On the next start the program reopens where you stopped.

For a LiberlTool project with several languages decompiled, the column header has buttons for them (JP, EN, DE, FR, ES, KO, SC, TC); the game folder itself gives English only. A click reloads that column in the chosen language. English is the default on the left; if both fields have the same folder, Japanese is on the right. The selected character, file and line stay after switching.

Lines are matched by the script structure, not by number, so an extra line doesn't shift the others. Table lines are matched by ID.

### Search

- Lines are found if the word is in either column, and several words find lines that have all of them.
- **Whole words** and **Match case** narrow the search. The Cyrillic letters yo and ye count as one, and all kinds of dashes, quotes and ellipses count as the same.
- The **File** column shows the file, the line number and the speaker's portrait.
- **Characters** lists all speakers with a portrait and the number of lines; a click shows all their lines.
- Right-click a line to copy the left column, the right one, both, or the file name.

### Dictionary

Choose a dictionary with the **Choose** button (`.dat`, `.json` or `.txt`, for example `Bracer = translation`). It highlights terms and their translation. **Mark 'as in the dictionary'** turns a line green when the translation uses the dictionary's words.

### Checks

| Section | What it finds |
|---|---|
| **Service codes** | Color `<C…>`/`</C>`, codes `{11}{…}`, `{16}`, `{7}`, tags `<K>`, `<E…>`, `<B>` and others that don't match the original; a broken line break (`\` without `n`) |
| **Not translated** | Scene lines left untranslated, fully or partly; for a Japanese and English pair, Japanese text left in the English files. Tables and the interface are not checked |
| **Placeholders** | `%d`, `%s`, `%.1f` where the count differs from the original |
| **No translation** | Lines that are in the original but missing from the translation, tables included |

- **Open in Compare** goes to the line, and **Not an error** hides a finding. Hidden findings can be restored.
- **Export to Excel** saves the findings to `.xlsx`, one sheet per section.

### Icons

`<I…>` codes can be shown as the game's icons and buttons: PlayStation (PS5), Xbox, Switch, Steam Deck, PlayStation 4 and keyboard. A button can be assigned by position for all gamepads at once, and a key separately. This affects the display only, and nothing is written to the files.

### Hotkeys

| Keys | Action |
|---|---|
| Ctrl+F | Go to the search field |
| Enter | Search |
| F5 / Shift+F5 | Reload / reload without the cache |
| Ctrl+1 / Ctrl+2 | The Compare / Checks tab |
| Ctrl+C | Copy the clicked column |
| Ctrl+wheel, Ctrl+plus/minus, Ctrl+0 | Table text size |
| F11 | Full screen |
| Esc | Close a window or menu, or leave full screen |

## Command line

```
LiberlTool decompile --game <game folder or .pac file> --proj <project folder>
           [--title sky1|sky2] [--types scena,tables,textures,other] [--mask t0100,t_name]
           [--overwrite] [--dds] [--tables-json] [--keep-failed]
LiberlTool compile   --proj <project folder> --out <output folder> --game <game folder>
           [--title sky1|sky2] [--changed] [--no-check]
LiberlTool extract   --game <game folder> --proj <folder> --mask chr5000*
LiberlTool file <file> [sky1|sky2]
```

`extract` copies files out of the archives as they are. `file` converts one file there and back: `.dat`, `.tbl` and `.dds` to `.json`, `.xlsx` and `.png`, and back. For `.xlsx` and `.png`, the original with the same name must be next to it; the result gets `_new`, and the original is kept. `--dds` keeps textures as `.dds`, and `--tables-json` writes tables to `.json` with all fields.

## Building from source

You need Windows, [Rust](https://rustup.rs) and Visual Studio Build Tools with a Windows SDK. The toolchain version is set in `rust-toolchain.toml`.

The source code has comments in English and Russian that explain what each part does.

```
cargo build --release -p liberl-tool
```

The programs appear in `target\release`. LiberlCompare's `data.dat` is not in the repository because it holds images taken from the games; it is included in the release archives. Without it, the icons and portraits are not shown.

## Credits

LiberlTool and LiberlCompare are made by **XaT** ([Xat045](https://github.com/Xat045)) and **Kolendi** ([Kolendi7](https://github.com/Kolendi7)).

This project includes modified copies of these libraries in the `libs` folder. All credit for them goes to their authors:

- **Kyuuhachi**, Ingert: `ingert`, `ingert-syntax`.
- [KuroTools](https://github.com/nnguyen259/KuroTools) (MIT): table schemas.
- [Lucide](https://lucide.dev): interface icons, see [the license](tool/src/icons/LICENSE).

The Legend of Heroes and all game assets belong to Nihon Falcom. This is an unofficial fan project, and you need your own copy of the games.

## License

The code of this project is released under the [MIT license](LICENSE). The libraries in `libs` remain the work of their authors (see [Credits](#credits)), and the interface icons are under the [Lucide license](tool/src/icons/LICENSE).
