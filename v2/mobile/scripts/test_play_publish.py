import contextlib
import hashlib
import io
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
import urllib.parse

spec = importlib.util.spec_from_file_location('play', Path(__file__).with_name('play-publish.py'))
play = importlib.util.module_from_spec(spec)
spec.loader.exec_module(play)

ACCOUNT = {'client_email': 'ci@example.iam.gserviceaccount.com', 'private_key': 'PEM'}
COMMIT = 'edits/e1:commit?changesInReviewBehavior=ERROR_IF_IN_REVIEW'
IN_REVIEW_ERROR = json.dumps({'error': {'message': 'The app has changes in review.'}}).encode()


class FakePlay:
    """Records every request; answers like the Android Publisher API."""

    def __init__(self, bundles=(), apks=(), tracks=(), fail=None, uploaded_code=None, uploaded_sha=None,
                 countries=None, products=None):
        self.requests = []
        self.countries = countries or {}
        self.products = products or []
        self.bundles, self.apks, self.tracks = list(bundles), list(apks), list(tracks)
        self.fail = fail
        self.uploaded_code = uploaded_code
        self.uploaded_sha = uploaded_sha

    def __call__(self, method, url, headers, body, timeout):
        self.requests.append((method, url, headers, body))
        if url == play.TOKEN_URL:
            form = urllib.parse.parse_qs(body.decode())
            assert form['grant_type'] == ['urn:ietf:params:oauth:grant-type:jwt-bearer']
            return 200, json.dumps({'access_token': 'token'}).encode()
        assert headers['Authorization'] == 'Bearer token'
        path = url.split('/applications/com.atvoptimizer.mobile/')[1].split('?')[0]
        if self.fail and self.fail in path:
            return 400, json.dumps({'error': {'message': f'{self.fail} refused'}}).encode()
        if method == 'POST' and path == 'edits':
            return 200, b'{"id": "e1"}'
        if path == 'edits/e1/bundles' and method == 'GET':
            return 200, json.dumps({'bundles': [{'versionCode': c} for c in self.bundles]}).encode()
        if path == 'edits/e1/apks':
            return 200, json.dumps({'apks': [{'versionCode': c} for c in self.apks]}).encode()
        if path == 'edits/e1/tracks':
            return 200, json.dumps({'tracks': self.tracks}).encode()
        if path.startswith('edits/e1/countryAvailability/'):
            track = path.rsplit('/', 1)[1]
            if track == 'internal':
                return 400, json.dumps({'error': {'message': 'Track internal does not support country availability.'}}).encode()
            codes = self.countries.get(track, [])
            return 200, json.dumps({'countries': [{'countryCode': c} for c in codes]} if codes else {}).encode()
        if path == 'oneTimeProducts':
            query = urllib.parse.parse_qs(url.split('?', 1)[1]) if '?' in url else {}
            page = int(query.get('pageToken', ['0'])[0])
            body = {'oneTimeProducts': self.products[page:page + 1]}
            if page + 1 < len(self.products):
                body['nextPageToken'] = str(page + 1)
            return 200, json.dumps(body).encode()
        if path == 'edits/e1/bundles' and method == 'POST':
            return 200, json.dumps({'versionCode': self.uploaded_code,
                                    'sha256': self.uploaded_sha or hashlib.sha256(body).hexdigest()}).encode()
        return 200, b'{}'

    def calls(self):
        return [(m, u.split('/applications/com.atvoptimizer.mobile/')[-1]) for m, u, _, _ in self.requests
                if u != play.TOKEN_URL]


EU = sorted(play.EU_COUNTRIES)
WORLD = EU + ['US', 'GB', 'CA']


def product(product_id, regions, state='ACTIVE'):
    return {'productId': product_id, 'purchaseOptions': [{
        'purchaseOptionId': 'pro-unlock', 'state': state,
        'regionalPricingAndAvailabilityConfigs': [{'regionCode': r, 'availability': a} for r, a in regions.items()]}]}


def client(fake):
    return play.Play(ACCOUNT, http=fake, sign=lambda key, message: b'signature', clock=lambda: 1000)


def reviewing(fake):
    """fake's http, except that Play refuses a commit asking it to keep a review that is in progress."""
    def http(method, url, headers, body, timeout):
        if ':commit' in url and 'ERROR_IF_IN_REVIEW' in url:
            fake.requests.append((method, url, headers, body))
            return 400, IN_REVIEW_ERROR
        return fake(method, url, headers, body, timeout)
    return http


CANCEL = 'changesInReviewBehavior=CANCEL_IN_REVIEW_AND_SUBMIT'


class Version(unittest.TestCase):
    def config(self, data):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        path = Path(directory.name) / 'tauri.conf.json'
        path.write_text(json.dumps(data))
        return path

    def test_derives_code_and_checks_tag(self):
        path = self.config({'version': '0.2.3'})
        self.assertEqual(play.resolve_version(path, 'mobile-v0.2.3')['version_code'], 2003)
        with self.assertRaisesRegex(play.PlayError, 'expected mobile-v0.2.3'):
            play.resolve_version(path, 'mobile-v0.2.4')
        with self.assertRaisesRegex(play.PlayError, 'expected'):
            play.resolve_version(path, 'v2-0.2.3')

    def test_explicit_code_then_override(self):
        path = self.config({'version': '0.3.0-beta.1', 'bundle': {'android': {'versionCode': 3001}}})
        self.assertEqual(play.resolve_version(path)['version_code'], 3001)
        self.assertEqual(play.resolve_version(path, override='3002')['version_code'], 3002)

    def test_rejects_bad_version_and_code(self):
        with self.assertRaises(play.PlayError):
            play.resolve_version(self.config({'version': '1.0'}))
        with self.assertRaises(play.PlayError):
            play.resolve_version(self.config({'version': '1.0.0'}), override='0')


class NextCode(unittest.TestCase):
    def released(self, *tracks):
        return FakePlay(bundles=[1007], tracks=[{'track': t, 'releases': [{'name': n, 'versionCodes': [c]}]}
                                                for t, n, c in tracks])

    def test_derived_code_moves_past_internal_builds(self):
        fake = self.released(('internal', '0.1.5+internal.1007 (1007)', '1007'))
        result = play.choose_version_code(client(fake), '0.1.6', 1006, play.DERIVED, newer_than_testers=True)
        self.assertEqual(result, {'highest': 1007, 'version_code': 1008, 'version_code_source': 'next free code on Play'})
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_derived_code_above_play_is_kept(self):
        result = play.choose_version_code(client(self.released()), '0.2.0', 2000, play.DERIVED)
        self.assertEqual(result, {'highest': 1007, 'version_code': 2000, 'version_code_source': play.DERIVED})

    def test_a_set_code_never_moves(self):
        for source in ['override', 'tauri.conf.json bundle.android.versionCode']:
            with self.assertRaisesRegex(play.PlayError, 'not above 1007'):
                play.choose_version_code(client(self.released()), '0.1.6', 1007, source)
        result = play.choose_version_code(client(self.released()), '0.1.6', 1010, 'override')
        self.assertEqual(result['version_code'], 1010)

    def test_tester_release_refuses_a_version_a_tester_track_has_or_passed(self):
        for version in ['0.1.6', '0.1.5', '0.1.6-beta.3']:
            fake = self.released(('alpha', '0.1.6 (1006)', '1006'))
            with self.subTest(version=version), self.assertRaisesRegex(
                    play.PlayError, "alpha already has release '0.1.6 \\(1006\\)', which is not older than"):
                play.choose_version_code(client(fake), version, 1006, play.DERIVED, newer_than_testers=True)
            self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))
        fake = self.released(('alpha', '0.1.6 (1006)', '1006'))
        self.assertEqual(play.choose_version_code(client(fake), '0.1.6', 1006, play.DERIVED)['version_code'], 1008)

    def test_internal_builds_and_odd_names_do_not_block_a_newer_version(self):
        fake = self.released(('internal', '0.1.9+internal.1007 (1007)', '1007'), ('alpha', '0.1.5 (1005)', '1005'),
                             ('beta', None, '1004'), ('qa', 'hand upload', '1003'))
        result = play.choose_version_code(client(fake), '0.1.6', 1006, play.DERIVED, newer_than_testers=True)
        self.assertEqual(result['version_code'], 1008)

    def test_semver_order(self):
        ordered = ['0.1.5', '0.1.10', '0.2.0-alpha', '0.2.0-alpha.2', '0.2.0-alpha.10', '0.2.0-beta',
                   '0.2.0-beta.1', '0.2.0', '0.2.1+internal.9', '1.0.0']
        keys = [play.semver_key(v) for v in ordered]
        self.assertEqual(keys, sorted(keys))
        self.assertEqual(len(set(keys)), len(keys))
        self.assertEqual(play.semver_key('0.2.0+internal.5'), play.semver_key('0.2.0'))
        self.assertIsNone(play.semver_key('hand upload'))

    def test_movable_lets_a_pinned_code_take_the_next_free_one(self):
        result = play.choose_version_code(client(self.released()), '0.1.6', 1003,
                                          'tauri.conf.json bundle.android.versionCode', movable=True)
        self.assertEqual(result['version_code'], 1008)

    def test_command_prints_the_choice(self):
        fake = self.released()
        original = play.Play.from_file
        play.Play.from_file = classmethod(lambda cls, path, **kw: client(fake))
        self.addCleanup(setattr, play.Play, 'from_file', original)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = play.main(['next-code', '--service-account', 'unused.json', '--version', '0.1.5',
                              '--version-code', '1005', '--version-code-source', play.DERIVED])
        self.assertEqual(code, 0)
        self.assertEqual(json.loads(out.getvalue())['version_code'], 1008)


