#!/usr/bin/env python3
"""Suggest a local price for every Play region that matches US $5 in purchasing power.

By default read-only: it reads the regions and current prices of a one-time product from the
Play Developer API and writes the CSV. `--apply` sets the CSV's prices on Play, as a dry run
unless `--confirm` is given (see apply_prices).

For each region:
  price level   = IMF GDP in US dollars / IMF GDP in PPP international dollars (same year)
                  (1.0 for the US; 0.40 means things cost 40% of US prices there)
  PPP US$       = base (US$5) x price level
  raw local     = PPP US$ x today's exchange rate for the currency Play bills in
  suggested     = raw local rounded to a nice local price (see round_price), never below the
                  floor (US $1, so 0.99, at today's rate)

The IMF World Economic Outlook figures are public at
https://www.imf.org/external/datamapper/NGDPD and .../PPPGDP; exchange rates come from
https://open.er-api.com/v6/latest/USD. Each row carries every input so any line can be
recomputed by hand or in a spreadsheet.
"""
import argparse
import copy
import csv
from datetime import datetime, timezone
from decimal import Decimal
import importlib.util
import json
import math
import statistics
from pathlib import Path
import sys
import urllib.parse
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
# World Bank income groups for regions its country list leaves out.
EXTRA_INCOME = {'TW': 'HIC', 'VA': 'HIC', 'XK': 'UMC'}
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


def price_style(current):
    """How Play writes prices in this currency today: 'cents' (4.99), 'tenths' (4.90) or 'whole' (550)."""
    cents = round(current * 100) % 100
    if cents == 0:
        return 'whole'
    return 'tenths' if cents % 10 == 0 else 'cents'


def price_points(style):
    """Every nice price as (price, the round number it stands for), ascending.

    Under 10: x.49/x.99 (x.50/x.90). Under 100: x.99 (x.90; whole numbers: every one to 29, then
    those ending in 5 or 9). Under 1,000: ending in 9. Above that: two significant figures.
    4.99 stands for 5.00, 4.90 for 5.00, 119 for 120.
    """
    gap = {'cents': 0.01, 'tenths': 0.1, 'whole': 1}[style]
    points = []
    for n in range(10):
        if style == 'tenths':
            points += [(n + 0.5, n + 0.5), (n + 0.9, n + 1)]
        else:
            points += [(n + 0.49, n + 0.5), (n + 0.99, n + 1)]
    for n in range(10, 100):
        if style == 'whole':
            if n < 30 or n % 10 in (5, 9):
                points.append((n, n + 1 if n % 10 == 9 else n))
        else:
            points.append((n + 1 - gap, n + 1))
    points += [(10 * k + 10 - gap, 10 * k + 10) for k in range(10, 100)]
    points += [(m * 10 ** e, m * 10 ** e) for e in range(2, 12) for m in range(10, 100)]
    return sorted(p for p in points if p[0] > 0)


def round_price(raw, style='cents', minimum=0.0):
    """Round up to the next nice price; round down instead when going up would add more than 10%
    and the price below is closer. Never below `minimum`. A price counts as the round number it
    stands for, so 4.99 is the price for 5.00 and 0.99 meets a $1 floor."""
    points = price_points(style)
    up = next(p for p in points if p[1] >= raw - 1e-9)
    below = [p for p in points if p[1] < raw - 1e-9]
    chosen = up
    if below and up[1] > raw * 1.10 and raw - below[-1][1] < up[1] - raw:
        chosen = below[-1]
    if chosen[1] < minimum - 1e-9:
        chosen = next(p for p in points if p[1] >= minimum - 1e-9)
    return round(chosen[0], 2)


def price_text(value, style):
    return f'{value:.0f}' if style == 'whole' and value >= 10 else f'{value:.2f}'


def add_note(row, text):
    row['note'] = (row['note'] + '; ' if row['note'] else '') + text


