import contextlib
import csv
import importlib.util
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

spec = importlib.util.spec_from_file_location('data_safety', Path(__file__).with_name('play-data-safety.py'))
ds = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ds)
play = ds.load_play()

ACCOUNT = {'client_email': 'ci@example.iam.gserviceaccount.com', 'private_key': 'PEM'}
SECRET_ACCOUNT = {'client_email': 'ci@example.iam.gserviceaccount.com', 'private_key': 'PEM-not-to-print'}
COMMITTED = ds.CSV_PATH.read_text(encoding='utf-8')


def rows(text):
    return list(csv.reader(io.StringIO(text)))


def edited(changes, text=COMMITTED):
    """The committed CSV with (question, response) -> value changes applied."""
    table = rows(text)
    for row in table[1:]:
        if (row[0], row[1]) in changes:
            row[2] = changes.pop((row[0], row[1]))
    assert not changes, f'unknown rows {changes}'
    out = io.StringIO()
    csv.writer(out, lineterminator='\n').writerows(table)
    return out.getvalue()


def usage(data_type, question):
    return f'{ds.USAGE_PREFIX}{data_type}:{question}'


def problems(text):
    return ds.check(ds.Answers(text))


class CommittedDeclaration(unittest.TestCase):
    def test_is_consistent(self):
        self.assertEqual(problems(COMMITTED), [])

    def test_rows_are_exactly_the_form_in_export_order(self):
        self.assertEqual([(row[0], row[1]) for row in rows(COMMITTED)[1:]], list(ds.form()))

    def test_declares_what_data_inventory_says(self):
        # PLAY-CONSOLE-WALKTHROUGH.md 2.2a and DATA-INVENTORY.md; change them together.
        answers = ds.Answers(COMMITTED)
        expected = {
            'PSL_USER_INTERACTION': {'PSL_ANALYTICS'},
            'PSL_APPS_ON_DEVICE': {'PSL_APP_FUNCTIONALITY', 'PSL_ANALYTICS'},
            'PSL_USER_GENERATED_CONTENT': {'PSL_APP_FUNCTIONALITY', 'PSL_ANALYTICS'},
            'PSL_CRASH_LOGS': {'PSL_ANALYTICS'},
            'PSL_PERFORMANCE_DIAGNOSTICS': {'PSL_APP_FUNCTIONALITY', 'PSL_ANALYTICS'},
            'PSL_DEVICE_ID': {'PSL_ANALYTICS'},
            'PSL_PURCHASE_HISTORY': {'PSL_APP_FUNCTIONALITY'},
        }
        self.assertEqual({data_type for data_type, _ in answers.declared()}, set(expected))
        for data_type, purposes in expected.items():
            # Collected and stored, never shared (Cloudflare is a service provider), always optional.
            self.assertEqual([row[1] for row in answers.chosen(usage(data_type, ds.SHARING))], [ds.COLLECTED])
            self.assertEqual(answers.value(usage(data_type, ds.EPHEMERAL)), 'false', data_type)
            self.assertEqual([row[1] for row in answers.chosen(usage(data_type, ds.CONTROL))],
                             [ds.OPTIONAL_CONTROL])
            self.assertEqual({row[1] for row in answers.chosen(usage(data_type, ds.COLLECTION_PURPOSE))},
                             purposes, data_type)
        self.assertEqual([row for row in answers.rows if row[2] == 'true' and
                          ds.SHARING_PURPOSE in row[0]], [])
        self.assertTrue(answers.true(ds.ENCRYPTED))
        self.assertEqual([row[1] for row in answers.chosen(ds.DELETION)], ['DATA_DELETION_YES'])
        self.assertEqual([row[1] for row in answers.chosen(ds.ACCOUNTS)], [ds.NO_ACCOUNTS])
        self.assertEqual(answers.value(ds.OUTSIDE), 'false')

    def test_summary_lists_every_declared_type_with_purposes(self):
        text = '\n'.join(ds.summary(ds.Answers(COMMITTED)))
        self.assertIn('App activity > Installed apps: collected, not shared, not ephemeral, optional; '
                      'collected for App functionality, Analytics', text)
        self.assertIn('App info and performance > Diagnostics: collected, not shared, not ephemeral, optional; '
                      'collected for App functionality, Analytics', text)
        self.assertIn('Data types declared (7):', text)


