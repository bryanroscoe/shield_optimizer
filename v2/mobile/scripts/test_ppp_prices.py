import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location('ppp', Path(__file__).with_name('ppp-prices.py'))
ppp = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ppp)


def region(code, currency, units, nanos=0):
    return {'regionCode': code, 'price': {'currencyCode': currency, 'units': str(units), 'nanos': nanos}}


class RoundPrice(unittest.TestCase):
    def test_rounds_up_to_a_nice_price(self):
        self.assertEqual(ppp.round_price(5.0), 4.99)
        self.assertEqual(ppp.round_price(2.3), 2.49)
        self.assertEqual(ppp.round_price(0.2), 0.49)
        self.assertEqual(ppp.round_price(14.31), 14.99)
        self.assertEqual(ppp.round_price(115.12), 119.99)
        self.assertEqual(ppp.round_price(34329.19), 35000)

    def test_follows_the_currency_style(self):
        self.assertEqual(ppp.round_price(476.44, 'whole'), 479)
        self.assertEqual(ppp.round_price(98.44, 'whole'), 99)
        self.assertEqual(ppp.round_price(4.96, 'tenths'), 4.9)
        self.assertEqual(ppp.round_price(19.78, 'tenths'), 19.9)

    def test_rounds_down_when_up_is_far_and_down_is_closer(self):
        self.assertEqual(ppp.round_price(3.62), 3.49)
        self.assertEqual(ppp.round_price(30.79, 'whole'), 29)

    def test_never_below_the_floor(self):
        self.assertEqual(ppp.round_price(45.93, minimum=53.6), 53.99)
        self.assertEqual(ppp.round_price(0.97, minimum=1.0), 0.99)


class BuildRows(unittest.TestCase):
    def test_price_level_times_exchange_rate(self):
        rows = ppp.build_rows(
            [region('TR', 'TRY', 299, 990000000), region('US', 'USD', 4, 990000000)],
            ngdpd={'TUR': {'2026': 450}, 'USA': {'2026': 30000}},
            pppgdp={'TUR': {'2026': 1000}, 'USA': {'2026': 30000}},
            rates={'TRY': 50, 'USD': 1}, iso3={'TR': 'TUR', 'US': 'USA'}, names={},
            base=5.0, years=['2026', '2025'])
        tr, us = rows
        self.assertEqual(tr['price_level'], '0.4500')
        self.assertEqual(tr['ppp_usd'], '2.25')
        self.assertEqual(tr['raw_local'], '112.5000')
        self.assertEqual(tr['suggested'], '119.99')
        self.assertEqual(us['suggested'], '4.99')
        self.assertEqual(us['change_vs_now_pct'], '+0')

    def test_floor_in_dollars(self):
        [row] = ppp.build_rows(
            [region('EG', 'EGP', 309, 990000000)], ngdpd={'EGY': {'2026': 17}},
            pppgdp={'EGY': {'2026': 100}}, rates={'EGP': 54}, iso3={'EG': 'EGY'}, names={},
            base=5.0, years=['2026'], floor_usd=1.0)
        self.assertEqual(row['raw_local'], '45.9000')
        self.assertEqual(row['suggested'], '53.99')
        self.assertIn('floor', row['note'])

    def test_falls_back_a_year_and_flags_missing_data(self):
        rows = ppp.build_rows(
            [region('SN', 'XOF', 3400), region('KY', 'USD', 4, 990000000), region('MC', 'EUR', 5, 490000000)],
            ngdpd={'SEN': {'2025': 37}, 'FRA': {'2026': 75}},
            pppgdp={'SEN': {'2025': 100}, 'FRA': {'2026': 100}},
            rates={'XOF': 560, 'USD': 1, 'EUR': 0.9}, iso3={'SN': 'SEN', 'KY': 'CYM', 'MC': 'MCO'},
            names={}, base=5.0, years=['2026', '2025'])
        ky, mc, sn = rows
        self.assertEqual(sn['imf_year'], '2025')
        self.assertIn('used 2025', sn['note'])
        self.assertEqual(ky['suggested'], '4.99')
        self.assertIn('no IMF PPP data', ky['note'])
        self.assertEqual(mc['imf_code'], 'FRA')
        self.assertIn('proxy', mc['note'])


    def test_only_high_income_economies_pay_more_than_the_us(self):
        rows = ppp.build_rows(
            [region('CH', 'CHF', 4, 100000000), region('HT', 'USD', 4, 990000000)],
            ngdpd={'CHE': {'2026': 116}, 'HTI': {'2026': 103}},
            pppgdp={'CHE': {'2026': 100}, 'HTI': {'2026': 100}},
            rates={'CHF': 0.85, 'USD': 1}, iso3={'CH': 'CHE', 'HT': 'HTI'}, names={},
            base=5.0, years=['2026'], income={'CH': 'HIC', 'HT': 'LMC'})
        ch, ht = rows
        self.assertEqual(ch['suggested'], '4.90')
        self.assertEqual(ht['suggested'], '4.99')
        self.assertIn('capped at 1', ht['note'])

    def test_missing_data_uses_the_income_group_median_below_high_income(self):
        rows = ppp.build_rows(
            [region('ER', 'USD', 4, 990000000), region('BI', 'USD', 4, 990000000),
             region('MW', 'USD', 4, 990000000), region('BM', 'USD', 4, 990000000)],
            ngdpd={'BDI': {'2026': 30}, 'MWI': {'2026': 50}},
            pppgdp={'BDI': {'2026': 100}, 'MWI': {'2026': 100}},
            rates={'USD': 1}, iso3={'ER': 'ERI', 'BI': 'BDI', 'MW': 'MWI', 'BM': 'BMU'}, names={},
            base=5.0, years=['2026'], income={'ER': 'LIC', 'BI': 'LIC', 'MW': 'LIC', 'BM': 'HIC'})
        bi, bm, er, mw = rows
        self.assertEqual(er['price_level'], '0.4000')
        self.assertIn('median price level of LIC', er['note'])
        self.assertEqual(bm['suggested'], '4.99')

    def test_special_price_is_one_dollar_but_never_above_the_base(self):
        rows = ppp.build_rows(
            [region('IN', 'INR', 550), region('LA', 'USD', 4, 990000000)],
            ngdpd={'IND': {'2026': 21}, 'LAO': {'2026': 19}},
            pppgdp={'IND': {'2026': 100}, 'LAO': {'2026': 100}},
            rates={'INR': 93, 'USD': 1}, iso3={'IN': 'IND', 'LA': 'LAO'}, names={},
            base=5.0, years=['2026'], floor_usd=1.0, special_usd=1.0)
        india, laos = rows
        self.assertEqual(india['suggested'], '99')
        self.assertEqual(india['special_price'], '95')
        self.assertEqual(laos['suggested'], '0.99')
        self.assertEqual(laos['special_price'], '0.99')