def build_rows(regions, ngdpd, pppgdp, rates, iso3, names, base, years, floor_usd=0.0,
               income=None, special_usd=None):
    """One row per region. Edge cases, in order:

    - no IMF data for the economy: a low- or middle-income one gets the median price level of its
      World Bank income group; a high-income one keeps its current price;
    - only high-income economies may cost more than the US: anyone else is capped at price level 1;
    - nobody goes under `floor_usd`.

    `special_usd` adds the price of a fixed-dollar special (the $1 offer) for each region.
    """
    income = income or {}
    found = {}
    for region in regions:
        code = region['regionCode']
        imf = PROXIES.get(code) or EXTRA_ISO3.get(code) or iso3.get(code)
        for candidate in years:
            usd = ngdpd.get(imf, {}).get(candidate)
            ppp = pppgdp.get(imf, {}).get(candidate)
            if usd and ppp:
                found[code] = (imf, candidate, usd, ppp)
                break
    group_levels = {}
    for code, (_, _, usd, ppp) in found.items():
        group_levels.setdefault(income.get(code), []).append(usd / ppp)

    rows = []
    for region in sorted(regions, key=lambda r: r['regionCode']):
        code = region['regionCode']
        currency = region['price']['currencyCode']
        current = money(region['price'])
        style = price_style(current)
        group = income.get(code, '')
        imf, year, gdp_usd, gdp_ppp = found.get(code) or (
            PROXIES.get(code) or EXTRA_ISO3.get(code) or iso3.get(code), None, None, None)
        rate = rates.get(currency)
        row = {
            'region': code,
            'country': names.get(code, code),
            'currency': currency,
            'income_group': group,
            'play_price_now': f'{current:g}',
            'imf_code': imf or '',
            'imf_year': year or '',
            'gdp_usd_bn': gdp_usd or '',
            'gdp_ppp_bn': gdp_ppp or '',
            'price_level': '',
            'ppp_usd': '',
            'fx_per_usd': f'{rate:g}' if rate else '',
            'raw_local': '',
            'suggested': price_text(current, style),
            'suggested_usd': f'{current / rate:.2f}' if rate else '',
            'change_vs_now_pct': '+0',
            'special_price': '',
            'note': '',
        }
        if code in PROXIES:
            add_note(row, f'IMF series of {imf} used as proxy')
        if year and year != years[0]:
            add_note(row, f'no IMF {years[0]} figure, used {year}')
        level = gdp_usd / gdp_ppp if year else None
        if level is None and group not in ('', 'HIC') and group_levels.get(group):
            level = statistics.median(group_levels[group])
            add_note(row, f'no IMF PPP data: median price level of {group} economies')
        if level is not None and level > 1 and group != 'HIC':
            add_note(row, f'price level {level:.2f} capped at 1 (only high-income economies pay more than the US)')
            level = 1.0
        if level is None:
            add_note(row, 'no IMF PPP data: left at the current price')
        elif not rate:
            add_note(row, f'no exchange rate for {currency}: left at the current price')
        else:
            ppp_usd = base * level
            raw = ppp_usd * rate
            suggested = round_price(raw, style, minimum=floor_usd * rate)
            if ppp_usd < floor_usd:
                add_note(row, f'raised to the ${floor_usd:.2f} floor')
            row.update({
                'price_level': f'{level:.4f}',
                'ppp_usd': f'{ppp_usd:.2f}',
                'raw_local': f'{raw:.4f}',
                'suggested': price_text(suggested, style),
                'suggested_usd': f'{suggested / rate:.2f}',
                'change_vs_now_pct': f'{(suggested / current - 1) * 100:+.0f}',
            })
        if special_usd and rate:
            special = round_price(special_usd * rate, style, minimum=special_usd * rate)
            row['special_price'] = price_text(min(special, float(row['suggested'])), style)
        rows.append(row)
    return rows


def to_money(currency, text):
    value = Decimal(text)
    units = int(value)
    money_ = {'currencyCode': currency, 'units': str(units)}
    nanos = int((value - units) * 10 ** 9)
    if nanos:
        money_['nanos'] = nanos
    return money_


def offer_live(offer, now):
    window = offer.get('discountedOffer') or {}
    start, end = window.get('startTime'), window.get('endTime')
    if offer.get('state') != 'ACTIVE':
        return False
    parse = lambda t: datetime.fromisoformat(t.replace('Z', '+00:00'))
    return (not start or parse(start) <= now) and (not end or now < parse(end))


def plan_apply(product, offers, rows):
    """The product and offers with the CSV's prices, the changes, and anything that blocks applying.

    The base price of each region becomes `suggested`. Every offer becomes a fixed amount off, so
    the price during the offer is `special_price` (no discount where the base is already there).
    Applying is refused when a region's live price is neither the CSV's `play_price_now` (someone
    changed it since) nor `suggested` (already applied).
    """
    by_region = {row['region']: row for row in rows}
    new_product = copy.deepcopy(product)
    option = new_product['purchaseOptions'][0]
    changes, problems = [], []
    for config in option['regionalPricingAndAvailabilityConfigs']:
        row = by_region.get(config['regionCode'])
        if row is None:
            problems.append(f"{config['regionCode']}: on Play but not in the CSV")
            continue
        live = money(config['price'])
        currency = config['price']['currencyCode']
        if currency != row['currency']:
            problems.append(f"{row['region']}: Play bills {currency}, the CSV says {row['currency']}")
        elif not math.isclose(live, float(row['suggested'])):
            if not math.isclose(live, float(row['play_price_now'])):
                problems.append(f"{row['region']}: live price {live:g} is neither the CSV's current "
                                f"{row['play_price_now']} nor its suggestion {row['suggested']}")
            changes.append(f"{row['region']} {currency} {live:g} -> {row['suggested']}")
            config['price'] = to_money(currency, row['suggested'])
    new_offers = []
    for offer in offers:
        offer = copy.deepcopy(offer)
        for config in offer.get('regionalPricingAndAvailabilityConfigs', []):
            row = by_region.get(config['regionCode'])
            if row is None or not row['special_price']:
                problems.append(f"{config['regionCode']}: no special price for offer {offer['offerId']}")
                continue
            discount = Decimal(row['suggested']) - Decimal(row['special_price'])
            for key in ('relativeDiscount', 'absoluteDiscount', 'noOverride'):
                config.pop(key, None)
            # Play wants one kind of discount in every region of an offer and refuses a zero one,
            # so a region whose base is already the special price leaves the offer: its buyers
            # pay that same price without it. The smallest discount keeps the config valid.
            if discount > 0:
                config['absoluteDiscount'] = to_money(row['currency'], str(discount))
                config['availability'] = 'AVAILABLE'
            else:
                smallest = '1' if '.' not in row['suggested'] else '0.01'
                config['absoluteDiscount'] = to_money(row['currency'], smallest)
                config['availability'] = 'NO_LONGER_AVAILABLE'
        new_offers.append(offer)
    return new_product, new_offers, changes, problems