class Publish(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.aab = Path(directory.name) / 'app.aab'
        self.aab.write_bytes(b'bundle')

    def test_highest_covers_bundles_apks_and_tracks_and_discards_edit(self):
        fake = FakePlay(bundles=[1000], apks=[900],
                        tracks=[{'track': 'internal', 'releases': [{'versionCodes': ['1001']}]}])
        self.assertEqual(play.highest(client(fake)), 1001)
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))
        self.assertEqual(play.highest(client(FakePlay())), 0)

    def test_upload_draft_and_commit(self):
        fake = FakePlay(bundles=[1000], uploaded_code=1002)
        result = play.upload(client(fake), self.aab, 'internal', 'draft', 1002, '0.1.2 (1002)')
        self.assertEqual(result['previous_highest_version_code'], 1000)
        self.assertEqual(result['aab_sha256'], hashlib.sha256(b'bundle').hexdigest())
        calls = fake.calls()
        self.assertIn(('POST', 'edits/e1/bundles?uploadType=media'), calls)
        self.assertEqual(calls[-3:], [('PUT', 'edits/e1/tracks/internal'), ('POST', 'edits/e1:validate'),
                                      ('POST', COMMIT)])
        track = next(json.loads(b) for m, u, _, b in fake.requests if m == 'PUT')
        self.assertEqual(track, {'track': 'internal', 'releases': [
            {'name': '0.1.2 (1002)', 'versionCodes': ['1002'], 'status': 'draft'}]})
        self.assertNotIn(('DELETE', 'edits/e1'), calls)

    def test_one_upload_released_on_internal_and_closed_in_one_commit(self):
        fake = FakePlay(bundles=[1002], uploaded_code=1003)
        result = play.upload(client(fake), self.aab, 'internal,alpha', 'completed', 1003, '0.1.3 (1003)')
        self.assertEqual(result['track'], 'internal,alpha')
        calls = fake.calls()
        self.assertEqual(sum(1 for m, u in calls if m == 'POST' and 'bundles' in u), 1)
        self.assertEqual(calls[-4:], [('PUT', 'edits/e1/tracks/internal'), ('PUT', 'edits/e1/tracks/alpha'),
                                      ('POST', 'edits/e1:validate'), ('POST', COMMIT)])
        bodies = [json.loads(b) for m, u, _, b in fake.requests if m == 'PUT']
        self.assertEqual([b['track'] for b in bodies], ['internal', 'alpha'])
        for body in bodies:
            self.assertEqual(body['releases'], [{'name': '0.1.3 (1003)', 'versionCodes': ['1003'], 'status': 'completed'}])

    def test_refuses_production_duplicate_or_odd_tracks_before_any_request(self):
        for track, pattern in [('internal,production', 'production'), ('tv:production', 'production'),
                               ('alpha,alpha', 'twice'), ('internal,Alpha Track', 'Unexpected'),
                               ('internal,', 'Unexpected'), ('', 'Unexpected'), ('internal, alpha', 'Unexpected'),
                               ('internal\nalpha', 'Unexpected')]:
            fake = FakePlay(uploaded_code=1003)
            with self.assertRaisesRegex(play.PlayError, pattern):
                play.upload(client(fake), self.aab, track, 'completed', 1003, 'x')
            self.assertEqual(fake.calls(), [])

    def test_refuses_reused_code_before_uploading(self):
        fake = FakePlay(tracks=[{'track': 'alpha', 'releases': [{'versionCodes': ['1002']}]}], uploaded_code=1002)
        with self.assertRaisesRegex(play.PlayError, 'not above'):
            play.upload(client(fake), self.aab, 'internal', 'draft', 1002, 'x')
        self.assertFalse(any(m == 'POST' and 'bundles' in u for m, u in fake.calls()))
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_mismatched_upload_is_discarded(self):
        for fake, pattern in [(FakePlay(uploaded_code=999), 'versionCode'),
                              (FakePlay(uploaded_code=1002, uploaded_sha='0' * 64), 'SHA-256')]:
            with self.assertRaisesRegex(play.PlayError, pattern):
                play.upload(client(fake), self.aab, 'internal', 'draft', 1002, 'x')
            self.assertFalse(any(':commit' in u for _, u in fake.calls()))
            self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_api_error_message_surfaces_and_edit_is_discarded(self):
        fake = FakePlay(uploaded_code=1002, fail=':validate')
        with self.assertRaisesRegex(play.PlayError, 'HTTP 400.*:validate refused'):
            play.upload(client(fake), self.aab, 'internal', 'draft', 1002, 'x')
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_upload_refuses_a_track_missing_an_eu_state_before_uploading(self):
        fake = FakePlay(uploaded_code=1003, countries={'alpha': [c for c in WORLD if c != 'MT']})
        with self.assertRaisesRegex(play.PlayError, 'Track alpha is not available in MT'):
            play.upload(client(fake), self.aab, 'internal,alpha', 'completed', 1003, 'x')
        calls = fake.calls()
        self.assertFalse(any(m == 'POST' and 'bundles' in u for m, u in calls))
        self.assertFalse(any(m == 'PUT' for m, _ in calls))
        self.assertEqual(calls[-1], ('DELETE', 'edits/e1'))

    def test_upload_refuses_while_something_is_in_review(self):
        fake = FakePlay(uploaded_code=1003)
        with self.assertRaisesRegex(play.PlayError, "still in Google's review.*nothing was committed.*--cancel-review"):
            play.upload(client(reviewing(fake)), self.aab, 'internal,alpha', 'completed', 1003, 'x')
        self.assertEqual(fake.calls()[-2:], [('POST', COMMIT), ('DELETE', 'edits/e1')])

    def test_a_refusal_despite_cancel_review_does_not_suggest_it_again(self):
        fake = FakePlay(uploaded_code=1003)

        def refuse(method, url, headers, body, timeout):
            if ':commit' in url:
                fake.requests.append((method, url, headers, body))
                return 400, json.dumps({'error': {'message': 'Precondition check failed.'}}).encode()
            return fake(method, url, headers, body, timeout)
        with self.assertRaisesRegex(play.PlayError, 'refused to withdraw the review.*nothing was committed') as caught:
            play.upload(client(refuse), self.aab, 'internal', 'completed', 1003, 'x', cancel_review=True)
        self.assertNotIn('--cancel-review', str(caught.exception))
        self.assertEqual(fake.calls()[-2:], [('POST', f'edits/e1:commit?{CANCEL}'), ('DELETE', 'edits/e1')])

    def test_upload_cancels_a_review_only_when_asked(self):
        fake = FakePlay(uploaded_code=1003)
        play.upload(client(fake), self.aab, 'internal', 'completed', 1003, 'x', cancel_review=True)
        self.assertEqual(fake.calls()[-1], ('POST', f'edits/e1:commit?{CANCEL}'))
        fake = FakePlay(uploaded_code=1003)
        original = play.Play.from_file
        play.Play.from_file = classmethod(lambda cls, path, **kw: client(fake))
        self.addCleanup(setattr, play.Play, 'from_file', original)
        with contextlib.redirect_stdout(io.StringIO()):
            code = play.main(['upload', '--service-account', 'unused.json', '--aab', str(self.aab), '--track',
                              'internal', '--status', 'completed', '--version-code', '1003', '--release-name', 'x',
                              '--cancel-review'])
        self.assertEqual(code, 0)
        self.assertEqual(fake.calls()[-1], ('POST', f'edits/e1:commit?{CANCEL}'))

    def test_upload_passes_eu_wide_track_and_internal_without_a_list(self):
        fake = FakePlay(uploaded_code=1003, countries={'alpha': WORLD})
        play.upload(client(fake), self.aab, 'internal,alpha', 'completed', 1003, 'x')
        self.assertEqual(fake.calls()[-1], ('POST', COMMIT))

    def test_geo_check_passes_when_everything_covers_the_eu(self):
        fake = FakePlay(
            tracks=[{'track': 'internal', 'releases': [{'versionCodes': ['1']}]},
                    {'track': 'alpha', 'releases': [{'versionCodes': ['1']}]},
                    {'track': 'production', 'releases': []}],
            countries={'alpha': WORLD},
            products=[product('atvopt_pro', {c: 'AVAILABLE' for c in WORLD}),
                      product('atvopt_pro_support_1', {}, state='INACTIVE')])
        lines, problems = play.geo_check(client(fake))
        self.assertEqual(problems, [])
        self.assertIn('track alpha: all EU states', lines)
        self.assertIn('product atvopt_pro/pro-unlock: all EU states', lines)
        self.assertIn('product atvopt_pro_support_1/pro-unlock: INACTIVE, skipped', lines)
        self.assertEqual(fake.calls()[-3], ('DELETE', 'edits/e1'))
        self.assertFalse(any(':commit' in u for _, u in fake.calls()))

    def test_geo_check_reports_every_gap(self):
        regions = {c: 'AVAILABLE' for c in WORLD}
        regions['DE'] = 'NO_LONGER_AVAILABLE'
        del regions['LU']
        fake = FakePlay(
            tracks=[{'track': 'alpha', 'releases': [{'versionCodes': ['1']}]},
                    {'track': 'production', 'releases': [{'versionCodes': ['1']}]}],
            countries={'alpha': ['US', 'FR']},
            products=[product('atvopt_pro', regions)])
        _, problems = play.geo_check(client(fake))
        self.assertEqual(len(problems), 3)
        self.assertTrue(problems[0].startswith('track alpha is missing AT, BE'))
        self.assertEqual(problems[1], 'track production has releases but no country list')
        self.assertEqual(problems[2], 'product atvopt_pro/pro-unlock is not available in DE, LU')

    def test_geo_check_flags_eu_payment_restrictions(self):
        restricted = product('atvopt_pro', {c: 'AVAILABLE' for c in WORLD})
        restricted['restrictedPaymentCountries'] = {'regionCodes': ['US', 'FR']}
        _, problems = play.geo_check(client(FakePlay(products=[restricted])))
        self.assertEqual(problems, ['product atvopt_pro restricts payment methods in FR'])

    def test_unexpected_country_error_propagates_and_discards(self):
        fake = FakePlay(uploaded_code=1003, fail='countryAvailability/alpha')
        with self.assertRaisesRegex(play.PlayError, 'HTTP 400'):
            play.upload(client(fake), self.aab, 'alpha', 'draft', 1003, 'x')
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))
        self.assertFalse(any(m == 'POST' and 'bundles' in u for m, u in fake.calls()))

    def test_geo_check_command_exits_nonzero_with_problems_on_stderr(self):
        fake = FakePlay(tracks=[{'track': 'alpha', 'releases': []}], countries={'alpha': ['US']})
        original = play.Play.from_file
        play.Play.from_file = classmethod(lambda cls, path, **kw: client(fake))
        self.addCleanup(setattr, play.Play, 'from_file', original)
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = play.main(['geo-check', '--service-account', 'unused.json'])
        self.assertEqual(code, 1)
        self.assertIn('track alpha: missing AT', out.getvalue())
        self.assertIn('EU geo-blocking: track alpha is missing AT', err.getvalue())

    def test_token_failure_does_not_echo_credentials(self):
        def http(method, url, headers, body, timeout):
            return 401, b'{"error": "invalid_grant", "error_description": "bad"}'
        with self.assertRaisesRegex(play.PlayError, 'HTTP 401') as caught:
            play.highest(play.Play(ACCOUNT, http=http, sign=lambda k, m: b's'))
        self.assertNotIn('PEM', str(caught.exception))

    def test_jwt_claims(self):
        fake = FakePlay()
        play.highest(client(fake))
        assertion = urllib.parse.parse_qs(fake.requests[0][3].decode())['assertion'][0]
        header, claims, signature = assertion.split('.')
        decoded = json.loads(play.base64.urlsafe_b64decode(claims + '=='))
        self.assertEqual(decoded, {'iss': ACCOUNT['client_email'], 'scope': play.SCOPE,
                                   'aud': play.TOKEN_URL, 'iat': 1000, 'exp': 4600})
        self.assertEqual(signature, play.b64url(b'signature'))

    def test_service_account_file_validation(self):
        path = Path(self.aab.parent) / 'sa.json'
        path.write_text('{"client_email": "x"}')
        with self.assertRaisesRegex(play.PlayError, 'private_key'):
            play.Play.from_file(path)
        path.write_text('not json')
        with self.assertRaisesRegex(play.PlayError, 'Cannot read'):
            play.Play.from_file(path)


