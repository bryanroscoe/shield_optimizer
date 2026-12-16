# Google Play listing assets

Run `npm run store-assets` from `v2/mobile/` (offline, about a minute). `listing.json` drives
everything and is the single source for the listing text: title, short and full description,
screenshot order, each screenshot's caption and alt text, and the feature graphic's tagline. The
command writes:

| File | Size | What it is |
| --- | --- | --- |
| `screenshots/01-….png` … `08-….png` | 1242×2208 (9:16), 24-bit PNG, no alpha | A caption over the real app screen, shown as a rounded card that runs off the bottom edge |
| `feature-graphic.png` | 1024×500, 24-bit PNG, no alpha | App name, small icon mark and `featureGraphic.tagline` on brand green beside two real app screens (Dashboard and Optimize) |
| `icon.png` | 512×512 32-bit RGBA, at most 1024 KB | The app icon's glyph from `src-tauri/icons/icon.svg` on a full-bleed square: every pixel opaque, no rounded corners. Play applies its own mask, so baked-in rounding shows as a white rim. The script squares off the rounded background rect at render time; `icon.svg` itself keeps its rounded corners for the launcher |
| `preview.png` | review sheet | Feature graphic, title, short description, the eight screenshots and the first paragraphs of the full description, laid out roughly like the Play page. Generated locally for review, gitignored and not committed; don't upload it |

Each screenshot entry in `listing.json` is
`{ "file", "screen", "headline", "subline"?, "accent"?, "alt" }`. `screen` names an entry in
`../screenshots/screens.mjs` (the same list `npm run screenshots` uses, plus store-only variants
such as `diagnostics-live`, `diagnostics-playback` and `remote-text`). `accent` is an optional word or phrase from the
headline drawn in the lime accent color. Headlines wrap to at most two lines; `subline` is
optional.

Screens are **simulated data rendered by the app's actual UI in Chromium**, not photographs or
evidence from a phone or TV. The fixture is gated behind `VITE_DEMO=1`; never set that flag for a
shipping build. The captured UI has no Android status bar, and none is faked. No image model,
device frames or third-party logos are used; type is the bundled Geist font.

Everything is rendered and checked in a temporary directory first; only a fully passing run
replaces the files in `store-listing/` (and removes screenshots no longer listed). A failed run
leaves the committed files untouched. The checks:

- Captions: Google asks that taglines take no more than **20% of the image**. The caption block
  (headline, subline and padding) is 440 px of the 2208 px canvas; the script measures it and
  fails if it grows past 20%, if a headline wraps to three lines, or if the text reaches the card.
- Wording: no "Best", "#1", "Top", "New", "Free", "Discount", "Sale", "Million Downloads" or calls
  to action such as "Install now" in the title, short description, captions or tagline, and no
  "Pro" or prices in captions or the tagline.
- Limits: title ≤ 30 characters, short description ≤ 80 (letters, digits, spaces and `, . ' & -`
  only), full description ≤ 4000, alt text ≤ 140, 2-8 screenshots.
- Images: exact pixel sizes, no alpha in screenshots or the feature graphic, screenshots ≤ 8 MB
  with the long side at most 2.3× the short side, icon ≤ 1024 KB with all four corners opaque and
  equal to its background color.

`tests/store-listing.test.mjs` (part of `npm test`) checks the committed `listing.json` and image
files: sizes, alpha, aspect, file size, icon corners, text lengths and wording. The caption-area and
line-wrap checks need rendering, so they run only during `npm run store-assets`.

Before uploading:

- Confirm the final signed artifact matches these screens and the feature claims in `listing.json`.
- Set the support email and check the publicly served privacy-policy URL. The Worker returns 503
  until its `PRIVACY_CONTACT_EMAIL` is configured; do not submit an unavailable policy.
- Keep the Console's $4.99 US one-time Pro product price separate from listing metadata; localized
  prices come from Play. No purchase or product activation is performed by the asset command.

## What's new (release notes)

`whats-new/<version>.txt` is the "What's new" text Play shows for that app version, in en-US:
`whats-new/0.1.7.txt` for `mobile-v0.1.7`, `whats-new/0.2.0-beta.1.txt` for a pre-release. The
version is `tauri.conf.json`'s, without the `+internal.N` that internal builds add. Write it for
the people installing the update, in plain words, from the Android-relevant changelog entries
since the last `mobile-v*` tag (`git log mobile-v<last>..main`).

`play-publish.py notes-check` validates every file here, and CI runs it on every change to this
folder (`mobile-release-preflight.yml`). Each file must be:

- UTF-8 plain text with LF line breaks: no HTML tags or entities, no Markdown (`**`, backticks,
  `[text](link)`, `#` headings), no tabs or invisible characters. Line breaks and `-` or `•`
  bullets show as typed.
- At most 500 characters, Play's limit, counted as Unicode characters with an emoji or other
  character outside the Basic Multilingual Plane counted twice, so a file that passes is within
  Play's count however it counts them. Blank lines and trailing spaces at the ends are dropped
  before counting and sending.
- Finished: `TODO`, `TBD`, `FIXME`, `XXX`, "placeholder", "lorem ipsum", `{{ }}` or a `<word>`
  placeholder fails the check.
- Named `<version>.txt`; any other file in this folder fails the check.

`python3 v2/mobile/scripts/play-publish.py notes-check --version 0.1.8` checks one version's file
and fails when it doesn't exist. How releases use these files, and how to change the text on a
release already on Play, is in `../RELEASE.md` ("What's new").

## Data safety

`data-safety.csv` is the app's whole Play Data safety declaration, in Play Console's export
format. `../scripts/play-data-safety.py` checks it and, with `--apply`, sends it over the Play API;
see `../RELEASE.md` ("Change the Data safety declaration") and `../PLAY-CONSOLE-WALKTHROUGH.md`
§2.2a for what each answer means.

The mobile release track is separate from desktop `v2-*` releases. See `../RELEASE.md` and
`../PLAY-CONSOLE-WALKTHROUGH.md` for artifact and Console gates.
