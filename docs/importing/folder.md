# Importing a folder of images

Photos or scans you made yourself, or images downloaded by other means:

```sh
ws import-folder --slug my-scans --title "My scans" --dir path/to/folder
```

- JPEG (`.jpg`, `.jpeg`) and PNG (`.png`) files are imported; other files are
  ignored.
- Pages are ordered by file name in natural order (`2.jpg` comes before
  `10.jpg`), so name the files in reading order.
- Each page's id and label come from its file name without the extension
  (`f1r.jpg` becomes page `f1r`). Those labels are what a transcription is
  matched against later.
- The images are copied into your library directory; the original folder is
  left untouched and is no longer needed.

Running the command again after adding or replacing images updates the
manuscript: new pages are added, changed images replace the old ones and
unchanged ones are skipped. Run `ws tiles --slug my-scans` afterwards; it
rebuilds tiles only for pages whose image changed.

Try it with the synthetic sample in this repository:

```sh
ws import-folder --slug sample --title "Sample codex" --dir samples/sample-codex
ws tiles --slug sample
```