def png(width, height, tag=b''):
    return (play.PNG_SIGNATURE + (13).to_bytes(4, 'big') + b'IHDR' + width.to_bytes(4, 'big')
            + height.to_bytes(4, 'big') + b'\x08\x06\x00\x00\x00' + tag)


def sha(data):
    return hashlib.sha256(data).hexdigest()


TEXT = {'title': 'ATV Optimizer', 'shortDescription': 'Tune your TV.', 'fullDescription': 'Line one\nLine two'}


class FakeStore:
    """Stateful Android Publisher listing endpoints: edits copy the live state, commit applies it."""

    def __init__(self, listing, images, fail=None):
        self.live = {'listing': dict(listing), 'images': {k: list(v) for k, v in images.items()}}
        self.edits, self.requests, self.fail, self.commits, self.opened = {}, [], fail, 0, 0

    def __call__(self, method, url, headers, body, timeout):
        self.requests.append((method, url, headers, body))
        if url == play.TOKEN_URL:
            return 200, json.dumps({'access_token': 'token'}).encode()
        assert headers['Authorization'] == 'Bearer token'
        path = url.split('/applications/com.atvoptimizer.mobile/')[1].split('?')[0]
        if self.fail and self.fail(method, url):
            return 500, json.dumps({'error': {'message': 'backend error'}}).encode()
        if method == 'POST' and path == 'edits':
            self.opened += 1
            edit = f'e{self.opened}'
            self.edits[edit] = json.loads(json.dumps(self.live))
            return 200, json.dumps({'id': edit}).encode()
        edit = path.split('/')[1]
        if ':' in edit:
            edit, action = edit.split(':')
            if action == 'commit':
                self.live = self.edits.pop(edit)
                self.commits += 1
            return 200, b'{}'
        state = self.edits.get(edit)
        if method == 'DELETE' and path.count('/') == 1:
            self.edits.pop(path.split('/')[1], None)
            return 204, b''
        parts = path.split('/')
        if parts[2] != 'listings':
            return 200, b'{}'
        if len(parts) == 4:
            if method == 'GET':
                if not state['listing']:
                    return 404, json.dumps({'error': {'message': 'not found'}}).encode()
                return 200, json.dumps(state['listing']).encode()
            state['listing'] = json.loads(body)
            return 200, body
        kind = parts[4]
        if method == 'GET':
            return 200, json.dumps({'images': [{'sha256': h} for h in state['images'].get(kind, [])]}
                                   if state['images'].get(kind) else {}).encode()
        if method == 'DELETE':
            state['images'][kind] = []
            return 200, b'{}'
        assert headers['Content-Type'] == 'image/png' and url.startswith(play.UPLOAD_API)
        state['images'].setdefault(kind, []).append(sha(body))
        return 200, json.dumps({'image': {'sha256': sha(body)}}).encode()

    def calls(self):
        return [(m, u.split('/applications/com.atvoptimizer.mobile/')[-1]) for m, u, _, _ in self.requests
                if u != play.TOKEN_URL]


