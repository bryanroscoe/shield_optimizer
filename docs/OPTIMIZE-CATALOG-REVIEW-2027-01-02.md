# Optimize catalog review — 2027-01-02

Fourteen previously unreviewed exact package IDs assessed: **accepted 8 (optional Caution), held 6**.
Pinned CleanYourTV source commit: `4f3576552871be4485e3e093220687adbc576028`.
Remote `main` and this T3-managed checkout (`t3/expand-reviewed-optimize-catalog-two-4`)
started at `7f23c6e19ed0bb8ebd2629157b5c0beba71dc7d3`. No open catalog PR or
competing active catalog work was found; sole ownership is recorded in the durable
task manifest. Free space measured at start: 30 GiB on `/System/Volumes/Data`;
clean 47 MiB checkout with no local `node_modules` or native Rust targets present.

The implementation agent and exactly one independent read-only reviewer (both
Antigravity Gemini 4 Neon with `thought_level=high`, `executedModel: gemini-4-neon-high`)
independently verified repository absence, exact CleanYourTV observations and counts,
primary developer/vendor/Play Store/RuStore evidence, dependencies, removal/recovery
consequences and enforceable applicability. Both agree on all fourteen dispositions,
including live HTTP reconciliation: confirming live Play Store HTTP 200 and TV form
factor for `com.discovery.dplay`, `br.com.claro.now.smarttvclient`, `tv.sweet.tvplayer`,
`com.rma.speedtesttv`, `com.upst.hayu`, `com.kick.mobile`, and `com.figc.vivoazzurrotv`;
confirming Play Store HTTP 404 across RU and US for `tv.okko.androidtv` so it enters
as Disable-only (`play_store: false`, `defunct` unset, anchored on official RuStore
and `okko.tv`, matching `ru.more.play`); confirming Play Store HTTP 404 across 10
regions (ID, MY, TH, IN, US, SG, PH, AE, ZA, CA) for held `in.startv.hotstar.dplus.tv`;
disambiguating display names (`discovery+ (Europe / Dplay)`, `Okko (Android TV)`,
`Internet Speed Test (Red Mango)`); and disclosing the TIM TIMVISION operator OTA
(`com.technicolor.app.ota`) re-push caveat on `com.figc.vivoazzurrotv`.

## Accepted optional Caution entries (8)

Per the active scheduled batch rules, all eight exact IDs enter
`v2/crates/core/data/app-lists/common.json` as optional **Disable suggestions**
(`risk: medium` → Caution, `method: disable`, `review: true`,
`default_optimize: false`, `default_restore: false`, initial Keep). Seven have
verified live Android TV Play Store listings (`play_store: true`), allowing the
UI's existing explicit Uninstall option alongside Disable (Disable suggestions,
not Disable-only controls); `tv.okko.androidtv` sets `play_store: false`
(Disable-only, `defunct` unset) because live Play Store returned HTTP 404 across
RU and US (primary binding is through official RuStore and `okko.tv`). No Safe
verdict, default action, source-profile matching or model/firmware/hardware
certification is added.

