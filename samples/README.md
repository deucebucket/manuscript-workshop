# Samples

- `sample-codex/p1.jpg` ... `p3.jpg`: three synthetic pages drawn from random
  strokes by `make_sample.py`. They do not copy, trace or imitate any real
  manuscript or script. Dedicated to the public domain under
  [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).
- `sample-codex.txt`: a matching plain-text transcription with
  `--- page <label> ---` markers, also CC0.

```sh
ws import-folder --slug sample --title "Sample codex" --dir samples/sample-codex
ws tiles --slug sample
ws import-text sample samples/sample-codex.txt --layer transcription
```

To regenerate the images: `pip install pillow`, then `python3 samples/make_sample.py`.