class Listing(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = Path(directory.name)
        self.icon, self.feature = png(512, 512), png(1024, 500)
        self.shots = [png(1080, 1920, bytes([n])) for n in range(3)]
        self.write()

    def write(self, text=TEXT, shots=None, icon=None, feature=None):
        shots = self.shots if shots is None else shots
        (self.dir / 'screenshots').mkdir(exist_ok=True)
        (self.dir / 'icon.png').write_bytes(icon or self.icon)
        (self.dir / 'feature-graphic.png').write_bytes(feature or self.feature)
        for n, data in enumerate(shots):
            (self.dir / f'screenshots/{n}.png').write_bytes(data)
        (self.dir / 'listing.json').write_text(json.dumps(
            {'language': 'en-US', **text, 'screenshots': [{'file': f'screenshots/{n}.png'} for n in range(len(shots))]}))

    def store(self, text=TEXT, shots=None, **kwargs):
        shots = self.shots if shots is None else shots
        images = {'icon': [sha(self.icon)], 'featureGraphic': [sha(self.feature)],
                  'phoneScreenshots': [sha(s) for s in shots]}
        return FakeStore({'language': 'en-US', **text}, images, **kwargs)

    def local(self):
        return play.load_listing(self.dir)

    def test_diff_in_sync_reads_only_and_discards(self):
        fake = self.store()
        differences, lines = play.listing_diff(client(fake), self.local())
        self.assertEqual(lines[-1], 'in sync')
        self.assertEqual(differences['text'], {})
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))
        self.assertTrue(all(m in ('GET', 'POST') for m, _ in fake.calls()[:-1]))
        self.assertEqual([u for m, u in fake.calls() if m == 'POST'], ['edits'])
        self.assertEqual(fake.commits, 0)

    def test_diff_reports_text_and_image_changes(self):
        live_shots = [self.shots[0], png(1080, 1920, b'old')]
        fake = self.store(text={**TEXT, 'title': 'Old', 'fullDescription': 'Line one\nOld two'}, shots=live_shots)
        fake.live['images']['icon'] = []
        _, lines = play.listing_diff(client(fake), self.local())
        report = '\n'.join(lines)
        self.assertIn('title: changed (3 -> 13 characters)', report)
        self.assertIn('    -Old two\n    +Line two', report)
        self.assertIn('shortDescription: same', report)
        self.assertIn('icon: differs\n    1. icon.png: added', report)
        self.assertIn('featureGraphic: same (1)', report)
        self.assertIn('1. screenshots/0.png: same\n    2. screenshots/1.png: changed\n    3. screenshots/2.png: added', report)
        self.assertNotIn('in sync', report)
        self.assertEqual(fake.commits, 0)

    def test_diff_reports_removed_images(self):
        fake = self.store(shots=self.shots + [png(1080, 1920, b'extra')])
        _, lines = play.listing_diff(client(fake), self.local())
        self.assertIn('    4. live image 4: removed', lines)

    def test_publish_applies_only_changes_in_order_and_verifies(self):
        fake = self.store(text={**TEXT, 'shortDescription': 'Old'}, shots=self.shots[:2])
        lines, result = play.listing_publish(client(fake), self.local(), 'com.atvoptimizer.mobile')
        self.assertIn('fresh edit matches', result)
        self.assertIn(('POST', COMMIT), fake.calls())
        calls = [(m, u.split('?')[0].split('/androidpublisher/v3/applications/')[-1]) for m, u in fake.calls()]
        writes = [c for c in calls if c[0] in ('PUT', 'DELETE', 'POST') and c[1] != 'edits']
        self.assertEqual(writes, [
            ('PUT', 'edits/e1/listings/en-US'),
            ('DELETE', 'edits/e1/listings/en-US/phoneScreenshots'),
            ('POST', 'edits/e1/listings/en-US/phoneScreenshots'),
            ('POST', 'edits/e1/listings/en-US/phoneScreenshots'),
            ('POST', 'edits/e1/listings/en-US/phoneScreenshots'),
            ('POST', 'edits/e1:validate'), ('POST', 'edits/e1:commit'),
            ('DELETE', 'edits/e2')])
        uploads = [b for m, u, _, b in fake.requests if m == 'POST' and 'uploadType=media' in u]
        self.assertEqual(uploads, self.shots)
        self.assertEqual(fake.live['listing'], {'language': 'en-US', **TEXT})
        self.assertEqual(fake.live['images']['phoneScreenshots'], [sha(s) for s in self.shots])
        self.assertEqual(fake.commits, 1)

    def test_publish_refuses_while_something_is_in_review(self):
        fake = self.store(text={**TEXT, 'title': 'Old'})
        with self.assertRaisesRegex(play.PlayError, "still in Google's review.*--cancel-review"):
            play.listing_publish(client(reviewing(fake)), self.local(), 'com.atvoptimizer.mobile')
        self.assertEqual((fake.commits, fake.live['listing']['title']), (0, 'Old'))
        self.assertEqual(fake.calls()[-2:], [('POST', COMMIT), ('DELETE', 'edits/e1')])
        out = io.StringIO()
        original = play.Play.from_file
        play.Play.from_file = classmethod(lambda cls, path, **kw: client(fake))
        self.addCleanup(setattr, play.Play, 'from_file', original)
        with contextlib.redirect_stdout(out):
            code = play.main(['listing', 'publish', '--service-account', 'unused.json', '--listing-dir', str(self.dir),
                              '--confirm', 'com.atvoptimizer.mobile', '--cancel-review'])
        self.assertEqual((code, fake.commits), (0, 1))
        self.assertIn(('POST', f'edits/e2:commit?{CANCEL}'), fake.calls())

    def test_publish_in_sync_commits_nothing(self):
        fake = self.store()
        _, result = play.listing_publish(client(fake), self.local(), 'com.atvoptimizer.mobile')
        self.assertEqual(result, 'nothing to publish')
        self.assertEqual(fake.commits, 0)
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_publish_preserves_video(self):
        fake = self.store(text={**TEXT, 'title': 'Old'})
        fake.live['listing']['video'] = 'https://www.youtube.com/watch?v=abc'
        play.listing_publish(client(fake), self.local(), 'com.atvoptimizer.mobile')
        put = next(json.loads(b) for m, u, _, b in fake.requests if m == 'PUT')
        self.assertEqual(put, {'language': 'en-US', **TEXT, 'video': 'https://www.youtube.com/watch?v=abc'})
        self.assertFalse(any('phoneScreenshots' in u and m != 'GET' for m, u in fake.calls()))

    def test_publish_refuses_without_the_package_as_confirm(self):
        for confirm in [None, '', 'yes', 'com.atvoptimizer']:
            fake = self.store(text={**TEXT, 'title': 'Old'})
            with self.assertRaisesRegex(play.PlayError, '--confirm'):
                play.listing_publish(client(fake), self.local(), confirm)
            self.assertEqual(fake.requests, [])
        original = play.Play.from_file
        play.Play.from_file = classmethod(lambda cls, path, **kw: self.fail('opened the service account'))
        self.addCleanup(setattr, play.Play, 'from_file', original)
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            code = play.main(['listing', 'publish', '--service-account', 'unused.json', '--listing-dir', str(self.dir)])
        self.assertEqual(code, 1)
        self.assertIn('needs --confirm com.atvoptimizer.mobile', err.getvalue())

    def test_failing_upload_discards_and_does_not_commit(self):
        fake = self.store(text={**TEXT, 'title': 'Old'}, shots=[],
                          fail=lambda m, u: m == 'POST' and 'uploadType=media' in u)
        with self.assertRaisesRegex(play.PlayError, 'HTTP 500.*backend error'):
            play.listing_publish(client(fake), self.local(), 'com.atvoptimizer.mobile')
        self.assertEqual(fake.commits, 0)
        self.assertFalse(any(':commit' in u for _, u in fake.calls()))
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))
        self.assertEqual(fake.live['listing']['title'], 'Old')

    def test_verification_failure_is_reported(self):
        fake = self.store(text={**TEXT, 'title': 'Old'})
        original = fake.__call__

        def drop_title_on_commit(method, url, headers, body, timeout):
            status, payload = original(method, url, headers, body, timeout)
            if ':commit' in url:
                fake.live['listing']['title'] = 'Old'
            return status, payload
        with self.assertRaisesRegex(play.VerifyError, 'commit succeeded, but re-reading.*title') as caught:
            play.listing_publish(play.Play(ACCOUNT, http=drop_title_on_commit, sign=lambda k, m: b's',
                                           clock=lambda: 1000), self.local(), 'com.atvoptimizer.mobile')
        self.assertIn('title: changed (3 -> 13 characters)', caught.exception.lines)
        original_from_file = play.Play.from_file
        play.Play.from_file = classmethod(lambda cls, path, **kw: play.Play(
            ACCOUNT, http=drop_title_on_commit, sign=lambda k, m: b's', clock=lambda: 1000))
        self.addCleanup(setattr, play.Play, 'from_file', original_from_file)
        fake.live['listing']['title'] = 'Old'
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = play.main(['listing', 'publish', '--service-account', 'unused.json', '--listing-dir', str(self.dir),
                              '--confirm', 'com.atvoptimizer.mobile'])
        self.assertEqual(code, 1)
        self.assertIn('title: changed', out.getvalue())
        self.assertIn('commit succeeded', err.getvalue())

    def test_commit_transport_error_reports_unknown_outcome(self):
        fake = self.store(text={**TEXT, 'title': 'Old'})
        original = fake.__call__

        def timeout_on_commit(method, url, headers, body, timeout):
            if ':commit' in url:
                original(method, url, headers, body, timeout)
                raise TimeoutError('timed out')
            return original(method, url, headers, body, timeout)
        with self.assertRaisesRegex(play.PlayError, 'whether Play applied it is unknown.*listing diff'):
            play.listing_publish(play.Play(ACCOUNT, http=timeout_on_commit, sign=lambda k, m: b's',
                                           clock=lambda: 1000), self.local(), 'com.atvoptimizer.mobile')
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_discard_swallows_any_error_so_the_original_surfaces(self):
        fake = self.store(text={**TEXT, 'title': 'Old'}, shots=[],
                          fail=lambda m, u: m == 'POST' and 'uploadType=media' in u)
        original = fake.__call__

        def broken_delete(method, url, headers, body, timeout):
            if method == 'DELETE' and url.endswith('/edits/e1'):
                raise ConnectionResetError('reset')
            return original(method, url, headers, body, timeout)
        with self.assertRaisesRegex(play.PlayError, 'HTTP 500.*backend error'):
            play.listing_publish(play.Play(ACCOUNT, http=broken_delete, sign=lambda k, m: b's',
                                           clock=lambda: 1000), self.local(), 'com.atvoptimizer.mobile')
        self.assertEqual(fake.commits, 0)

    def test_missing_live_listing_counts_as_empty(self):
        fake = self.store()
        fake.live['listing'] = {}
        differences, _ = play.listing_diff(client(fake), self.local())
        self.assertEqual(set(differences['text']), set(TEXT))

    def test_validation(self):
        cases = [
            (dict(text={**TEXT, 'title': 'x' * 31}), 'title is 31 characters, over the 30 limit'),
            (dict(text={**TEXT, 'shortDescription': 'x' * 81}), 'shortDescription is 81'),
            (dict(text={**TEXT, 'fullDescription': 'x' * 4001}), 'fullDescription is 4001'),
            (dict(shots=self.shots[:1]), '1 phone screenshots; Play takes 2 to 8'),
            (dict(shots=self.shots * 3), '9 phone screenshots'),
            (dict(icon=png(512, 511)), 'icon must be 512x512'),
            (dict(feature=png(1024, 512)), 'feature graphic must be 1024x500'),
            (dict(icon=b'GIF89a not a png at all'), 'icon.png is not a PNG'),
            (dict(shots=[self.shots[0], png(1000, 2301)]), 'at most 2.3:1'),
        ]
        for kwargs, pattern in cases:
            for leftover in (self.dir / 'screenshots').glob('*.png'):
                leftover.unlink()
            self.write(**kwargs)
            with self.subTest(pattern), self.assertRaisesRegex(play.PlayError, pattern):
                play.load_listing(self.dir)
        self.write()
        (self.dir / 'screenshots/1.png').unlink()
        with self.assertRaisesRegex(play.PlayError, 'screenshots/1.png does not exist'):
            play.load_listing(self.dir)

    def test_bundle_upload_keeps_octet_stream(self):
        fake = FakePlay(uploaded_code=1002)
        aab = self.dir / 'app.aab'
        aab.write_bytes(b'bundle')
        play.upload(client(fake), aab, 'internal', 'draft', 1002, 'x')
        upload = next((u, h) for m, u, h, _ in fake.requests if 'uploadType=media' in u)
        self.assertTrue(upload[0].startswith(play.UPLOAD_API + '/com.atvoptimizer.mobile/edits/e1/bundles'))
        self.assertEqual(upload[1]['Content-Type'], 'application/octet-stream')



NOTES = 'New: open TV apps from the Remote.\n\nFixes: blank screen on old WebView.'