- **`com.discovery.dplay` (`discovery+ (Europe / Dplay)`)** — 1 active
  ([TCL 75P8K:73](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-75p8k/debloat.txt#L73)),
  1 commented
  ([TCL Q7C Google TV:224](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q7c-google-tv/debloat.txt#L224)),
  0 note across **2 unique profiles** (TCL; Google TV 12, Google TV 14; 2 total
  lines; 0 unindexed exact-ID hits). The exact live
  [discovery+ Play Store listing](https://play.google.com/store/apps/details?id=com.discovery.dplay)
  (Discovery Digital / Warner Bros. Discovery; live HTTP 200 with Phone, TV and
  Tablet form factors) and [discoveryplus.com](https://www.discoveryplus.com/)
  establish the international / European discovery+ streaming app (formerly
  Dplay; distinct from `com.discovery.discoveryplus.androidtv`,
  `com.discovery.discoveryplus.mobile`, `com.discovery.dsctve` and held
  `com.discoveryplus.tv.android`). Disabling does not cancel a discovery+
  subscription or delete an account; regional Play Store availability and local
  market transitions (such as markets consolidated into Max) still apply.
  Category `streaming`, `play_store: true`.
- **`br.com.claro.now.smarttvclient` (`Claro tv+`)** — 1 active
  ([TCL 65C7K Google TV:67](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65c7k-google-tv/debloat.txt#L67)),
  2 commented
  ([TCL 43S5K:191](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-43s5k/debloat.txt#L191),
  [TCL G07 Google TV:222](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g07-google-tv/debloat.txt#L222)),
  0 note across **3 unique profiles** (TCL; Google TV 11, Google TV 14; 3 total
  lines; 0 unindexed exact-ID hits, plus 3 `Claro TV+` prose mentions). The
  exact live
  [Claro tv+ Play Store listing](https://play.google.com/store/apps/details?id=br.com.claro.now.smarttvclient)
  (Claro Brasil; live HTTP 200 with TV form factor),
  [clarotvmais.com.br](https://www.clarotvmais.com.br/) and
  [claro.com.br](https://www.claro.com.br/) establish Claro Brasil's standalone
  Android TV streaming client (formerly NOW / Claro NOW; distinct from mobile
  `br.com.claro.nowlibra` and Claro Colombia `com.nagra.ion.claroco`). Disabling
  does not cancel a Claro tv+ or Claro TV subscription or delete an account;
  regional Play Store availability (Brazil) still applies. Category `streaming`,
  `play_store: true`.
- **`tv.okko.androidtv` (`Okko (Android TV)`)** — 1 active
  ([Thomson T32RTL6000:49](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/thomson-t32rtl6000/debloat.txt#L49)),
  1 commented
  ([Thomson ATV R1:87](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/thomson-atv-r1/debloat.txt#L87)),
  0 note across **2 unique profiles** (Thomson; Android TV 9; 2 total lines; 0
  unindexed exact-ID hits). Official
  [RuStore listing](https://www.rustore.ru/catalog/app/tv.okko.androidtv)
  (Okko LLC / ООО «Окко», Android TV 8.0+) and [okko.tv](https://okko.tv/) bind
  exact package ID `tv.okko.androidtv` to Okko's Android TV streaming app
  (distinct from curated `ru.more.play` and mobile `ru.okko.android`). Enters
  with **`play_store: false`** (Disable-only, `defunct` unset) because live Play
  Store returned HTTP 404 across RU and US. Disabling does not cancel an Okko
  subscription or delete an account. Category `streaming`, `play_store: false`.
- **`tv.sweet.tvplayer` (`SWEET.TV`)** — 1 active
  ([Philips 50PUS8517:310](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-50pus8517/debloat.txt#L310)),
  1 commented
  ([KIVI 43U740NB:64](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/kivi-43u740nb/debloat.txt#L64)),
  0 note across **2 unique profiles** (KIVI, Philips; Android TV 11; 2 total
  lines; 0 unindexed exact-ID hits, plus 4 prose mentions). The exact live
  [SWEET.TV Play Store listing](https://play.google.com/store/apps/details?id=tv.sweet.tvplayer)
  (VAN Group; live HTTP 200 with Phone, TV and Tablet form factors) and
  [sweet.tv](https://sweet.tv/) establish SWEET.TV's standalone live TV,
  catch-up and on-demand streaming app. Disabling does not cancel a SWEET.TV
  subscription or delete an account; regional Play Store availability and
  content licensing still apply. Category `streaming`, `play_store: true`.
- **`com.rma.speedtesttv` (`Internet Speed Test (Red Mango)`)** — 1 active
  ([TCL 65C7K Google TV:69](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65c7k-google-tv/debloat.txt#L69)),
  2 commented
  ([SHARP AQUOS TVE19C:36](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sharp-aquos-tve19c/debloat.txt#L36),
  [TCL 65C725:82](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65c725/debloat.txt#L82)),
  1 note
  ([Philips 50PUS8517:236](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-50pus8517/debloat.txt#L236))
  across **4 unique profiles** (Philips, SHARP, TCL; Android TV 11, Google TV
  14; 4 total lines; 0 unindexed exact-ID hits, plus 1 direct prose mention).
  The exact live
  [Internet Speed Test Play Store listing](https://play.google.com/store/apps/details?id=com.rma.speedtesttv)
  (RedMango Analytics PVT LTD; live HTTP 200 with TV form factor) and
  [redmangoanalytics.com](https://www.redmangoanalytics.com/) establish this
  standalone Android TV download/upload/ping/jitter speed-test utility (distinct
  from `com.analiti.fastest.android` or OEM tools). Disabling does not affect
  TV Wi-Fi, Ethernet or system networking. Category `utilities`,
  `play_store: true`.
- **`com.upst.hayu` (`Hayu`)** — 1 active
  ([TIM TIMVISION Box UZW4010TIM:90](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-uzw4010tim/debloat.txt#L90)),
  1 commented
  ([TIM TIMVISION Box DWT765TI:70](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-dwt765ti/debloat.txt#L70)),
  0 note across **2 unique profiles** (TIM; Android TV 8.0; 2 total lines; 0
  unindexed exact-ID hits). The exact live
  [Hayu Play Store listing](https://play.google.com/store/apps/details?id=com.upst.hayu)
  (Universal Pictures Subscription Television Limited / NBCUniversal; live HTTP
  200 with Phone, TV and Tablet form factors) and [hayu.com](https://www.hayu.com/)
  establish Hayu's standalone reality TV streaming app. Disabling does not
  cancel a Hayu or Google Play subscription or delete an account; regional Play
  Store availability (outside the US) still applies. Category `streaming`,
  `play_store: true`.
- **`com.kick.mobile` (`KICK: Live Streaming`)** — 1 active
  ([Kalley R10G:77](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/kalley-r10g/debloat.txt#L77)),
  2 commented
  ([ENGY AI Pont:65](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/engy-ai-pont/debloat.txt#L65),
  [TCL 65C725:80](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65c725/debloat.txt#L80)),
  0 note across **3 unique profiles** (ENGY, Kalley, TCL; Android TV 11, Google
  TV 14; 3 total lines; 0 unindexed exact-ID hits, plus 3 prose mentions). The
  exact live
  [KICK: Live Streaming Play Store listing](https://play.google.com/store/apps/details?id=com.kick.mobile)
  (KICK - Live Streaming / Kick Streaming Pty Ltd; live HTTP 200 with confirmed
  Phone, TV and Tablet form factors) and [kick.com](https://kick.com/) establish
  Kick's standalone live-streaming client (distinct from the mobile broadcaster
  app KICK - Go Live). Disabling does not cancel channel subscriptions or delete
  a Kick account. Category `streaming`, `play_store: true`.
- **`com.figc.vivoazzurrotv` (`Vivo Azzurro TV`)** — 1 active
  ([TIM TIMVISION Box UZW4010TIM:100](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-uzw4010tim/debloat.txt#L100)),
  1 commented
  ([TIM TIMVISION Box DWT765TI:72](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-dwt765ti/debloat.txt#L72)),
  0 note across **2 unique profiles** (TIM; Android TV 8.0; 2 total lines; 0
  unindexed exact-ID hits, plus operator OTA prose note at
  [TIM TIMVISION Box DWT765TI:27-28](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-dwt765ti/debloat.txt#L27-L28)).
  The exact live
  [Vivo Azzurro TV Play Store listing](https://play.google.com/store/apps/details?id=com.figc.vivoazzurrotv)
  (FIGCPLUS / FIGC / Federazione Italiana Giuoco Calcio; live HTTP 200 with
  Phone, TV and Tablet form factors),
  [vivoazzurrotv.it](https://www.vivoazzurrotv.it/) and
  [figc.it](https://www.figc.it/) establish FIGC's standalone official Italian
  national football team OTT streaming app. Disabling does not delete a Vivo
  Azzurro TV account; regional Play Store availability (Italy) applies, and on
  TIM TIMVISION operator boxes, operator OTA updates (`com.technicolor.app.ota`)
  push preloaded partner apps and may reinstall or re-push it. Category
  `streaming`, `play_store: true`.

## Held exact identities (6)

- **`com.xiaomo.tv.milegal`** — 17 active, 1 commented
  ([Xiaomi TV A Pro 2026:89](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-tv-a-pro-2026/debloat.txt#L89)),
  1 note profile (1 note line:
  [Xiaomi Mi TV 4A:24](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mi-tv-4a/debloat.txt#L24))
  across **19 unique Redmi/Xiaomi profiles** (19 total catalog lines; Android TV
  9/10/11, Google TV 11/14; 0 unindexed exact-ID hits). Upstream `xiaomi-mi-tv-4a:24`
  deliberately leaves it enabled as Xiaomi privacy consent screens and
  `xiaomi-tv-a-pro-2026:89` keeps it commented out. No Play Store listing or
  primary Xiaomi exact-ID documentation establishes OOBE, Settings, privacy
  consent or factory-menu callers or disable/recovery consequences; Xiaomi
  firmware scope cannot be enforced in `common.json`. Hold until `2027-02-01` or
  earlier on material new primary evidence.
- **`android.autoinstalls.config.xiaomi.amelie`** — 16 active, 0 commented, 1
  note profile (1 note line:
  [Redmi MiTV MOOQ3:11](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/redmi-mitv-mooq3/debloat.txt#L11))
  across **16 unique Redmi/Xiaomi profiles** (17 total catalog lines; Android TV
  9/10/11, Google TV 11; 0 unindexed exact-ID hits). Upstream
  [Redmi MiTV MOOQ3:11-15,52](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/redmi-mitv-mooq3/debloat.txt#L11-L15)
  records that `disable.sh` skips it because `dumpsys package` prints no
  permission block, requiring `TVINPUT_ALLOW=1`. Generic AOSP Play Auto Installs
  documentation does not verify Xiaomi's exact `amelie` payload, OOBE/reset
  callers or recovery contract, matching prior `android.autoinstalls.config.*`
  holds. Hold until `2027-02-01` or earlier on material new primary evidence.
- **`com.amazon.client.metrics.api`** — 16 active, 1 commented
  ([Amazon Fire TV Stick 4K 2023:101](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L101)),
  1 note profile (1 note line:
  [Amazon Fire TV Stick 4K Max 2021:27](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-max-2021/debloat.txt#L27))
  across **16 unique Fire OS profiles** (Amazon Fire TV, Hisense, Insignia Fire
  TV, TCL, Xiaomi; Fire OS 6.7–8.1; 18 total catalog lines; 0 unindexed exact-ID
  hits). Upstream `amazon-fire-tv-stick-4k-max-2021:27` notes the backing
  service `com.amazon.client.metrics` is protected by Fire OS (`"Cannot disable
  a protected package"`). No Play Store listing or primary Amazon exact-ID
  dependency/recovery contract exists, and Fire TV stays `not_supported` in
  `device-support.json`. Hold until `2027-02-01` or earlier on material new
  primary evidence.
- **`com.amazon.hybridadidservice`** — 16 active, 1 commented
  ([Amazon Fire TV Stick 4K 2023:97](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L97)),
  1 note profile (1 note line:
  [Amazon Fire TV AFTEU014:25](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-afteu014/debloat.txt#L25))
  across **17 unique Fire OS profiles** (Amazon Fire TV, Hisense, Insignia Fire
  TV, TCL, Xiaomi; Fire OS 6.7–8.1; 18 total catalog lines; 0 unindexed exact-ID
  hits). No Play Store listing or primary Amazon exact-ID caller/recovery
  contract exists, and Fire TV stays `not_supported` in `device-support.json`.
  Hold until `2027-02-01` or earlier on material new primary evidence.
- **`com.amazon.kso.blackbird`** — 16 active, 1 commented
  ([Amazon Fire TV Stick 4K 2023:112](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L112)),
  0 note across **16 unique Fire OS profiles** (Amazon Fire TV, Hisense,
  Insignia Fire TV, TCL, Xiaomi; Fire OS 6.7–8.1; 17 total catalog lines; 0
  unindexed exact-ID hits). Upstream
  [TCL 58S571F Fire TV:34](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-58s571f-fire-tv/debloat.txt#L34)
  warns `"vendor service; purpose not established, nothing broke without it"`.
  No Play Store listing or primary Amazon exact-ID launcher/KSO caller or
  recovery contract exists, and Fire TV stays `not_supported` in
  `device-support.json`. Hold until `2027-02-01` or earlier on material new
  primary evidence.
- **`in.startv.hotstar.dplus.tv`** — 1 active
  ([AQUA MatrixTV EE 50:64](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/aqua-matrixtv-ee-50/debloat.txt#L64)),
  1 commented
  ([Toshiba 55M550LP:67](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/toshiba-55m550lp/debloat.txt#L67)),
  1 note profile (1 note line:
  [Haier HR9216EU:13](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/haier-hr9216eu/debloat.txt#L13))
  across **3 unique profiles** (AQUA, Haier, Toshiba; Android 11 SDK 30, Google
  TV 14; 3 total catalog lines; 0 unindexed exact-ID hits). Direct live Play
  Store HTTP verification returned HTTP 404 across 10 tested regions (ID, MY,
  TH, IN, US, SG, PH, AE, ZA, CA), and bounded primary searches on `hotstar.com`,
  `help.hotstar.com` and `disneyplus.com` found no primary Disney/Star/Hotstar
  document directly binding exact ID `in.startv.hotstar.dplus.tv` (only
  third-party APK mirrors and forums). Sibling `in.startv.hotstar` is already
  curated in `common.json` and remains separate. Hold until `2027-02-01` or
  earlier on material new primary evidence.

## Review and validation scope

All 251 prior ledger entries remain untouched; unchanged old-pin holds resurfaced
in the raw queue were not re-reviewed. Synchronized `v2/src/lib/demo-apps.json`
and `v2/tests/fixtures/reviewed-optimize-packages.json` cover all eight accepted
entries (137 reviewed fixture entries total). Existing protected/caution,
last-HOME, setup/network, user-0, confirmation and async identity gates remain
unchanged; the imported CleanYourTV snapshot stays unreviewed and non-actionable
with all MIT notices and proprietary license intact.

Affected desktop and mobile Optimize captures and regenerated galleries are
verified on simulated fixtures (focus
`OPTIMIZE_CATALOG_FOCUS=com.discovery.dplay`) and attached to the PR; no
physical TV, hardware removal, native packaging, deployment or release work is
claimed. Raw pending queue moves from 1,727 to 1,713 (`156` curated, `58`
current-pin holds). Next useful unreviewed candidates include system leads
`com.tcl.micmanager`, `com.sony.dtv.osat.music`, `com.tcl.notereminder`,
`com.tcl.appmarket2`, and `com.android.providers.contacts`, plus consumer
installed-app gaps such as `com.blacknut.client`, `com.recisio.kfandroid`,
`de.stefanpledl.localcast`, `ru.rt.video.app.tv`, and `cn.wps.moffice_i18n_TV`.
