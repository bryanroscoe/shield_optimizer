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
        self.assertEqual(tr['raw_local'], '112.50')
        self.assertEqual(tr['suggested'], '119.99')
        self.assertEqual(us['suggested'], '4.99')
        self.assertEqual(us['change_vs_now_pct'], '+0')

    def test_floor_in_dollars(self):
        [row] = ppp.build_rows(
            [region('EG', 'EGP', 309, 990000000)], ngdpd={'EGY': {'2026': 17}},
            pppgdp={'EGY': {'2026': 100}}, rates={'EGP': 54}, iso3={'EG': 'EGY'}, names={},
            base=5.0, years=['2026'], floor_usd=1.0)
        self.assertEqual(row['raw_local'], '45.90')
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
        self.assertEqual(ky['suggested'], '')
        self.assertIn('no IMF PPP data', ky['note'])
        self.assertEqual(mc['imf_code'], 'FRA')
        self.assertIn('proxy', mc['note'])


if __name__ == '__main__':
    unittest.main()