class WhatsNew(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = Path(directory.name)

    def write(self, name, content):
        path = self.dir / name
        if isinstance(content, bytes):
            path.write_bytes(content)
        else:
            path.write_text(content, encoding='utf-8')
        return path

    def test_plain_text_within_the_limit_passes(self):
        for text in [NOTES, 'x' * 500, '- Pin up to three.\n- °F in More > Settings.\n• "Allow debugging?" fixed',
                     'Café: 50% faster & it\'s (much) better; 1 < 2 [beta]', '\u00e9' * 500]:
            with self.subTest(text=text[:30]):
                self.assertEqual(play.check_notes(text), [])

    def test_counts_unicode_characters_and_supplementary_ones_twice(self):
        self.assertEqual(play.notes_length('°F é'), 4)
        self.assertEqual(play.notes_length('\U0001F4FA'), 2)
        self.assertEqual(play.check_notes('x' * 499 + '\U0001F4FA'),
                         ["it is 501 characters, over Play's 500-character limit"])
        self.assertEqual(play.check_notes('x' * 501), ["it is 501 characters, over Play's 500-character limit"])

    def test_rejects_empty_markup_control_characters_and_placeholders(self):
        cases = [
            ('', 'it is empty'), ('   ', 'it is empty'),
            ('a\tb', 'U+0009'), ('a\rb', 'U+000D'), ('a\u200bb', 'U+200B'), ('\ufeffHello', 'U+FEFF'),
            ('a <b>bold</b>', 'HTML tag'), ('Fixed <describe the fix>', 'HTML tag or <placeholder>'),
            ('Tom &amp; Jerry', 'HTML entity'), ('**New**: x', 'Markdown emphasis'), ('Run `adb`', 'backtick'),
            ('See [docs](https://x.y)', 'Markdown link'), ('# New\nx', 'Markdown heading'),
            ('TODO: write this', "placeholder ('TODO')"), ('New: tbd', "placeholder ('tbd')"),
            ('FIXME later', 'FIXME'), ('Fixes: XXX', 'XXX'), ('Lorem ipsum dolor', 'Lorem ipsum'), ('a xxx b', None),
            ("What's new placeholder", 'placeholder'), ('New in {{version}}', '{{'),
        ]
        for text, expected in cases:
            with self.subTest(text=text):
                problems = play.check_notes(text)
                if expected is None:
                    self.assertEqual(problems, [])
                else:
                    self.assertTrue(any(expected in problem for problem in problems), problems)

    def test_load_prepares_line_endings_and_trailing_space(self):
        path = self.write('0.1.7.txt', b'\r\nNew: one.  \r\n\r\nFixes: two.\t\r\n\n')
        self.assertEqual(play.load_notes(path), 'New: one.\n\nFixes: two.')

    def test_load_rejects_non_utf8_missing_and_invalid_files(self):
        with self.assertRaisesRegex(play.PlayError, 'not UTF-8'):
            play.load_notes(self.write('0.1.7.txt', b'caf\xe9'))
        with self.assertRaisesRegex(play.PlayError, 'Cannot read'):
            play.load_notes(self.dir / 'missing.txt')
        with self.assertRaisesRegex(play.PlayError, "What's new in .*0.1.8.txt is not valid: it still has a placeholder"):
            play.load_notes(self.write('0.1.8.txt', 'TODO'))

    def test_find_notes_required_optional_and_invalid(self):
        self.assertIsNone(play.find_notes('0.1.8', self.dir))
        with self.assertRaisesRegex(play.PlayError, "No What's new for 0.1.8: write .*0.1.8.txt"):
            play.find_notes('0.1.8', self.dir, required=True)
        self.write('0.1.8.txt', 'x' * 501)
        for required in [False, True]:
            with self.subTest(required=required), self.assertRaisesRegex(play.PlayError, 'over Play'):
                play.find_notes('0.1.8', self.dir, required=required)
        self.write('0.1.8.txt', NOTES + '\n')
        found = play.find_notes('0.1.8', self.dir, required=True)
        self.assertEqual(found['text'], NOTES)
        self.assertEqual(Path(found['path']), (self.dir / '0.1.8.txt').resolve())
        with self.assertRaisesRegex(play.PlayError, 'not an app version'):
            play.find_notes('../0.1.8', self.dir)

    def test_check_dir_reports_every_problem(self):
        self.write('0.1.7.txt', NOTES)
        self.write('0.2.0-beta.1.txt', NOTES)
        self.write('0.1.8.txt', '')
        self.write('v0.1.9.txt', NOTES)
        self.write('notes.md', NOTES)
        self.write('.DS_Store', b'\x00')
        lines, problems = play.check_notes_dir(self.dir)
        self.assertEqual(len(lines), 2)
        self.assertTrue(lines[0].endswith(f'0.1.7.txt: {len(NOTES)} of 500 characters'))
        self.assertEqual(len(problems), 3)
        self.assertIn('0.1.8.txt is not valid: it is empty', problems[0])
        self.assertTrue(any('notes.md: only <version>.txt' in p for p in problems))
        self.assertTrue(any('v0.1.9.txt: only <version>.txt' in p for p in problems))
        self.assertEqual(play.check_notes_dir(self.dir / 'none'), ([f'{self.dir / "none"}: no What\'s new files'], []))

    def test_committed_whats_new_files_are_valid(self):
        lines, problems = play.check_notes_dir()
        self.assertEqual(problems, [])
        self.assertTrue(any(line.endswith('whats-new/0.1.7.txt: ' + line.rsplit(': ', 1)[1]) for line in lines))

    def config(self, version):
        path = self.dir / 'tauri.conf.json'
        path.write_text(json.dumps({'version': version}))
        return path

    def run_main(self, argv):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = play.main(argv)
        return code, out.getvalue(), err.getvalue()

    def test_version_command_requires_notes_for_a_tag(self):
        config = self.config('0.1.8')
        notes_dir = self.dir / 'whats-new'
        notes_dir.mkdir()
        base = ['version', '--config', str(config), '--notes-dir', str(notes_dir)]
        code, out, err = self.run_main(base + ['--tag', 'mobile-v0.1.8', '--notes', 'required'])
        self.assertEqual((code, out), (1, ''))
        self.assertIn("No What's new for 0.1.8", err)
        code, out, _ = self.run_main(base + ['--notes', 'optional'])
        self.assertEqual(code, 0)
        self.assertEqual(json.loads(out)['notes_file'], None)
        code, out, err = self.run_main(base + ['--tag', 'mobile-v0.1.9', '--notes', 'required'])
        self.assertIn('expected mobile-v0.1.8', err)
        (notes_dir / '0.1.8.txt').write_text(NOTES)
        code, out, _ = self.run_main(base + ['--tag', 'mobile-v0.1.8', '--notes', 'required'])
        self.assertEqual(code, 0)
        result = json.loads(out)
        self.assertEqual(Path(result['notes_file']), (notes_dir / '0.1.8.txt').resolve())
        self.assertEqual(result['notes_characters'], len(NOTES))
        (notes_dir / '0.1.8.txt').write_text('TODO')
        code, _, err = self.run_main(base + ['--notes', 'optional'])
        self.assertEqual(code, 1)
        self.assertIn('placeholder', err)
        code, out, _ = self.run_main(['version', '--config', str(config)])
        self.assertNotIn('notes_file', json.loads(out))

    def test_notes_check_command(self):
        code, _, err = self.run_main(['notes-check', '--notes-dir', str(self.dir), '--version', '0.1.8'])
        self.assertEqual(code, 1)
        self.assertIn("No What's new for 0.1.8", err)
        self.write('0.1.8.txt', NOTES)
        code, out, _ = self.run_main(['notes-check', '--notes-dir', str(self.dir), '--version', '0.1.8'])
        self.assertEqual(code, 0)
        self.assertIn(f'0.1.8.txt: {len(NOTES)} of 500 characters', out)
        self.write('0.1.9.txt', '<b>x</b>')
        code, out, err = self.run_main(['notes-check', '--notes-dir', str(self.dir)])
        self.assertEqual(code, 1)
        self.assertIn('0.1.8.txt', out)
        self.assertIn('0.1.9.txt is not valid', err)

    def test_upload_sets_whats_new_and_reports_it(self):
        aab = self.write('app.aab', b'bundle')
        fake = FakePlay(uploaded_code=1003, countries={'alpha': WORLD})
        result = play.upload(client(fake), aab, 'internal,alpha', 'completed', 1003, '0.1.3 (1003)', NOTES)
        self.assertEqual(result['release_notes'], {'language': 'en-US', 'characters': len(NOTES)})
        for body in [json.loads(b) for m, u, _, b in fake.requests if m == 'PUT']:
            self.assertEqual(body['releases'], [{'name': '0.1.3 (1003)', 'versionCodes': ['1003'], 'status': 'completed',
                                                 'releaseNotes': [{'language': 'en-US', 'text': NOTES}]}])
        self.assertIsNone(play.upload(client(FakePlay(uploaded_code=1003)), aab, 'internal', 'draft', 1003, 'x')
                          ['release_notes'])

    def test_upload_refuses_invalid_notes_before_any_request(self):
        aab = self.write('app.aab', b'bundle')
        fake = FakePlay(uploaded_code=1003)
        with self.assertRaisesRegex(play.PlayError, 'not valid: it is 501 characters.*no Play edit opened'):
            play.upload(client(fake), aab, 'internal', 'draft', 1003, 'x', 'x' * 501)
        self.assertEqual(fake.requests, [])
        original = play.Play.from_file
        play.Play.from_file = classmethod(lambda cls, path, **kw: self.fail('opened the service account'))
        self.addCleanup(setattr, play.Play, 'from_file', original)
        code, _, err = self.run_main(['upload', '--service-account', 'unused.json', '--aab', str(aab), '--track',
                                      'internal', '--version-code', '1003', '--release-name', 'x',
                                      '--notes-file', str(self.write('0.1.3.txt', 'TODO: notes'))])
        self.assertEqual(code, 1)
        self.assertIn('placeholder', err)


def track(name, *releases):
    return {'track': name, 'releases': list(releases)}


def release(name, codes, status='completed', **fields):
    return {'name': name, 'versionCodes': [str(c) for c in codes], 'status': status, **fields}


class FakeTracks:
    """Stateful edits over tracks: an edit copies the live tracks, commit applies its copy."""

    def __init__(self, tracks, fail=None):
        self.live = json.loads(json.dumps(tracks))
        self.edits, self.requests, self.fail, self.commits, self.opened = {}, [], fail, 0, 0

    def __call__(self, method, url, headers, body, timeout):
        self.requests.append((method, url, headers, body))
        if url == play.TOKEN_URL:
            return 200, json.dumps({'access_token': 'token'}).encode()
        assert headers['Authorization'] == 'Bearer token'
        path = url.split('/applications/com.atvoptimizer.mobile/')[1].split('?')[0]
        if self.fail and self.fail(method, path):
            return 500, json.dumps({'error': {'message': 'backend error'}}).encode()
        if method == 'POST' and path == 'edits':
            self.opened += 1
            edit = f'e{self.opened}'
            self.edits[edit] = json.loads(json.dumps(self.live))
            return 200, json.dumps({'id': edit}).encode()
        parts = path.split('/')
        edit = parts[1]
        if ':' in edit:
            edit, action = edit.split(':')
            if action == 'commit':
                self.live = self.edits.pop(edit)
                self.commits += 1
            return 200, b'{}'
        if method == 'DELETE' and len(parts) == 2:
            self.edits.pop(edit, None)
            return 204, b''
        state = self.edits[edit]
        if parts[2:] == ['tracks'] and method == 'GET':
            return 200, json.dumps({'tracks': state}).encode()
        if parts[2] == 'tracks' and method == 'PUT':
            data = json.loads(body)
            assert data['track'] == parts[3]
            state[:] = [t for t in state if t['track'] != parts[3]] + [data]
            state.sort(key=lambda t: t['track'])
            return 200, body
        raise AssertionError(f'unexpected {method} {path}')

    def calls(self):
        return [(m, u.split('/applications/com.atvoptimizer.mobile/')[-1]) for m, u, _, _ in self.requests
                if u != play.TOKEN_URL]

    def track(self, name):
        return next(t for t in self.live if t['track'] == name)


TARGETED = dict(userFraction=0.2, countryTargeting={'countries': ['US', 'DE'], 'includeRestOfWorld': False},
                inAppUpdatePriority=3, futureField={'kept': True},
                releaseNotes=[{'language': 'de-DE', 'text': 'Neu'}, {'language': 'en-US', 'text': 'Old'}])


class SetNotes(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = Path(directory.name)
        (self.dir / '0.1.7.txt').write_text(NOTES + '\n')

    def play_tracks(self, **kwargs):
        return FakeTracks([
            track('alpha', release('0.1.7 (1021)', [1021], 'inProgress', **TARGETED),
                  release('0.1.6 (1006)', [1006], 'completed', releaseNotes=[{'language': 'en-US', 'text': 'Six'}])),
            track('beta', release('0.1.5 (1005)', [1005])),
            track('internal', release('0.1.7 (1021)', [1021]), release('0.1.7+internal.1022 (1022)', [1022], 'draft')),
        ], **kwargs)

    def test_sets_only_the_notes_of_matched_releases_and_verifies(self):
        fake = self.play_tracks()
        before = json.loads(json.dumps(fake.live))
        lines, result = play.set_release_notes(client(fake), 'internal,alpha', version='0.1.7', notes_dir=self.dir)
        self.assertIn('committed on internal, alpha', result)
        self.assertEqual(fake.commits, 1)
        writes = [c for c in fake.calls() if c[0] != 'GET']
        self.assertEqual(writes, [('POST', 'edits'), ('PUT', 'edits/e1/tracks/internal'), ('PUT', 'edits/e1/tracks/alpha'),
                                  ('POST', 'edits/e1:validate'), ('POST', COMMIT),
                                  ('POST', 'edits'), ('DELETE', 'edits/e2')])
        alpha, internal = fake.track('alpha'), fake.track('internal')
        expected_alpha = json.loads(json.dumps(before[0]))
        expected_alpha['releases'][0]['releaseNotes'] = [{'language': 'de-DE', 'text': 'Neu'},
                                                         {'language': 'en-US', 'text': NOTES}]
        self.assertEqual(alpha, expected_alpha)
        expected_internal = json.loads(json.dumps(before[2]))
        expected_internal['releases'][0]['releaseNotes'] = [{'language': 'en-US', 'text': NOTES}]
        self.assertEqual(internal, expected_internal)
        self.assertEqual(fake.track('beta'), before[1])
        report = '\n'.join(lines)
        self.assertIn("track alpha: '0.1.7 (1021)' [inProgress, versionCodes 1021]: What's new 3 characters -> "
                      f'{len(NOTES)} characters\n    was: Old', report)
        self.assertIn("track alpha: kept as it is: '0.1.6 (1006)' [completed, versionCodes 1006]", report)
        self.assertIn("track internal: kept as it is: '0.1.7+internal.1022 (1022)' [draft, versionCodes 1022]", report)
        self.assertIn('    Fixes: blank screen on old WebView.', report)

    def test_dry_run_reads_only_and_discards(self):
        fake = self.play_tracks()
        before = json.loads(json.dumps(fake.live))
        lines, result = play.set_release_notes(client(fake), 'internal,alpha', version='0.1.7', notes_dir=self.dir,
                                               dry_run=True)
        self.assertEqual(result, 'dry run: nothing was sent to Play')
        self.assertEqual(fake.calls(), [('POST', 'edits'), ('GET', 'edits/e1/tracks'), ('DELETE', 'edits/e1')])
        self.assertEqual((fake.live, fake.commits), (before, 0))
        self.assertIn("track internal: '0.1.7 (1021)' [completed, versionCodes 1021]: What's new none -> ",
                      '\n'.join(lines))

    def test_matches_by_version_code_including_internal_builds(self):
        fake = self.play_tracks()
        notes = self.dir / 'other.txt'
        notes.write_text('Internal build notes.')
        play.set_release_notes(client(fake), 'internal', version_code=1022, notes_file=notes, notes_dir=self.dir)
        releases = fake.track('internal')['releases']
        self.assertEqual(releases[1]['releaseNotes'], [{'language': 'en-US', 'text': 'Internal build notes.'}])
        self.assertNotIn('releaseNotes', releases[0])

    def test_version_from_the_release_name_when_only_a_code_is_given(self):
        fake = self.play_tracks()
        play.set_release_notes(client(fake), 'internal,alpha', version_code=1021, notes_dir=self.dir)
        self.assertEqual(fake.track('internal')['releases'][0]['releaseNotes'], [{'language': 'en-US', 'text': NOTES}])
        (self.dir / '0.1.7.txt').unlink()
        fake = self.play_tracks()
        with self.assertRaisesRegex(play.PlayError, '0.1.7.txt'):
            play.set_release_notes(client(fake), 'internal', version_code=1022, notes_dir=self.dir)
        self.assertEqual(fake.commits, 0)
        fake = FakeTracks([track('internal', release('Internal candidate 1003', [1003]))])
        with self.assertRaisesRegex(play.PlayError, 'Cannot tell the app version'):
            play.set_release_notes(client(fake), 'internal', version_code=1003, notes_dir=self.dir)
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_a_track_without_the_code_changes_nothing(self):
        fake = self.play_tracks()
        before = json.loads(json.dumps(fake.live))
        with self.assertRaisesRegex(play.PlayError, r"Nothing was changed: track beta has no release with versionCode "
                                                    r"1021 \(it has '0.1.5 \(1005\)' \[completed"):
            play.set_release_notes(client(fake), 'internal,beta', version='0.1.7', version_code=1021, notes_dir=self.dir)
        with self.assertRaisesRegex(play.PlayError, 'track qa has no release.*it has no releases'):
            play.set_release_notes(client(fake), 'qa', version='0.1.7', version_code=1021, notes_dir=self.dir)
        self.assertEqual((fake.live, fake.commits), (before, 0))
        self.assertFalse(any(m == 'PUT' for m, _ in fake.calls()))
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e2'))

    def test_version_alone_needs_one_tag_release(self):
        for tracks in [[track('internal', release('0.1.7+internal.1022 (1022)', [1022]))],
                       [track('internal', release('0.1.7 (1021)', [1021])), track('alpha', release('0.1.7 (1023)', [1023]))]]:
            fake = FakeTracks(tracks)
            with self.subTest(tracks=tracks), self.assertRaisesRegex(play.PlayError, 'Give --version-code'):
                play.set_release_notes(client(fake), 'internal,alpha', version='0.1.7', notes_dir=self.dir)
            self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_refuses_while_something_is_in_review_unless_asked_to_cancel(self):
        fake = self.play_tracks()
        before = json.loads(json.dumps(fake.live))
        with self.assertRaisesRegex(play.PlayError, "still in Google's review.*--cancel-review"):
            play.set_release_notes(client(reviewing(fake)), 'internal,alpha', version='0.1.7', notes_dir=self.dir)
        self.assertEqual((fake.live, fake.commits), (before, 0))
        self.assertEqual(fake.calls()[-2:], [('POST', COMMIT), ('DELETE', 'edits/e1')])
        original = play.Play.from_file
        play.Play.from_file = classmethod(lambda cls, path, **kw: client(fake))
        self.addCleanup(setattr, play.Play, 'from_file', original)
        with contextlib.redirect_stdout(io.StringIO()):
            code = play.main(['notes', '--service-account', 'unused.json', '--track', 'internal,alpha',
                              '--version', '0.1.7', '--notes-dir', str(self.dir), '--cancel-review'])
        self.assertEqual((code, fake.commits), (0, 1))
        self.assertIn(('POST', f'edits/e2:commit?{CANCEL}'), fake.calls())

    def test_same_text_commits_nothing(self):
        fake = FakeTracks([track('internal', release('0.1.7 (1021)', [1021],
                                                     releaseNotes=[{'language': 'en-US', 'text': NOTES}]))])
        lines, result = play.set_release_notes(client(fake), 'internal', version='0.1.7', notes_dir=self.dir)
        self.assertEqual(result, 'nothing to change')
        self.assertIn("What's new already this text", '\n'.join(lines))
        self.assertEqual(fake.commits, 0)
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_refuses_production_bad_input_and_invalid_notes_before_any_request(self):
        (self.dir / '0.1.8.txt').write_text('TODO')
        for kwargs, pattern in [(dict(track='internal,production', version='0.1.7'), 'production'),
                                (dict(track='alpha', version='0.1.9'), 'Cannot read'),
                                (dict(track='alpha', version='0.1.8'), 'placeholder'),
                                (dict(track='alpha'), 'Give the app version'),
                                (dict(track='alpha', version='latest'), 'not an app version'),
                                (dict(track='alpha', version_code=0), 'outside')]:
            fake = self.play_tracks()
            with self.subTest(kwargs=kwargs), self.assertRaisesRegex(play.PlayError, pattern):
                play.set_release_notes(client(fake), notes_dir=self.dir, **kwargs)
            self.assertEqual(fake.requests, [])

    def test_a_failure_discards_the_edit(self):
        fake = self.play_tracks(fail=lambda method, path: path.endswith(':validate'))
        before = json.loads(json.dumps(fake.live))
        with self.assertRaisesRegex(play.PlayError, 'HTTP 500.*backend error'):
            play.set_release_notes(client(fake), 'internal,alpha', version='0.1.7', notes_dir=self.dir)
        self.assertEqual((fake.live, fake.commits), (before, 0))
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_commit_transport_error_reports_unknown_outcome(self):
        fake = self.play_tracks()

        def timeout_on_commit(method, url, headers, body, timeout):
            if ':commit' in url:
                raise TimeoutError('timed out')
            return fake(method, url, headers, body, timeout)
        with self.assertRaisesRegex(play.PlayError, 'whether Play applied it is unknown.*--dry-run'):
            play.set_release_notes(play.Play(ACCOUNT, http=timeout_on_commit, sign=lambda k, m: b's', clock=lambda: 1000),
                                   'internal', version='0.1.7', notes_dir=self.dir)
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_verification_failure_is_reported(self):
        fake = self.play_tracks()

        def lose_notes_on_commit(method, url, headers, body, timeout):
            status, payload = fake(method, url, headers, body, timeout)
            if ':commit' in url:
                fake.track('alpha')['releases'][0]['releaseNotes'] = []
            return status, payload
        with self.assertRaisesRegex(play.VerifyError, "commit succeeded, but .* What's new text on alpha") as caught:
            play.set_release_notes(play.Play(ACCOUNT, http=lose_notes_on_commit, sign=lambda k, m: b's', clock=lambda: 1000),
                                   'internal,alpha', version='0.1.7', notes_dir=self.dir)
        self.assertTrue(caught.exception.lines[0].startswith("What's new en-US from"))

    def test_command_prints_the_plan_and_result(self):
        fake = self.play_tracks()
        original = play.Play.from_file
        play.Play.from_file = classmethod(lambda cls, path, **kw: client(fake))
        self.addCleanup(setattr, play.Play, 'from_file', original)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = play.main(['notes', '--service-account', 'unused.json', '--track', 'internal,alpha',
                              '--version', '0.1.7', '--notes-dir', str(self.dir), '--dry-run'])
        self.assertEqual(code, 0)
        self.assertIn('Notes: dry run: nothing was sent to Play', out.getvalue())
        self.assertEqual(fake.commits, 0)
        err = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
            code = play.main(['notes', '--service-account', 'unused.json', '--track', 'production',
                              '--version', '0.1.7', '--notes-dir', str(self.dir)])
        self.assertEqual(code, 1)
        self.assertIn('release a tested one to production with promote', err.getvalue())


class FakeProduction(FakeTracks):
    """FakeTracks plus per-track country lists and Play's 'not sent for review' commit refusal."""

    def __init__(self, tracks, countries=None, pending_console_changes=False, in_review=False, **kwargs):
        super().__init__(tracks, **kwargs)
        self.in_review = in_review
        self.countries = {'production': WORLD, 'alpha': WORLD} if countries is None else countries
        self.pending = pending_console_changes
        self.commit_queries = []

    def __call__(self, method, url, headers, body, timeout):
        if url != play.TOKEN_URL:
            path = url.split('/applications/com.atvoptimizer.mobile/')[1]
            if path.split('/')[-1].startswith('countryAvailability') or '/countryAvailability/' in path:
                self.requests.append((method, url, headers, body))
                codes = self.countries.get(path.rsplit('/', 1)[1], [])
                return 200, json.dumps({'countries': [{'countryCode': c} for c in codes]} if codes else {}).encode()
            if ':commit' in path:
                query = path.split('?', 1)[1] if '?' in path else ''
                self.commit_queries.append(query)
                if self.in_review:
                    self.requests.append((method, url, headers, body))
                    return 400, json.dumps({'error': {'message': 'The app has changes in review.'}}).encode()
                if self.pending and 'changesNotSentForReview=true' not in query:
                    self.requests.append((method, url, headers, body))
                    return 400, json.dumps({'error': {'message': 'Changes cannot be sent for review automatically. '
                                                      'Please set the query parameter changesNotSentForReview to '
                                                      'true.'}}).encode()
                url = url.split('?', 1)[0]
        return super().__call__(method, url, headers, body, timeout)


NOTES_018 = [{'language': 'en-US', 'text': "New: things.\n\nFixes: more things."}]


def tester_tracks(production=(), alpha=None):
    alpha = alpha if alpha is not None else [release('0.1.8 (1027)', [1027], releaseNotes=NOTES_018),
                                             release('0.1.7 (1021)', [1021], 'completed')]
    return [track('alpha', *alpha), track('internal', release('0.1.8+internal.1030 (1030)', [1030])),
            track('production', *production)]


class Promote(unittest.TestCase):
    def test_first_release_goes_to_everyone_with_the_tested_name_and_notes(self):
        fake = FakeProduction(tester_tracks())
        lines, result = play.promote(client(fake), 1027)
        self.assertIn('sent for review', result)
        self.assertEqual(fake.track('production')['releases'],
                         [{'name': '0.1.8 (1027)', 'versionCodes': ['1027'], 'releaseNotes': NOTES_018,
                           'status': 'completed'}])
        self.assertEqual(fake.track('alpha'), tester_tracks()[0])
        writes = [c for c in fake.calls() if c[0] != 'GET']
        self.assertEqual(writes, [('POST', 'edits'), ('PUT', 'edits/e1/tracks/production'),
                                  ('POST', 'edits/e1:validate'), ('POST', 'edits/e1:commit'),
                                  ('POST', 'edits'), ('DELETE', 'edits/e2')])
        self.assertEqual(fake.commit_queries, ['changesInReviewBehavior=ERROR_IF_IN_REVIEW'])
        report = '\n'.join(lines)
        self.assertIn("promote '0.1.8 (1027)' [completed, versionCodes 1027] from alpha to production at 100%", report)
        self.assertIn('production now: no releases', report)
        self.assertIn("What's new en-US: 33 characters, from the alpha release", report)

    def test_without_a_code_takes_the_newest_completed_alpha_release(self):
        fake = FakeProduction(tester_tracks(alpha=[release('0.1.9 (1031)', [1031], 'draft'),
                                                   release('0.1.8 (1027)', [1027]), release('0.1.7 (1021)', [1021])]))
        play.promote(client(fake))
        self.assertEqual(fake.track('production')['releases'][0]['versionCodes'], ['1027'])

    def test_staged_update_keeps_the_release_production_serves(self):
        fake = FakeProduction(tester_tracks(production=[release('0.1.7 (1021)', [1021])]))
        lines, _ = play.promote(client(fake), 1027, rollout='20%')
        self.assertEqual(fake.track('production')['releases'],
                         [{'name': '0.1.8 (1027)', 'versionCodes': ['1027'], 'releaseNotes': NOTES_018,
                           'status': 'inProgress', 'userFraction': 0.2},
                          release('0.1.7 (1021)', [1021])])
        self.assertIn("production after: '0.1.8 (1027)' [inProgress, versionCodes 1027] at 20%", '\n'.join(lines))

    def test_a_new_release_replaces_a_halted_or_staged_one(self):
        fake = FakeProduction(tester_tracks(
            alpha=[release('0.1.9 (1031)', [1031])],
            production=[release('0.1.8 (1027)', [1027], 'halted', userFraction=0.1), release('0.1.7 (1021)', [1021])]))
        play.promote(client(fake), 1031, rollout=50)
        self.assertEqual([(r['versionCodes'], r['status']) for r in fake.track('production')['releases']],
                         [(['1031'], 'inProgress'), (['1021'], 'completed')])

    def test_dry_run_has_play_validate_and_commits_nothing(self):
        fake = FakeProduction(tester_tracks())
        before = json.loads(json.dumps(fake.live))
        lines, result = play.promote(client(fake), 1027, dry_run=True)
        self.assertEqual(result, 'dry run: Play validated the release; nothing was committed')
        self.assertEqual((fake.live, fake.commits), (before, 0))
        self.assertEqual([c for c in fake.calls() if c[0] != 'GET'],
                         [('POST', 'edits'), ('PUT', 'edits/e1/tracks/production'), ('POST', 'edits/e1:validate'),
                          ('DELETE', 'edits/e1')])

    def test_refusals_change_nothing(self):
        cases = [
            (dict(version_code=1030), tester_tracks(), r'Track alpha has no release with versionCode 1030 .*tag'),
            (dict(version_code=1027), tester_tracks(alpha=[release('0.1.8 (1027)', [1027], 'inProgress',
                                                                   userFraction=0.5)]), 'is not completed'),
            (dict(), tester_tracks(alpha=[release('0.1.8 (1027)', [1027], 'draft')]), 'no completed release'),
            (dict(version_code=1021), tester_tracks(production=[release('0.1.8 (1027)', [1027])]),
             'Production already holds versionCode 1027.*not newer'),
            (dict(version_code=1027), tester_tracks(production=[release('0.1.8 (1027)', [1027])]),
             'Production already holds versionCode 1027'),
            (dict(version_code=1027, rollout=20), tester_tracks(), 'no staged rollout for an app.s first production'),
        ]
        for kwargs, tracks, pattern in cases:
            fake = FakeProduction(tracks)
            before = json.loads(json.dumps(fake.live))
            with self.subTest(kwargs=kwargs, pattern=pattern), self.assertRaisesRegex(play.PlayError, pattern):
                play.promote(client(fake), **kwargs)
            self.assertEqual((fake.live, fake.commits), (before, 0))
            self.assertFalse(any(m == 'PUT' for m, _ in fake.calls()))
            self.assertEqual(fake.calls()[-1][0], 'DELETE')

    def test_production_must_cover_every_eu_state(self):
        for countries, pattern in [({'production': ['US', 'DE']}, r'not available in AT, BE'),
                                   ({}, 'Production has no country list')]:
            fake = FakeProduction(tester_tracks(), countries=countries)
            with self.subTest(countries=countries), self.assertRaisesRegex(play.PlayError, pattern):
                play.promote(client(fake), 1027)
            self.assertEqual(fake.commits, 0)
            self.assertFalse(any(m == 'PUT' for m, _ in fake.calls()))

    def test_bad_input_is_refused_before_any_request(self):
        for kwargs, pattern in [(dict(rollout='0'), 'above 0'), (dict(rollout='101'), 'at most 100'),
                                (dict(rollout='0.001'), 'too close'), (dict(rollout='99.999'), 'too close'),
                                (dict(rollout='lots'), 'not a percentage'), (dict(from_track='alpha,beta'), 'one testing'),
                                (dict(from_track='production'), 'testing tracks first'),
                                (dict(version_code=0), 'outside')]:
            fake = FakeProduction(tester_tracks())
            with self.subTest(kwargs=kwargs), self.assertRaisesRegex(play.PlayError, pattern):
                play.promote(client(fake), **kwargs)
            self.assertEqual(fake.requests, [])

    def test_unsent_console_changes_explain_what_to_do(self):
        fake = FakeProduction(tester_tracks(), pending_console_changes=True)
        with self.assertRaisesRegex(play.PlayError, 'Publishing overview.*--not-sent-for-review'):
            play.promote(client(fake), 1027)
        self.assertEqual(fake.commits, 0)
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))
        fake = FakeProduction(tester_tracks(), pending_console_changes=True)
        _, result = play.promote(client(fake), 1027, not_sent_for_review=True)
        self.assertEqual(fake.commit_queries, ['changesInReviewBehavior=ERROR_IF_IN_REVIEW&changesNotSentForReview=true'])
        self.assertIn('not sent for review: send it from Play Console', result)
        self.assertEqual(fake.track('production')['releases'][0]['status'], 'completed')

    def test_a_review_in_progress_changes_nothing(self):
        fake = FakeProduction(tester_tracks(), in_review=True)
        before = json.loads(json.dumps(fake.live))
        with self.assertRaisesRegex(play.PlayError, "still in Google's review.*nothing was committed") as caught:
            play.promote(client(fake), 1027)
        self.assertNotIn('--cancel-review', str(caught.exception))
        self.assertEqual((fake.live, fake.commits), (before, 0))
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_server_error_on_commit_is_an_unknown_outcome(self):
        fake = FakeProduction(tester_tracks(), fail=lambda method, path: ':commit' in path)
        with self.assertRaisesRegex(play.PlayError, 'whether Play applied the commit is unknown'):
            play.promote(client(fake), 1027)

    def test_a_failed_reread_after_the_commit_says_it_was_committed(self):
        fake = FakeProduction(tester_tracks())

        def fail_after_commit(method, url, headers, body, timeout):
            if fake.commits and url.endswith('/edits') and method == 'POST':
                raise OSError('network down')
            return fake(method, url, headers, body, timeout)
        with self.assertRaisesRegex(play.VerifyError, 'commit succeeded, but re-reading production failed'):
            play.promote(play.Play(ACCOUNT, http=fail_after_commit, sign=lambda k, m: b's', clock=lambda: 1000), 1027)
        self.assertEqual(fake.track('production')['releases'][0]['status'], 'completed')

    def test_verification_failure_is_reported(self):
        fake = FakeProduction(tester_tracks())

        def drop_on_commit(method, url, headers, body, timeout):
            status, payload = fake(method, url, headers, body, timeout)
            if ':commit' in url:
                fake.track('production')['releases'] = []
            return status, payload
        with self.assertRaisesRegex(play.VerifyError, 'fresh edit shows no releases'):
            play.promote(play.Play(ACCOUNT, http=drop_on_commit, sign=lambda k, m: b's', clock=lambda: 1000), 1027)

    def test_command_prints_the_plan_and_result(self):
        fake = FakeProduction(tester_tracks())
        original = play.Play.from_file
        play.Play.from_file = classmethod(lambda cls, path, **kw: client(fake))
        self.addCleanup(setattr, play.Play, 'from_file', original)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = play.main(['promote', '--service-account', 'unused.json', '--version-code', '1027', '--dry-run'])
        self.assertEqual(code, 0)
        self.assertIn('Promote: dry run: Play validated the release', out.getvalue())
        self.assertEqual(fake.commits, 0)