class Checks(unittest.TestCase):
    def test_usage_answer_for_an_undeclared_type(self):
        text = edited({(usage('PSL_NAME', ds.SHARING), ds.COLLECTED): 'true'})
        self.assertTrue(any('PSL_NAME is not declared' in p for p in problems(text)))

    def test_declared_type_needs_its_usage_answers(self):
        text = edited({('PSL_DATA_TYPES_PERSONAL', 'PSL_NAME'): 'true'})
        found = problems(text)
        self.assertTrue(any('neither collected nor shared' in p for p in found))
        self.assertTrue(any('required or optional' in p for p in found))

    def test_collected_type_needs_ephemeral_answer_and_purpose(self):
        text = edited({(usage('PSL_APPS_ON_DEVICE', ds.EPHEMERAL), ''): '',
                       (usage('PSL_APPS_ON_DEVICE', ds.COLLECTION_PURPOSE), 'PSL_APP_FUNCTIONALITY'): '',
                       (usage('PSL_APPS_ON_DEVICE', ds.COLLECTION_PURPOSE), 'PSL_ANALYTICS'): ''})
        found = problems(text)
        self.assertTrue(any('ephemerally' in p for p in found))
        self.assertTrue(any('collection purposes' in p for p in found))

    def test_sharing_purpose_without_sharing(self):
        text = edited({(usage('PSL_DEVICE_ID', ds.SHARING_PURPOSE), 'PSL_ANALYTICS'): 'true'})
        self.assertTrue(any('sharing purposes' in p for p in problems(text)))

    def test_single_choice_takes_one_answer(self):
        text = edited({('PSL_SUPPORT_DATA_DELETION_BY_USER', 'DATA_DELETION_NO'): 'true'})
        self.assertTrue(any('more than one choice' in p for p in problems(text)))

    def test_collects_flag_must_match_declared_types(self):
        text = edited({(ds.COLLECTS, ''): 'false'})
        self.assertTrue(any('data types are declared' in p for p in problems(text)))

    def test_rejects_malformed_values_header_and_urls(self):
        for value in ['yes', 'TRUE', ' true']:
            self.assertTrue(any('true, false or empty' in p
                                for p in problems(edited({(ds.COLLECTS, ''): value}))), value)
        self.assertTrue(any('https://' in p
                            for p in problems(edited({('PSL_DATA_DELETION_URL', ''): 'http://example.com'}))))
        self.assertTrue(problems(COMMITTED.replace('Response value', 'Value', 1))[0].startswith('header'))
        duplicate = COMMITTED + COMMITTED.splitlines()[1] + '\n'
        self.assertTrue(any('appears twice' in p for p in problems(duplicate)))

    def test_no_account_cannot_be_combined_with_a_method(self):
        text = edited({('PSL_SUPPORTED_ACCOUNT_CREATION_METHODS', 'PSL_ACM_OAUTH'): 'true'})
        self.assertTrue(any('no account' in p for p in problems(text)))

    def test_rejects_ids_outside_the_form(self):
        appended = [f'{usage("PSL_DEVICE_ID", ds.COLLECTION_PURPOSE)},PSL_ANALYTIX,true,MULTIPLE_CHOICE,x',
                    f'{ds.USAGE_PREFIX}PSL_DEVICE_ID:DATA_USAGE_USER_CONTRL,PSL_DATA_USAGE_USER_CONTROL_OPTIONAL,,'
                    'SINGLE_CHOICE,x',
                    'PSL_FOO,,true,OPTIONAL,x']
        for line in appended:
            self.assertTrue(any('not a question of the Data safety form' in p
                                for p in problems(COMMITTED + line + '\n')), line)

    def test_rejects_missing_rows_and_changed_requirements(self):
        lines = COMMITTED.splitlines(keepends=True)
        self.assertTrue(any('rows of the form are missing' in p
                            for p in problems(''.join(lines[:-1]))))
        changed = COMMITTED.replace(f'{ds.COLLECTS},,true,REQUIRED', f'{ds.COLLECTS},,true,OPTIONAL', 1)
        self.assertTrue(any('Play exports REQUIRED' in p for p in problems(changed)))

    def test_follow_up_answers(self):
        self.assertTrue(any('ENCRYPTED_IN_TRANSIT' in p for p in problems(edited({(ds.ENCRYPTED, ''): ''}))))
        other = edited({(ds.ACCOUNTS, ds.NO_ACCOUNTS): '', (ds.ACCOUNTS, 'PSL_ACM_OTHER'): 'true',
                        ('PSL_ACCOUNT_DELETION_URL', ''): 'https://example.com/delete'})
        self.assertTrue(any('PSL_ACM_SPECIFY' in p for p in problems(other)))
        no_url = edited({(ds.ACCOUNTS, ds.NO_ACCOUNTS): '', (ds.ACCOUNTS, 'PSL_ACM_OAUTH'): 'true'})
        self.assertTrue(any('PSL_ACCOUNT_DELETION_URL' in p for p in problems(no_url)))
        self.assertTrue(any(ds.OUTSIDE_TYPES in p for p in problems(edited({(ds.OUTSIDE, ''): 'true'}))))

    def test_line_numbers_count_blank_lines(self):
        lines = COMMITTED.splitlines(keepends=True)
        text = lines[0] + '\n' + lines[1].replace(',true,', ',yes,') + ''.join(lines[2:])
        self.assertTrue(any(p.startswith('line 3:') for p in problems(text)))


