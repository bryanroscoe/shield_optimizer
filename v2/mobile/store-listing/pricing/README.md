# Purchasing-power prices for Pro

[`pro-ppp-prices.csv`](pro-ppp-prices.csv) suggests, for every region `atvopt_pro` is sold in on
Play (174 on 2026-12-05), a local price that costs a buyer there what US $5 costs a buyer in the
US. **These prices went live on Play on 2026-12-05** (`play_price_now` is what Play charged
before). Regenerate the CSV with `python3 v2/mobile/scripts/ppp-prices.py` (reads Play only);
apply it with `--apply` (dry run) and then `--apply --confirm`.

## Checking a row

Every input is in the row, so any line can be redone on a calculator:

```
price_level = gdp_usd_bn / gdp_ppp_bn          (how expensive the country is; US = 1)
ppp_usd     = 5 × price_level                   (US $5 of buying power, in US dollars)
raw_local   = ppp_usd × fx_per_usd              (in the currency Play bills that region in)
suggested   = raw_local rounded to a nice price, never under US $1
```

Turkey: 1817.987 / 4025.804 = 0.4516 → 5 × 0.4516 = $2.26 → × 50.986 TRY/USD = 115.12 → **TRY 119.99**
(Play's derived price today is TRY 299.99).

To check the inputs themselves:

- `gdp_usd_bn` and `gdp_ppp_bn`: IMF World Economic Outlook, "GDP, current prices" in billions
  of US dollars and in billions of PPP international dollars, for `imf_year`. Look the country
  up at <https://www.imf.org/external/datamapper/NGDPD@WEO> and
  <https://www.imf.org/external/datamapper/PPPGDP@WEO>. Their ratio is the same "price level
  ratio" the World Bank publishes as `PA.NUS.PPPC.RF`.
- `fx_per_usd`: <https://open.er-api.com/v6/latest/USD>, rates of 2026-12-05 00:02 UTC.
- `play_price_now`: the price Play holds today, read from the Play Developer API.

Rounding follows how Play already writes prices in that currency (4.99, 4.90 or 550):

- Nice prices: under 10, x.49 and x.99 (x.50 and x.90 where Play uses tenths), in every
  currency; under 100, x.99 (x.90, or whole numbers);
  under 1,000, ending in 9 (119.99, 479); above that, two significant figures (25,000).
- Round up to the next nice price. 4.99 counts as 5.00, so US $5 stays $4.99.
- Round down instead only when going up would add more than 10% and the price below is closer,
  comparing the round numbers they stand for (USD 3.62 → 3.49: 4.00 is 10.5% up, 3.50 is closer).
  `raw_local` has four decimals because a few rows sit right on that line (Guinea 1.7459 → 1.49).
- Floor: never under US $1 at today's rate (0.99 counts).

`suggested_usd` converts the rounded price back, so it shows what rounding did.

## Edge cases

- **Only high-income economies pay more than the US.** Switzerland and Liechtenstein (CHF 4.90),
  Israel (ILS 19.90) and Iceland (EUR 5.99) cost more to live in than the US, so they pay more.
  Australia is level with it (AUD 7.99, unchanged).
  Anywhere the World Bank doesn't rate high-income (`income_group` other than `HIC`) is capped at
  the US price: the IMF data put Haiti and Micronesia above the US, which can't be right for buyers there.
- **Missing PPP data.** Eritrea, the one low-income region without IMF figures, gets the median
  price level of low-income economies. Bermuda, Cayman Islands, Turks and Caicos and the British
  Virgin Islands are high-income and stay at USD 4.99. Monaco, Vatican City and Gibraltar use
  France, Italy and the UK. Senegal and Lebanon use the IMF's 2025 figures.
- **Floor.** Nothing goes under US $1: Egypt, Laos, Nigeria, Nepal and Sierra Leone sit on it.

## The $1 special (ended 2026-12-04)

`special_price` is what the beta offer `beta-test-80` charges in each region while it runs: US $1
at the CSV's exchange rates, rounded the same way (0.99 in the US, INR 95, EUR 0.99), never above
the base price. The offer has ended (below), so the column matters only if it is extended. It
used to be 80% off, which on these prices would have dropped to $0.20 in places, so `--apply`
turns it into a fixed amount off each region instead. Play refuses a zero discount and mixed
discount types, so the five floor regions leave the offer; buyers there pay the same ~$1 base
price without it. `--apply` refuses to run while an offer is live, so a sale never briefly
shows the wrong discount.

The offer's window ended 2026-12-04 23:59 UTC. Extending it brings back the $1 price everywhere.

## Also worth knowing

- **Taxes.** The US price is shown before sales tax; most other regions show a price that
  includes VAT or GST, and Google takes that tax out of it. The PPP figures compare prices as
  shoppers pay them, so the suggestions are not grossed up for VAT, and revenue per sale in VAT
  regions is lower than the sticker suggests.
- **Billing currency.** Play decides which currency each region pays in (75 pay in USD, 33 in
  EUR). Those rows are converted from US dollars at today's rate, the same as the rest.
- **No CSV.** Play Console dropped CSV import and export of products on 2025-05-19
  (<https://support.google.com/googleplay/android-developer/answer/1153481>). Prices are set in
  the console or through the Play Developer API, which is what `--apply` uses.
- **Rollback.** The product and offer as they were before are saved outside the repo at
  `~/Developer/.agent-tasks/ppp-pricing/atvopt_pro-before-2026-12-05.json`.