def apply_prices(play, product_id, csv_path, confirm, now=None):
    rows = list(csv.DictReader(csv_path.open()))
    product = next((p for p in play.one_time_products() if p['productId'] == product_id), None)
    if product is None:
        sys.exit(f'{product_id} is not a one-time product on Play')
    option_id = product['purchaseOptions'][0]['purchaseOptionId']
    offers = play.call('GET', f'oneTimeProducts/{product_id}/purchaseOptions/{option_id}/offers'
                       ).get('oneTimeProductOffers', [])
    new_product, new_offers, changes, problems = plan_apply(product, offers, rows)
    now = now or datetime.now(timezone.utc)
    live = [o['offerId'] for o in offers if offer_live(o, now)]
    print(f'{len(changes)} base prices to change on {product_id}/{option_id}; '
          f'{len(new_offers)} offer(s) set to the special price: {[o["offerId"] for o in new_offers]}')
    if live:
        problems.append(f'offer(s) {live} are running now: changing base prices first would '
                        'briefly put their discount on the new prices; end or pause them first')
    if problems:
        print('Not applying:\n  ' + '\n  '.join(problems))
        return 1
    if not confirm:
        print('Dry run. Pass --confirm to write these prices to Play.')
        return 0
    version = product['regionsVersion']['version']
    if changes:
        # The API's patch method really is spelled in lower case, unlike get and list.
        play.call('PATCH', f'onetimeproducts/{product_id}?updateMask=purchaseOptions'
                  f'&regionsVersion.version={urllib.parse.quote(version)}', new_product)
    if new_offers:
        play.call('POST', f'oneTimeProducts/{product_id}/purchaseOptions/{option_id}/offers:batchUpdate',
                  {'requests': [{'oneTimeProductOffer': offer,
                                 'updateMask': 'regionalPricingAndAvailabilityConfigs',
                                 'regionsVersion': {'version': version}} for offer in new_offers]})
    after = next(p for p in play.one_time_products() if p['productId'] == product_id)
    _, _, left, _ = plan_apply(after, [], rows)
    if left:
        print('Play did not take every price:\n  ' + '\n  '.join(left))
        return 1
    print(f'Applied: every region of {product_id} now has its suggested price.')
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--service-account', type=Path,
                        default=Path.home() / '.config/atv-optimizer/play-service-account.json')
    parser.add_argument('--product', default='atvopt_pro')
    parser.add_argument('--base', type=float, default=5.0, help='US price to match (default 5.00)')
    parser.add_argument('--floor', type=float, default=1.0,
                        help='lowest price in US dollars at today\'s rate (default 1.00; 0.99 counts)')
    parser.add_argument('--special', type=float, default=1.0,
                        help='US-dollar price of the special offer, for the special_price column (default 1.00)')
    parser.add_argument('--year', default='2026', help='IMF year to use; earlier years fill gaps')
    parser.add_argument('--out', type=Path, default=OUT_DIR / 'pro-ppp-prices.csv')
    parser.add_argument('--apply', action='store_true',
                        help='set the prices in --out on Play (a dry run unless --confirm is given)')
    parser.add_argument('--confirm', action='store_true')
    args = parser.parse_args(argv)

    module = load_play()
    play = module.Play.from_file(args.service_account)
    if args.apply:
        return apply_prices(play, args.product, args.out, args.confirm)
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
    income = {c['iso2Code']: c['incomeLevel']['id'] for c in countries} | EXTRA_INCOME
    names = {c['iso2Code']: c['name'] for c in countries} | EXTRA_NAMES

    year = int(args.year)
    rows = build_rows(regions, ngdpd, pppgdp, fx['rates'], iso3, names, args.base,
                      [str(y) for y in range(year, year - 3, -1)], floor_usd=args.floor,
                      income=income, special_usd=args.special)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with args.out.open('w', newline='') as handle:
        writer = csv.DictWriter(handle, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    print(f'{len(rows)} regions -> {args.out}')
    print(f'Exchange rates: {fx["time_last_update_utc"]} (open.er-api.com); IMF WEO via datamapper, year {args.year}')


if __name__ == '__main__':
    sys.exit(main())