def csv_row(code, currency, now, suggested, special):
    return {'region': code, 'currency': currency, 'play_price_now': now, 'suggested': suggested,
            'special_price': special}


def product(*prices):
    return {'productId': 'atvopt_pro', 'regionsVersion': {'version': '2026/01'}, 'purchaseOptions': [{
        'purchaseOptionId': 'pro-unlock',
        'regionalPricingAndAvailabilityConfigs': [
            {'regionCode': c, 'price': ppp.to_money(cur, v), 'availability': 'AVAILABLE'} for c, cur, v in prices]}]}


def offer(*codes, state='ACTIVE', start='2026-11-23T23:00:00Z', end='2026-12-04T23:59:00Z'):
    return {'offerId': 'beta-test-80', 'state': state,
            'discountedOffer': {'startTime': start, 'endTime': end},
            'regionalPricingAndAvailabilityConfigs': [
                {'regionCode': c, 'relativeDiscount': 0.8, 'availability': 'AVAILABLE'} for c in codes]}


class PlanApply(unittest.TestCase):
    def test_sets_base_prices_and_turns_the_offer_into_a_fixed_special(self):
        rows = [csv_row('US', 'USD', '4.99', '4.99', '0.99'), csv_row('IN', 'INR', '550', '99', '95'),
                csv_row('LA', 'USD', '4.99', '0.99', '0.99')]
        new_product, [new_offer], changes, problems = ppp.plan_apply(
            product(('US', 'USD', '4.99'), ('IN', 'INR', '550'), ('LA', 'USD', '4.99')),
            [offer('US', 'IN', 'LA')], rows)
        self.assertEqual(problems, [])
        self.assertEqual(changes, ['IN INR 550 -> 99', 'LA USD 4.99 -> 0.99'])
        prices = {c['regionCode']: c['price'] for c in new_product['purchaseOptions'][0]['regionalPricingAndAvailabilityConfigs']}
        self.assertEqual(prices['IN'], {'currencyCode': 'INR', 'units': '99'})
        self.assertEqual(prices['LA'], {'currencyCode': 'USD', 'units': '0', 'nanos': 990000000})
        configs = {c['regionCode']: c for c in new_offer['regionalPricingAndAvailabilityConfigs']}
        self.assertEqual(configs['US']['absoluteDiscount'], {'currencyCode': 'USD', 'units': '4'})
        self.assertEqual(configs['IN']['absoluteDiscount'], {'currencyCode': 'INR', 'units': '4'})
        self.assertEqual(configs['LA']['availability'], 'NO_LONGER_AVAILABLE')
        self.assertNotIn('relativeDiscount', configs['US'])

    def test_a_region_off_the_floor_rejoins_the_offer(self):
        stale = offer('US')
        stale['regionalPricingAndAvailabilityConfigs'][0]['availability'] = 'NO_LONGER_AVAILABLE'
        _, [new_offer], _, _ = ppp.plan_apply(
            product(('US', 'USD', '4.99')), [stale], [csv_row('US', 'USD', '4.99', '4.99', '0.99')])
        self.assertEqual(new_offer['regionalPricingAndAvailabilityConfigs'][0]['availability'], 'AVAILABLE')

    def test_refuses_a_price_changed_since_the_csv(self):
        _, _, _, problems = ppp.plan_apply(
            product(('IN', 'INR', '600')), [], [csv_row('IN', 'INR', '550', '99', '95')])
        self.assertIn('neither', problems[0])

    def test_offer_window(self):
        from datetime import datetime, timezone
        self.assertFalse(ppp.offer_live(offer(), datetime(2026, 12, 5, tzinfo=timezone.utc)))
        self.assertTrue(ppp.offer_live(offer(), datetime(2026, 12, 1, tzinfo=timezone.utc)))
        self.assertFalse(ppp.offer_live(offer(state='INACTIVE'), datetime(2026, 12, 1, tzinfo=timezone.utc)))


if __name__ == '__main__':
    unittest.main()
