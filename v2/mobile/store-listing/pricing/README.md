# Purchasing-power prices for Pro

[`pro-ppp-prices.csv`](pro-ppp-prices.csv) suggests, for every region `atvopt_pro` is sold in on
Play (174 on 2026-12-05), a local price that costs a buyer there what US $5 costs a buyer in the
US. It is a proposal: nothing here has been applied to Play. Regenerate it with
`python3 v2/mobile/scripts/ppp-prices.py` (reads Play, never writes to it).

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

- Nice prices: under 10, x.49 and x.99 (x.50 and x.90); under 100, x.99 (x.90, or whole numbers);
  under 1,000, ending in 9 (119.99, 479); above that, two significant figures (25,000).
- Round up to the next nice price. 4.99 counts as 5.00, so US $5 stays $4.99.
- Round down instead only when going up would add more than 10% and the price below is closer
  (USD 3.62 → 3.49, not 3.99).
- Floor: never under US $1 at today's rate (0.99 counts). Egypt, Laos and Nigeria are raised to it.

`suggested_usd` converts the rounded price back, so it shows what rounding did.

## What to know before applying

- **It raises six regions.** Switzerland and Liechtenstein (CHF 4.90), Israel (ILS 19.90) and
  Iceland (EUR 5.99) cost more than the US, so matching buying power prices them above Play's
  current figure. Haiti and Micronesia (USD 5.49) come out above 1.0 in the IMF data too, which
  says more about tiny or distorted economies than about buyers there. Everywhere else drops.
- **Five regions have no PPP data** and stay at their current price: Bermuda, Cayman Islands,
  Turks and Caicos, British Virgin Islands and Eritrea. Monaco, Vatican City and Gibraltar use
  France, Italy and the UK. Senegal and Lebanon use the IMF's 2025 figures.
- **Taxes.** The US price is shown before sales tax; most other regions show a price that
  includes VAT or GST, and Google takes that tax out of it. The PPP figures compare prices as
  shoppers pay them, so the suggestions are not grossed up for VAT, and revenue per sale in VAT
  regions is lower than the sticker suggests.
- **Billing currency.** Play decides which currency each region pays in (75 pay in USD, 33 in
  EUR). Those rows are converted from US dollars at today's rate, the same as the rest.
- **Play's limits.** Play enforces a minimum and maximum price per currency. Those limits
  weren't readable here, so they aren't checked; Play refuses any price outside them when it's set.
- **No CSV.** Play Console dropped CSV import and export of products on 2025-05-19
  (<https://support.google.com/googleplay/android-developer/answer/1153481>). Prices are set in
  the console or through the Play Developer API.