class Sending(unittest.TestCase):
    def setUp(self):
        self.requests = []

    def http(self, method, url, headers, body, timeout):
        self.requests.append((method, url, headers, body))
        if url == play.TOKEN_URL:
            return 200, json.dumps({'access_token': 'token'}).encode()
        if url.endswith('/applications/com.atvoptimizer.mobile/dataSafety'):
            return 200, b'{}'
        return 404, b'{"error": {"message": "unexpected"}}'

    def run_main(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = ds.main(list(args))
        return code, out.getvalue(), err.getvalue()

    def test_submit_posts_the_file_text_unchanged(self):
        client = play.Play(ACCOUNT, http=self.http, sign=lambda key, message: b'signature', clock=lambda: 1000)
        ds.submit(client, COMMITTED)
        method, url, headers, body = self.requests[-1]
        self.assertEqual((method, url), ('POST', f'{play.API}/com.atvoptimizer.mobile/dataSafety'))
        self.assertEqual(headers['Authorization'], 'Bearer token')
        self.assertEqual(json.loads(body), {'safetyLabels': COMMITTED})

    def test_default_run_checks_and_sends_nothing(self):
        with mock.patch.object(ds, 'load_play', side_effect=AssertionError('Play was loaded')):
            code, out, _ = self.run_main()
        self.assertEqual(code, 0)
        self.assertIn('nothing was sent to Play', out)

    def apply(self, http):
        client = play.Play(SECRET_ACCOUNT, http=http, sign=lambda key, message: b'signature', clock=lambda: 1000)
        with mock.patch.object(ds, 'load_play', return_value=play), \
                mock.patch.object(play.Play, 'from_file', return_value=client) as from_file:
            result = self.run_main('--apply', '--service-account', 'account.json')
        from_file.assert_called_once_with(Path('account.json'), package='com.atvoptimizer.mobile')
        return result

    def test_apply_sends_the_file_and_never_prints_the_key(self):
        code, out, err = self.apply(self.http)
        self.assertEqual((code, err), (0, ''))
        self.assertIn('Play accepted the Data safety declaration for com.atvoptimizer.mobile', out)
        self.assertEqual(json.loads(self.requests[-1][3]), {'safetyLabels': COMMITTED})
        self.assertNotIn(SECRET_ACCOUNT['private_key'], out + err)

    def test_apply_reports_a_refusal(self):
        def refusing(method, url, headers, body, timeout):
            if url == play.TOKEN_URL:
                return 200, json.dumps({'access_token': 'token'}).encode()
            return 403, json.dumps({'error': {'message': 'The caller does not have permission'}}).encode()
        code, out, err = self.apply(refusing)
        self.assertEqual(code, 1)
        self.assertIn('HTTP 403', err)
        self.assertIn('The caller does not have permission', err)
        self.assertNotIn(SECRET_ACCOUNT['private_key'], out + err)

    def test_apply_survives_a_token_response_without_a_token(self):
        code, out, err = self.apply(lambda method, url, headers, body, timeout: (200, b'{}'))
        self.assertEqual(code, 1)
        self.assertIn('unexpected KeyError', err)

    def test_apply_needs_a_service_account(self):
        code, _, err = self.run_main('--apply')
        self.assertEqual(code, 1)
        self.assertIn('--service-account', err)

    def test_inconsistent_file_is_never_sent(self):
        with tempfile.TemporaryDirectory() as directory:
            bad = Path(directory) / 'bad.csv'
            bad.write_text(edited({(ds.COLLECTS, ''): 'false'}))
            code, out, err = self.run_main('--csv', str(bad), '--apply', '--service-account', 'missing.json')
        self.assertEqual(code, 1)
        self.assertEqual(out, '')
        self.assertIn('data types are declared', err)


if __name__ == '__main__':
    unittest.main()