def staged(status='inProgress', fraction=0.2):
    return [release('0.1.9 (1031)', [1031], status, userFraction=fraction), release('0.1.8 (1027)', [1027])]


class Rollout(unittest.TestCase):
    def run_rollout(self, production, action, **kwargs):
        fake = FakeProduction([track('production', *production)])
        lines, result = play.rollout(client(fake), action, **kwargs)
        return fake, lines, result

    def test_raises_the_percentage_and_keeps_the_serving_release(self):
        fake, lines, result = self.run_rollout(staged(), '50')
        self.assertEqual(fake.track('production')['releases'], [release('0.1.9 (1031)', [1031], 'inProgress', userFraction=0.5),
                                                                release('0.1.8 (1027)', [1027])])
        self.assertEqual(lines, ["production: '0.1.9 (1031)' [inProgress, versionCodes 1031] at 20% -> "
                                 "'0.1.9 (1031)' [inProgress, versionCodes 1031] at 50%"])
        self.assertEqual(result, 'committed; a fresh edit shows the change')

    def test_complete_and_100_drop_the_old_release(self):
        for action in ['complete', '100']:
            fake, _, _ = self.run_rollout(staged(), action)
            with self.subTest(action=action):
                self.assertEqual(fake.track('production')['releases'], [release('0.1.9 (1031)', [1031])])

    def test_halt_and_resume(self):
        fake, _, _ = self.run_rollout(staged(), 'halt')
        self.assertEqual(fake.track('production')['releases'][0]['status'], 'halted')
        self.assertEqual(fake.track('production')['releases'][1], release('0.1.8 (1027)', [1027]))
        fake, _, _ = self.run_rollout(staged('halted'), 'resume')
        self.assertEqual(fake.track('production')['releases'][0],
                         release('0.1.9 (1031)', [1031], 'inProgress', userFraction=0.2))
        for production, action, expected in [(staged('halted'), 'halt', 'already halted'),
                                             (staged(), 'resume', 'not halted; nothing to resume')]:
            fake, _, result = self.run_rollout(production, action)
            self.assertEqual((result, fake.commits), (expected, 0))

    def test_a_halted_full_release_can_only_resume(self):
        full = [release('0.1.9 (1031)', [1031], 'halted'), release('0.1.8 (1027)', [1027])]
        fake, _, _ = self.run_rollout(full, 'resume')
        self.assertEqual(fake.track('production')['releases'], [release('0.1.9 (1031)', [1031])])
        for action in ['50', 'complete']:
            fake = FakeProduction([track('production', *full)])
            with self.subTest(action=action), self.assertRaisesRegex(play.PlayError, 'halted full release'):
                play.rollout(client(fake), action)
            self.assertEqual(fake.commits, 0)

    def test_refusals_change_nothing(self):
        for production, action, pattern in [(staged(), '10', 'only goes up'), (staged(), '20', 'only goes up'),
                                            ([release('0.1.8 (1027)', [1027])], '50', 'no staged rollout'),
                                            ([], 'complete', 'no staged rollout'), (staged(), 'soon', 'not a percentage')]:
            fake = FakeProduction([track('production', *production)])
            before = json.loads(json.dumps(fake.live))
            with self.subTest(action=action), self.assertRaisesRegex(play.PlayError, pattern):
                play.rollout(client(fake), action)
            self.assertEqual((fake.live, fake.commits), (before, 0))

    def test_dry_run_commits_nothing(self):
        fake, _, result = self.run_rollout(staged(), 'complete', dry_run=True)
        self.assertEqual(result, 'dry run: Play validated the change; nothing was committed')
        self.assertEqual(fake.commits, 0)
        self.assertEqual(fake.calls()[-1], ('DELETE', 'edits/e1'))

    def test_a_review_in_progress_changes_nothing_and_never_offers_to_cancel(self):
        fake = FakeProduction([track('production', *staged())], in_review=True)
        before = json.loads(json.dumps(fake.live))
        with self.assertRaisesRegex(play.PlayError, "still in Google's review.*nothing was committed") as caught:
            play.rollout(client(fake), '50')
        self.assertNotIn('--cancel-review', str(caught.exception))
        self.assertEqual(fake.commit_queries, ['changesInReviewBehavior=ERROR_IF_IN_REVIEW'])
        self.assertEqual((fake.live, fake.commits), (before, 0))


if __name__ == '__main__':
    unittest.main()
