#!/usr/bin/env python3
"""Suggest a local price for every Play region that matches US $5 in purchasing power.

Read-only: it reads the regions and current prices of a one-time product from the Play
Developer API and never writes to Play.

For each region:
  price level   = IMF GDP in US dollars / IMF GDP in PPP international dollars (same year)
                  (1.0 for the US; 0.40 means things cost 40% of US prices there)
  PPP US$       = base (US$5) x price level
  raw local     = PPP US$ x today's exchange rate for the currency Play bills in
  suggested     = raw local rounded to a local price point (see round_price)

The IMF World Economic Outlook figures are public at
https://www.imf.org/external/datamapper/NGDPD and .../PPPGDP; exchange rates come from
https://open.er-api.com/v6/latest/USD. Each row carries every input so any line can be
recomputed by hand or in a spreadsheet.
"""
import argparse
import csv
import importlib.util
import json
import math
from pathlib import Path
import sys
import urllib.request

SCRIPTS = Path(__file__).resolve().parent
OUT_DIR = SCRIPTS.parent / 'store-listing' / 'pricing'
IMF = 'https://www.imf.org/external/datamapper/api/v1/{}'
FX = 'https://open.er-api.com/v6/latest/USD'
WB_COUNTRIES = 'https://api.worldbank.org/v2/country?format=json&per_page=400'

# Play regions with no IMF series of their own, priced like the economy they sit in.
PROXIES = {'MC': 'FRA', 'VA': 'ITA', 'GI': 'GBR'}
# IMF codes the World Bank country list doesn't map from ISO alpha-2.
EXTRA_ISO3 = {'TW': 'TWN', 'XK': 'UVK'}
EXTRA_NAMES = {'TW': 'Taiwan', 'VA': 'Vatican City', 'XK': 'Kosovo'}


def fetch_json(url):
    request = urllib.request.Request(url, headers={'User-Agent': 'curl/8.7.1', 'Accept': '*/*'})
    with urllib.request.urlopen(request, timeout=60) as response:
        return json.load(response)


def load_play():
    spec = importlib.util.spec_from_file_location('play_publish', SCRIPTS / 'play-publish.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def money(price):
    return int(price.get('units', 0)) + price.get('nanos', 0) / 1e9


def round_price(raw):
    """Local price points: x.49/x.99 under 10, x.99 under 100, two significant figures above."""
    if raw < 10:
        return max(0.49, round(raw * 2) / 2 - 0.01)
    if raw < 100:
        return round(raw) - 0.01
    step = 10 ** (math.floor(math.log10(raw)) - 1)
    return float(round(raw / step) * step)


def latest(series, code, years):
    for year in years:
        value = series.get(code, {}).get(year)
        if value:
            return year, value
    return None, None


def build_rows(regions, ngdpd, pppgdp, rates, iso3, names, base, years):
    rows = []
    for region in sorted(regions, key=lambda r: r['regionCode']):
        code = region['regionCode']
        currency = region['price']['currencyCode']
        current = money(region['price'])
        imf = PROXIES.get(code) or EXTRA_ISO3.get(code) or iso3.get(code)
        note = f'IMF series of {imf} used as proxy' if code in PROXIES else ''
        year = gdp_usd = gdp_ppp = None
        for candidate in years:
            usd = ngdpd.get(imf, {}).get(candidate)
            ppp = pppgdp.get(imf, {}).get(candidate)
            if usd and ppp:
                year, gdp_usd, gdp_ppp = candidate, usd, ppp
                break
        if year and year != years[0]:
            note = (note + '; ' if note else '') + f'no IMF {years[0]} figure, used {year}'
        rate = rates.get(currency)
        row = {
            'region': code,
            'country': names.get(code, code),
            'currency': currency,
            'play_price_now': f'{current:g}',
            'imf_code': imf or '',
            'imf_year': year or '',
            'gdp_usd_bn': gdp_usd or '',
            'gdp_ppp_bn': gdp_ppp or '',
            'price_level': '',
            'ppp_usd': '',
            'fx_per_usd': f'{rate:g}' if rate else '',
            'raw_local': '',
            'suggested': '',
            'suggested_usd': '',
            'change_vs_now_pct': '',
            'note': note,
        }
        if year and rate:
            level = gdp_usd / gdp_ppp
            ppp_usd = base * level
            raw = ppp_usd * rate
            suggested = round_price(raw)
            row.update({
                'price_level': f'{level:.4f}',
                'ppp_usd': f'{ppp_usd:.2f}',
                'raw_local': f'{raw:.2f}',
                'suggested': f'{suggested:g}' if suggested >= 100 else f'{suggested:.2f}',
                'suggested_usd': f'{suggested / rate:.2f}',
                'change_vs_now_pct': f'{(suggested / current - 1) * 100:+.0f}',
            })
        else:
            row['note'] = (row['note'] + '; ' if row['note'] else '') + (
                'no IMF PPP data: left at the current price' if not year else f'no exchange rate for {currency}')
        rows.append(row)
    return rows


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--service-account', type=Path,
                        default=Path.home() / '.config/atv-optimizer/play-service-account.json')
    parser.add_argument('--product', default='atvopt_pro')
    parser.add_argument('--base', type=float, default=5.0, help='US price to match (default 5.00)')
    parser.add_argument('--year', default='2026', help='IMF year to use; earlier years fill gaps')
    parser.add_argument('--out', type=Path, default=OUT_DIR / 'pro-ppp-prices.csv')
    args = parser.parse_args(argv)

    module = load_play()
    play = module.Play.from_file(args.service_account)
    product = next((p for p in play.one_time_products() if p['productId'] == args.product), None)
    if product is None:
        sys.exit(f'{args.product} is not a one-time product on Play')
    regions = [r for option in product.get('purchaseOptions', [])[:1]
               for r in option.get('regionalPricingAndAvailabilityConfigs', [])]

    ngdpd = fetch_json(IMF.format('NGDPD'))['values']['NGDPD']
    pppgdp = fetch_json(IMF.format('PPPGDP'))['values']['PPPGDP']
    fx = fetch_json(FX)
    countries = fetch_json(WB_COUNTRIES)[1]
    iso3 = {c['iso2Code']: c['id'] for c in countries}
    names = {c['iso2Code']: c['name'] for c in countries} | EXTRA_NAMES

    year = int(args.year)
    rows = build_rows(regions, ngdpd, pppgdp, fx['rates'], iso3, names, args.base,
                      [str(y) for y in range(year, year - 3, -1)])
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with args.out.open('w', newline='') as handle:
        writer = csv.DictWriter(handle, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    print(f'{len(rows)} regions -> {args.out}')
    print(f'Exchange rates: {fx["time_last_update_utc"]} (open.er-api.com); IMF WEO via datamapper, year {args.year}')


if __name__ == '__main__':
    main()
