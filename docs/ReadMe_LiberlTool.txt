LiberlTool 0.1: decompiles and builds the files of the Trails in the Sky remakes (PC)
  The Legend of Heroes: Trails in the Sky 1st Chapter
  The Legend of Heroes: Trails in the Sky 2nd Chapter

WHAT IT DOES
  Unpacks the game's .pac archives (the pac\steam folder) into ordinary files for translation (dialogues .json,
  tables .xlsx, textures .png) and builds your edits back into changed .pac archives.
  Without edits, files build byte-for-byte identical to the original.
  Translation comparison is a separate program, LiberlCompare.exe.
  Requires a graphics card with OpenGL 2 or later (any ordinary one; it may not start in a virtual machine).

──────────────────────────────── QUICK START

  The window has two tabs, Decompile and Building. They share the project folder and the file mask, and one log.

  1. Decompile tab. Game folder or files: Browse… and choose the game folder. You can also drop the game
     folder or .pac files on the window.
  2. The What to decompile window opens. Tick what you need, Next for the file format, Next for the folder
     structure, Done.
  3. Project folder (for editing) is the project folder; on the Building tab, Output folder is a separate folder.
  4. Decompile all (or Decompile selected), then edit the files in the project folder.
  5. Building tab: Build, tick the folders in the What to build window, Build.
     Copy the result into the game folder, replacing the files. KEEP A COPY OF THE ORIGINALS
     (Steam may "repair" changed archives when it verifies the files).

──────────────────────────────── GAME

  Detected automatically: sora_1st.exe is 1st Chapter, sora_2nd.exe is 2nd Chapter. For a project folder,
  by the game mark saved in the project and by the folder name ("2nd Chapter", "Sky-2"…). The detected game
  is shown above Game folder or files on the right; you can also choose it in the Game list.
  If nothing is detected, 1st Chapter is assumed.

──────────────────────────────── DECOMPILING

  The What to decompile window (opens by itself after you choose a folder; again with the Files: N of M button):
  • archives by section: Text for translation, Textures, Voices, Music and sounds, Models, Video, Other;
    each shows what is inside (scenes, tables, images), the language and the size;
  • text is decompiled in all the game's languages: script / table are Japanese and common files,
    script_en / table_en English, and also German (_de), French (_fr), Spanish (_es), Korean (_ko) and Chinese
    (_sc simplified, _tc traditional). You can compare them with the translation in LiberlCompare;
  • everything is ticked by default; quick choices: Text only, Text+textures, All, Clear all;
    the tick at a section ticks the whole section;
  • at the bottom: how much is selected, how much space the unpacked files will take and roughly how long
    it will take (the time appears after the first decompile on this computer; the program remembers its speed).
  File mask decompiles only specific files: c0100, t_item, c01* (comma-separated; empty means all).
  Files you have already edited are not overwritten when you decompile again.

  The second step, File format:
  • Textures: .png (ordinary images, any editor; compressed back when building) or .dds
    (as in the game: faster and lossless, needs an editor with DDS support). Rare formats are always .dds.
  • Tables: .xlsx (only the text for translation, the original next to it) or .json (all fields: text and
    numbers with field names; records can't be added or removed).
  • Files without text (models, map scenes, sounds): leave them out of the folder (the build takes them
    from the game) or copy them as they are (if you want to change them).
  • If a file can't be decompiled: copy it as it is (with a warning in the log) or skip it.

  The third step, Folder structure (the preview on the right shows the project folder):
  • As in the game: the game's pac\steam folder, and each archive becomes a folder with the same name:
    Project\pac\steam\script_en\scena\...\*.json   <- from script_en.pac
    Project\pac\steam\table_en\t_item.xlsx          <- from table_en.pac
  • By section: the program creates the section folders in the project (the same as in What to decompile),
    and each archive goes into its own folder inside its section:
    Project\Text for translation\script_en\scena\...\*.json
    Project\Textures\...
  If the project already has section folders, decompiling uses them by itself and the build finds them.
  Folders that are already decompiled stay where they are.
  Don't touch the service files (.kiseki_* files, _original folders).
  The choice is remembered and preselected next time.

──────────────────────────────── WHAT BECOMES WHAT

  dialogues and scripts   .dat -> .json  (Notepad++)
  tables                  .tbl -> .xlsx  (Excel; tables without text are not exported) or .json
  textures                .dds -> .png   (or as they are, .dds)
  everything else (models, effects, sounds) stays as it is.
  In 2nd Chapter, textures in the archive are additionally compressed (LZ4): they are decompressed when
  decompiling and compressed back when building, with nothing to do on your side.

  Dialogues (.json): translate only the text of the lines. Keep the service codes in curly and angle brackets
  in place, and don't touch the service fields.
  Tables (.xlsx): the Text sheet: A is where the string is, B the text (edit it), C the original.
    Don't touch the service columns and sheets, and don't delete or reorder rows.
  Textures (.png): save with transparency; better not to change the size.

──────────────────────────────── BUILDING

  Building rebuilds the archives: each project folder is built back into its .pac archive
  (script_en -> script_en.pac); only archives with changes are rebuilt.
  These games have no mods folder, so there is no build "as one mod".
  Output folder must be another folder, not the game folder: archives are built from the game's originals.
  The What to build window: project folders by the same sections and how many files changed in each.
  Only changed files of the ticked folders are built. File mask works here too.
  Safety checks:
  • disk space is checked before writing;
  • an archive is written through a temporary file: if writing fails, the previous archive stays intact;
  • after writing, the archive is opened again and every file is compared with the built one;
    a broken archive shows "✖" in the log and "errors N" in the summary.

──────────────────────────────── WINDOW

  • At the bottom: the Help and Log tabs (time, message; errors in red, Done in green).
  • Open project, Open output: the folders in Explorer.
  • Pause: the current file is finished, the next one doesn't start; Continue resumes from the same place.
    Stop ends the work (when you close the window, the program waits until the current file is written).
  • RU / EN at the bottom right switches the interface language; the light / dark theme button is at the top right.

──────────────────────────────── FILES NEXT TO THE PROGRAM

  LiberlTool.ini: settings (folders, mask, format, decompile and build speed); LiberlTool.log: the log.
