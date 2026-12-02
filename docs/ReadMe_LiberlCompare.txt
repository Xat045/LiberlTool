Translation compare (LiberlCompare) 0.1: Trails in the Sky 1st Chapter / 2nd Chapter (remakes, PC)

WHAT IT DOES
  Shows the text of two languages side by side, line by line (usually the original on the left and the
  translation on the right), with search in both columns, a dictionary, the game's button icons and character
  portraits. The Checks tab lists translation errors: lost service codes and untranslated text.
  LiberlCompare only reads translation files and never writes to them.
  Requires a graphics card with OpenGL 2 or later.

──────────────────────────────── QUICK START

  1. The left field is the original, one of:
     • the game folder itself (the one with pac\steam): LiberlCompare unpacks the script_*.pac and
       table_*.pac archives by itself, up to a minute the first time and from the cache after that;
     • a LiberlTool project folder.
  2. The right field is the translation: a LiberlTool project folder with the translation, or a translation
     mod with .pac archives.
     You can drop folders on the window: the left half fills the left field, the right half the right one
     (two folders at once: the first goes left, the second right).
  3. Load. Type a word and press Enter.

──────────────────────────────── LOADING AND LANGUAGES

  • On start, LiberlCompare loads the last folders and opens where you stopped.
  • The load cache is the LiberlCompare_cache folder next to the program: unchanged files are not read again.
    Shift + Load reloads everything without the cache.
  • Above the button: how much is loaded; if a file could not be read, a red note appears there.
  • Column language. In the games and LiberlTool projects the text exists in several languages: JP, EN, DE,
    FR, ES, KO, SC (Simplified Chinese), TC (Traditional Chinese). The column header has buttons for the
    languages present in that folder; a click reloads the column in that language (fast from the cache).
    English is the default on the left; if both fields have the same folder, Japanese is on the right.
    The choice is remembered for each folder. A folder with one language has no buttons, only its name.
    The selected character, file and line stay after switching.
    The game folder itself gives English only; to get all languages, decompile the script_xx and table_xx
    archives of all languages with LiberlTool and load the project.
  • Lines are matched by the script structure, not by number: an extra line doesn't shift the others;
    table lines are matched by ID. "— empty —" means the line doesn't exist in that language.

──────────────────────────────── SEARCH AND TABLE

  • Enter or Search. Lines are shown if the word is in at least one column (or only in the chosen one).
    Several words find lines that have all of them. Whole words: mare finds "Mare" but not "Nightmare";
    Match case respects capital letters. The Cyrillic letters yo and ye count as one; all kinds of dashes,
    quotes and ellipses count as the same.
  • Blue marks the search match, yellow a dictionary word and its translation.
  • The File column: the file name, the line number and the speaker's portrait. Drag to resize the columns.
  • Right-click a line to copy the left column, the right one, both, or the file name.
    Double-click a cell for a field with the full text, to select and copy a part. F11: full screen.
  • Light and dark theme. RU / EN at the top of the window switches the interface language.
  • File type filter: dialogues .json and tables .xlsx.

──────────────────────────────── CHARACTERS

  The Characters button lists all speakers with a portrait and the number of lines. Click a character to see
  all their lines. One character under several IDs is shown as one row.

──────────────────────────────── DICTIONARY

  Choose a dictionary with the Choose button (.dat, .json or .txt: English = Russian): it highlights terms
  and their translation.
  Mark 'as in the dictionary' puts a green mark on lines where the translation matches the dictionary.

──────────────────────────────── CHECKS

  • Service codes: codes in the translation don't match the original; a broken line break.
  • Not translated: a scene line left untranslated, fully or partly; for a Japanese and English pair,
    Japanese text in the English files. Tables and the interface are not checked.
  • Placeholders: %d, %s, %.1f… where the translation doesn't have as many as the original.
  • No translation: the line is in the original but not in the translation ("— empty —" on the right);
    tables too.
  • Open in Compare (or a double-click) goes to the line. Not an error moves a finding to the Hidden window
    (you can restore it there); the list is kept in LiberlCompare_cache\LiberlCompare_hidden.txt.
  • Export to Excel saves the findings to .xlsx, one sheet per section.

──────────────────────────────── ICONS

  The Button icons button (it shows the chosen device) opens the Icons in the text window, then Show icons
  in the text: <I…> codes are drawn as the game's icons and buttons (on screen only; the files keep the codes).
  Game: the Sky 1st / Sky 2nd cards; with none chosen, the game of the left column is used.
  Devices: PlayStation (PS5), Xbox, Switch, Steam Deck, PlayStation 4, keyboard.
  A button can be assigned by position (on all gamepads at once) and a key separately; Ctrl+click makes
  a combination. Assignments are kept in LiberlCompare_buttons.txt next to the program.

──────────────────────────────── FILES NEXT TO THE PROGRAM

  LiberlCompare.ini            settings
  LiberlCompare_cache\         the load cache and the Not an error list
  LiberlCompare_buttons.txt    button assignments
  data.dat                     icons, buttons and portraits (required, don't delete it)
