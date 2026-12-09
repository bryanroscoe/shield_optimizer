#!/usr/bin/env python3
"""Resolve the release versionCode and talk to the Google Play Developer API.

Subcommands:
  version   Read tauri.conf.json, check a mobile-v* tag against it, print the versionCode.
  highest   Print the highest versionCode Play already holds (every bundle, APK and track).
  next-code Choose the versionCode a release uploads with, read against Play (see choose_version_code).
  upload    Upload a verified AAB once and release it on one or more tracks (comma-separated),
            as a draft unless told otherwise, in a single edit. Refuses a track whose country
            list leaves out an EU state. --notes-file sets the release's "What's new".
  notes     Set "What's new" on releases already on Play, matched by versionCode, changing
            nothing else on their tracks (`--dry-run` only reads and prints what would change).
  notes-check
            Validate the "What's new" files in v2/mobile/store-listing/whats-new (one version's,
            which must then exist, or all of them).
  geo-check Read-only: fail when a track or an active one-time product leaves out an EU state.
  promote   Release a build already released to testers (completed on `alpha`) to production, with its
            name and What's new, at 100% or as a staged rollout; no rebuild or upload.
            `--dry-run` has Play validate it and commits nothing.
  rollout   Change production's staged rollout: raise the percentage, complete, halt or resume.
  listing   Compare the store listing in v2/mobile/store-listing with Play (`listing diff`, read-only),
            or apply only what differs and commit it (`listing publish --confirm PACKAGE`).

EU Geo-blocking Regulation (EU) 2018/302: Play asks that an app distributed in the EU be
accessible EU-wide, so every track with a country list and every active one-time product (Pro
and the tips) must cover all 27 member states (v2/mobile/PLAY-CONSOLE-WALKTHROUGH.md, requirements table).

Standard library plus the `openssl` binary only, so the release path has no third-party Python
dependency. Credentials are read from files and never printed; API errors print Google's
message, which never contains them.
"""
import argparse
import base64
import copy
import difflib
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import unicodedata
import urllib.error
import urllib.parse
import urllib.request

PACKAGE = 'com.atvoptimizer.mobile'
API = 'https://androidpublisher.googleapis.com/androidpublisher/v3/applications'
UPLOAD_API = 'https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications'
TOKEN_URL = 'https://oauth2.googleapis.com/token'
SCOPE = 'https://www.googleapis.com/auth/androidpublisher'
MAX_VERSION_CODE = 2100000000
DERIVED = 'derived from version'
MOBILE_DIR = Path(__file__).resolve().parents[1]
REPO_DIR = MOBILE_DIR.parents[1]
VERSION_PATTERN = r'(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z.-]+)?'
EU_COUNTRIES = frozenset('AT BE BG CY CZ DE DK EE ES FI FR GR HR HU IE IT LT LU LV MT NL PL PT RO SE SI SK'.split())


class PlayError(Exception):
    def __init__(self, message, status=None):
        super().__init__(message)
        self.status = status


class VerifyError(PlayError):
    """The commit succeeded but a fresh edit disagrees; `lines` is what was applied."""

    def __init__(self, message, lines):
        super().__init__(message)
        self.lines = lines


def resolve_version(config_path, tag=None, override=None):
    config = json.loads(Path(config_path).read_text())
    version = config.get('version', '')
    match = re.fullmatch(VERSION_PATTERN, version)
    if not match:
        raise PlayError(f'tauri.conf.json version {version!r} is not semver')
    if tag is not None and tag != f'mobile-v{version}':
        raise PlayError(f'Tag {tag} does not match tauri.conf.json version {version}; expected mobile-v{version}')
    if override:
        code = int(override)
        source = 'override'
    elif config.get('bundle', {}).get('android', {}).get('versionCode') is not None:
        code = int(config['bundle']['android']['versionCode'])
        source = 'tauri.conf.json bundle.android.versionCode'
    else:
        major, minor, patch = (int(x) for x in match.groups()[:3])
        code = major * 1000000 + minor * 1000 + patch
        source = DERIVED
    if not 0 < code <= MAX_VERSION_CODE:
        raise PlayError(f'versionCode {code} is outside 1..{MAX_VERSION_CODE}')
    return {'version': version, 'version_code': code, 'version_code_source': source}


def b64url(data):
    return base64.urlsafe_b64encode(data).rstrip(b'=').decode()


def default_sign(private_key_pem, message):
    # The key only ever touches a 0600 file in a private temp directory, removed on exit.
    with tempfile.TemporaryDirectory() as directory:
        key_path = Path(directory) / 'key.pem'
        fd = os.open(key_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, 'w') as handle:
            handle.write(private_key_pem)
        result = subprocess.run(['openssl', 'dgst', '-sha256', '-sign', str(key_path)],
                                input=message, capture_output=True, check=False, timeout=30)
    if result.returncode != 0:
        raise PlayError('openssl could not sign the service-account token request')
    return result.stdout


def default_http(method, url, headers, body, timeout):
    request = urllib.request.Request(url, data=body, method=method, headers=headers)
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        return error.code, error.read()


class Play:
    def __init__(self, service_account, package=PACKAGE, http=default_http, sign=default_sign, clock=time.time):
        self.account = service_account
        self.package = package
        self.http = http
        self.sign = sign
        self.clock = clock
        self.token = None

    @classmethod
    def from_file(cls, path, **kwargs):
        try:
            account = json.loads(Path(path).read_text())
        except (OSError, ValueError) as error:
            raise PlayError(f'Cannot read the service-account file: {type(error).__name__}') from None
        for key in ['client_email', 'private_key']:
            if not isinstance(account.get(key), str) or not account[key]:
                raise PlayError(f'Service-account file is missing {key}')
        return cls(account, **kwargs)

    def authorize(self):
        now = int(self.clock())
        header = b64url(json.dumps({'alg': 'RS256', 'typ': 'JWT'}).encode())
        claims = b64url(json.dumps({'iss': self.account['client_email'], 'scope': SCOPE,
                                    'aud': self.account.get('token_uri', TOKEN_URL),
                                    'iat': now, 'exp': now + 3600}).encode())
        unsigned = f'{header}.{claims}'.encode()
        assertion = unsigned.decode() + '.' + b64url(self.sign(self.account['private_key'], unsigned))
        body = urllib.parse.urlencode({'grant_type': 'urn:ietf:params:oauth:grant-type:jwt-bearer',
                                       'assertion': assertion}).encode()
        status, payload = self.http('POST', self.account.get('token_uri', TOKEN_URL),
                                    {'Content-Type': 'application/x-www-form-urlencoded'}, body, 60)
        if status != 200:
            raise PlayError(f'Google refused the service-account token request (HTTP {status}): '
                            f'{error_message(payload)}')
        self.token = json.loads(payload)['access_token']

    def call(self, method, path, body=None, *, upload=None, content_type='application/octet-stream', timeout=120):
        if self.token is None:
            self.authorize()
        headers = {'Authorization': f'Bearer {self.token}'}
        if upload is not None:
            url = f'{UPLOAD_API}/{self.package}/{path}?uploadType=media'
            headers['Content-Type'] = content_type
            data = upload
        else:
            url = f'{API}/{self.package}/{path}'
            data = None if body is None else json.dumps(body).encode()
            if data is not None:
                headers['Content-Type'] = 'application/json'
        status, payload = self.http(method, url, headers, data, timeout)
        if not 200 <= status < 300:
            raise PlayError(f'{method} {path.split("?")[0]} failed (HTTP {status}): {error_message(payload)}', status)
        return json.loads(payload) if payload else {}

    def open_edit(self):
        return self.call('POST', 'edits', {})['id']

    def discard_edit(self, edit):
        # Never let a second failure here mask the error that made us discard.
        try:
            self.call('DELETE', f'edits/{edit}')
        except Exception:
            pass

    def highest(self, edit):
        codes = [0]
        codes += [int(b['versionCode']) for b in self.call('GET', f'edits/{edit}/bundles').get('bundles', [])]
        codes += [int(a['versionCode']) for a in self.call('GET', f'edits/{edit}/apks').get('apks', [])]
        for track in self.call('GET', f'edits/{edit}/tracks').get('tracks', []):
            for release in track.get('releases', []):
                codes += [int(code) for code in release.get('versionCodes', [])]
        return max(codes)

    def release_names(self, edit):
        return [(track['track'], release['name'])
                for track in self.call('GET', f'edits/{edit}/tracks').get('tracks', [])
                for release in track.get('releases', []) if release.get('name')]

    def eu_gaps(self, edit, track):
        """EU states missing from a track's countries, or None if the track has no country list.

        Internal testing has none, and a track Play has never released to answers with an empty
        list; neither restricts anyone, so neither counts as a gap here.
        """
        if track == 'internal':
            return None
        try:
            available = self.call('GET', f'edits/{edit}/countryAvailability/{track}')
        except PlayError as error:
            if 'does not support country availability' in str(error):
                return None
            raise
        countries = {c.get('countryCode') for c in available.get('countries', [])}
        if not countries:
            return None
        return sorted(EU_COUNTRIES - countries)

    def one_time_products(self):
        products, token = [], None
        while True:
            page = self.call('GET', 'oneTimeProducts' + (f'?pageToken={urllib.parse.quote(token)}' if token else ''))
            products += page.get('oneTimeProducts', [])
            token = page.get('nextPageToken')
            if not token:
                return products


def error_message(payload):
    try:
        return json.loads(payload)['error']['message']
    except (ValueError, KeyError, TypeError):
        return (payload or b'').decode(errors='replace')[:300] or 'no detail'


def highest(play):
    edit = play.open_edit()
    try:
        return play.highest(edit)
    finally:
        play.discard_edit(edit)


def semver_key(version):
    """Sort key for a semver string (build metadata ignored), or None when it isn't one."""
    match = re.fullmatch(r'(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?', version)
    if not match:
        return None
    major, minor, patch, pre = match.groups()
    core = (int(major), int(minor), int(patch))
    if pre is None:
        return core + ((1,),)
    return core + ((0,) + tuple((0, int(p), '') if p.isdigit() else (1, 0, p) for p in pre.split('.')),)


def choose_version_code(play, version, code, source, newer_than_testers=False, movable=False):
    """Return the versionCode to build with, checked against Play in a throwaway edit.

    Builds pushed to the mobile-internal branch take versionCodes between releases, so a code
    derived from the version can already be taken; it then moves to the next free code. A code
    someone set (bundle.android.versionCode or a dispatch override) never moves and must already
    be above Play, unless movable (internal builds, where only the newest code matters).

    Moving codes means the code no longer stops an old version from going out, so a release for
    testers (newer_than_testers) must carry a version above every release active on a track
    other than Internal testing: re-running a tag, or tagging an older commit, is refused.
    """
    edit = play.open_edit()
    try:
        current = play.highest(edit)
        if newer_than_testers:
            key = semver_key(version)
            for track, name in play.release_names(edit):
                match = re.fullmatch(r'(\S+) \(\d+\)', name)
                released = semver_key(match.group(1)) if match else None
                if track != 'internal' and released is not None and key <= released:
                    raise PlayError(f'Track {track} already has release {name!r}, which is not older than '
                                    f'{version}. Bump the version (mobile/scripts/bump-version.sh) for a new release')
    finally:
        play.discard_edit(edit)
    if code > current:
        chosen = code
    elif source == DERIVED or movable:
        chosen, source = current + 1, 'next free code on Play'
    else:
        raise PlayError(f'versionCode {code} ({source}) is not above {current}, the highest on Play. '
                        'Raise it, or unset it to take the next free code')
    if chosen > MAX_VERSION_CODE:
        raise PlayError(f'versionCode {chosen} is above {MAX_VERSION_CODE}')
    return {'highest': current, 'version_code': chosen, 'version_code_source': source}


def parse_tracks(track):
    tracks = str(track).split(',')
    for name in tracks:
        if not re.fullmatch(r'[a-z0-9:_-]+', name):
            raise PlayError(f'Unexpected track id {name!r}: give track ids separated by commas, no spaces')
        if name == 'production' or name.endswith(':production'):
            raise PlayError('Builds go to testing tracks first; release a tested one to production with promote')
    if len(set(tracks)) != len(tracks):
        raise PlayError('A Play track is listed twice')
    return tracks


def upload(play, aab, track, status, version_code, release_name, notes=None, expected_sha256=None,
           cancel_review=False):
    if status not in ['draft', 'completed']:
        raise PlayError('Release status must be draft or completed')
    tracks = parse_tracks(track)
    if notes is not None:
        problems = check_notes(notes)
        if problems:
            raise PlayError("What's new is not valid: " + '; '.join(problems) + '; no Play edit opened')
    data = Path(aab).read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    if expected_sha256 is not None and (not re.fullmatch(r'[0-9a-f]{64}', expected_sha256)
                                         or digest != expected_sha256):
        raise PlayError('AAB differs from the explicitly verified SHA-256; no Play edit opened')
    edit = play.open_edit()
    committed = False
    try:
        current = play.highest(edit)
        if version_code <= current:
            raise PlayError(f'versionCode {version_code} is not above the highest code on Play ({current})')
        for name in tracks:
            gaps = play.eu_gaps(edit, name)
            if gaps:
                raise PlayError(f'Track {name} is not available in {", ".join(gaps)}. The EU geo-blocking rule '
                                'needs every EU state: add them in Play Console > Test and release > '
                                f'{name} > Countries / regions, then publish again')
        bundle = play.call('POST', f'edits/{edit}/bundles', upload=data, timeout=900)
        if int(bundle.get('versionCode', -1)) != version_code:
            raise PlayError(f'Play read versionCode {bundle.get("versionCode")} from the bundle, expected {version_code}')
        if bundle.get('sha256', '').lower() != digest:
            raise PlayError('Play reports a different SHA-256 for the uploaded bundle')
        release = {'name': release_name, 'versionCodes': [str(version_code)], 'status': status}
        if notes:
            release['releaseNotes'] = [{'language': NOTES_LANGUAGE, 'text': notes}]
        for name in tracks:
            play.call('PUT', f'edits/{edit}/tracks/{name}', {'track': name, 'releases': [release]})
        play.call('POST', f'edits/{edit}:validate')
        commit_edit(play, edit, retry_hint='Run highest before publishing again: Play may already hold this '
                    'versionCode', cancel_review=cancel_review)
        committed = True
    finally:
        if not committed:
            play.discard_edit(edit)
    return {'package': play.package, 'track': ','.join(tracks), 'status': status, 'version_code': version_code,
            'release_name': release_name, 'aab_sha256': digest, 'previous_highest_version_code': current,
            'release_notes': {'language': NOTES_LANGUAGE, 'characters': notes_length(notes)} if notes else None}


# "What's new" (Play's release notes): one plain-text file per app version, en-US, kept with the
# store listing as store-listing/whats-new/<version>.txt (store-listing/README.md).
WHATS_NEW_DIR = MOBILE_DIR / 'store-listing' / 'whats-new'
NOTES_LANGUAGE = 'en-US'
NOTES_LIMIT = 500
NOTES_PLACEHOLDER = re.compile(r'(?i:\b(TODO|TBD|FIXME)\b|lorem ipsum|placeholder)|\bXXX+\b|\{\{|\}\}')
NOTES_MARKUP = [
    (re.compile(r'<[A-Za-z/!?][^>]*>'), 'an HTML tag or <placeholder>'),
    (re.compile(r'&(#\d+|#x[0-9A-Fa-f]+|[A-Za-z]+);'), 'an HTML entity'),
    (re.compile(r'\*\*|__'), 'Markdown emphasis (** or __)'),
    (re.compile(r'`'), 'a Markdown backtick'),
    (re.compile(r'\[[^\]\n]*\]\([^)\n]*\)'), 'a Markdown link'),
    (re.compile(r'(?m)^#{1,6} '), 'a Markdown heading'),
]


def shown(path):
    """A path as a person reads it: relative to the repository when it is inside it."""
    path = Path(path)
    try:
        return str(path.resolve().relative_to(REPO_DIR))
    except ValueError:
        return str(path)


def notes_length(text):
    """Characters toward Play's 500-character limit.

    Unicode characters (code points), except that one outside the Basic Multilingual Plane, such
    as an emoji, counts twice, as it does in Java's String.length(). Whichever way Play counts, a
    text that passes here is within its limit.
    """
    return len(text.encode('utf-16-le')) // 2


def prepare_notes(raw):
    """The text as it is sent: LF line endings, no trailing spaces, no blank lines at either end."""
    return '\n'.join(line.rstrip(' \t') for line in raw.replace('\r\n', '\n').split('\n')).strip('\n ')


def check_notes(text):
    """Every problem with a What's new text, as it will be sent; empty when it is fine."""
    problems = []
    if not text.strip():
        problems.append('it is empty')
    length = notes_length(text)
    if length > NOTES_LIMIT:
        problems.append(f"it is {length} characters, over Play's {NOTES_LIMIT}-character limit")
    hidden = sorted({f'U+{ord(c):04X}' for c in text
                     if c != '\n' and unicodedata.category(c) in ('Cc', 'Cf', 'Cs', 'Co', 'Cn')})
    if hidden:
        problems.append(f'it has tabs, control or invisible characters ({", ".join(hidden)}); plain text only')
    for pattern, what in NOTES_MARKUP:
        found = pattern.search(text)
        if found:
            problems.append(f'it has {what} ({found.group(0)[:40]!r}); Play shows plain text only')
    found = NOTES_PLACEHOLDER.search(text)
    if found:
        problems.append(f'it still has a placeholder ({found.group(0)[:40]!r})')
    return problems


def load_notes(path):
    """Read, prepare and validate a What's new file. Raises PlayError naming every problem."""
    path = Path(path)
    try:
        raw = path.read_bytes().decode('utf-8')
    except OSError as error:
        raise PlayError(f'Cannot read {shown(path)}: {error.strerror or error}') from None
    except UnicodeDecodeError:
        raise PlayError(f'{shown(path)} is not UTF-8 text') from None
    text = prepare_notes(raw)
    problems = check_notes(text)
    if problems:
        raise PlayError(f"What's new in {shown(path)} is not valid: " + '; '.join(problems))
    return text


def notes_path(version, notes_dir=WHATS_NEW_DIR):
    if not re.fullmatch(VERSION_PATTERN, version or ''):
        raise PlayError(f'{version!r} is not an app version (X.Y.Z or X.Y.Z-pre)')
    return Path(notes_dir) / f'{version}.txt'


def find_notes(version, notes_dir=WHATS_NEW_DIR, required=False):
    """The version's What's new as {'path', 'text'}, or None when it has none and none is required.

    A file that exists is always validated: an invalid one is an error, never skipped.
    """
    path = notes_path(version, notes_dir)
    if not path.exists():
        if required:
            raise PlayError(f"No What's new for {version}: write {shown(path)} (plain text, at most "
                            f'{NOTES_LIMIT} characters; v2/mobile/store-listing/README.md) and merge it before tagging')
        return None
    return {'path': str(path.resolve()), 'text': load_notes(path)}


def check_notes_dir(notes_dir=WHATS_NEW_DIR):
    """(report lines, problems) for every file in the What's new folder."""
    notes_dir = Path(notes_dir)
    lines, problems = [], []
    # Hidden files (.DS_Store and the like) are never committed or sent, so they are not checked.
    files = sorted(f for f in notes_dir.iterdir() if not f.name.startswith('.')) if notes_dir.is_dir() else []
    for path in files:
        version = path.name[:-len('.txt')] if path.name.endswith('.txt') else None
        if path.is_dir() or version is None or not re.fullmatch(VERSION_PATTERN, version):
            problems.append(f'{shown(path)}: only <version>.txt files belong here (for example 0.1.8.txt)')
            continue
        try:
            text = load_notes(path)
        except PlayError as error:
            problems.append(str(error))
            continue
        lines.append(f'{shown(path)}: {notes_length(text)} of {NOTES_LIMIT} characters')
    if not files:
        lines.append(f"{shown(notes_dir)}: no What's new files")
    return lines, problems


def release_version(name):
    """The app version in a release name CI gives, without build metadata, or None.

    Tag releases are named '0.1.7 (1021)' and mobile-internal builds '0.1.8+internal.1030 (1030)'.
    """
    match = re.fullmatch(r'(\S+) \((\d+)\)', name or '')
    if not match:
        return None
    version = match.group(1).split('+', 1)[0]
    return version if re.fullmatch(VERSION_PATTERN, version) else None


def current_notes(release):
    return next((note.get('text', '') for note in release.get('releaseNotes') or []
                 if note.get('language') == NOTES_LANGUAGE), None)


def notes_with(existing, text):
    """releaseNotes with the en-US entry set to text; every other language is kept as it was."""
    notes = [dict(note) for note in existing or []]
    for note in notes:
        if note.get('language') == NOTES_LANGUAGE:
            note['text'] = text
            return notes
    return notes + [{'language': NOTES_LANGUAGE, 'text': text}]


def holds(release, code):
    return code in [str(c) for c in release.get('versionCodes', [])]


def describe_release(release):
    codes = ', '.join(str(code) for code in release.get('versionCodes', [])) or 'none'
    return f'{release.get("name") or "(unnamed)"!r} [{release.get("status", "no status")}, versionCodes {codes}]'


def set_release_notes(play, track, version=None, version_code=None, notes_file=None,
                      notes_dir=WHATS_NEW_DIR, dry_run=False, cancel_review=False):
    """Set What's new on the releases holding version_code on each track, and nothing else.

    A release is matched by versionCode, which names exactly one build; release names are free
    text and a mobile-internal build can carry the same version as a tag release. With only
    `version`, the code is the one in the tag release CI named '<version> (<code>)' on these
    tracks. The text comes from notes_file, else from the version's whats-new file (`version`, or
    the version in the matched releases' names).

    Each track is written back exactly as Play returned it, with only the matched releases' en-US
    releaseNotes changed: status, versionCodes, name, userFraction, countryTargeting,
    inAppUpdatePriority, other languages and the track's other releases are untouched. Every
    track must hold the code, or nothing is sent. Any error discards the edit; dry_run always does.
    """
    tracks = parse_tracks(track)
    if version is None and version_code is None:
        raise PlayError('Give the app version (--version) or the release versionCode (--version-code)')
    if version_code is not None and not 0 < int(version_code) <= MAX_VERSION_CODE:
        raise PlayError(f'versionCode {version_code} is outside 1..{MAX_VERSION_CODE}')
    text, source = None, None
    if notes_file is not None:
        text, source = load_notes(notes_file), shown(notes_file)
    elif version is not None:
        path = notes_path(version, notes_dir)
        text, source = load_notes(path), shown(path)
    edit = play.open_edit()
    committed = False
    try:
        listed = {t.get('track'): t for t in play.call('GET', f'edits/{edit}/tracks').get('tracks', [])}
        if version_code is None:
            codes = {str(code) for name in tracks for release in listed.get(name, {}).get('releases', [])
                     for code in release.get('versionCodes', [])
                     if release.get('name') == f'{version} ({code})'}
            if len(codes) != 1:
                found = 'none' if not codes else ', '.join(sorted(codes))
                raise PlayError(f"Cannot tell which release is {version}: releases named '{version} (<code>)' on "
                                f'{", ".join(tracks)} hold versionCodes {found}. Give --version-code')
            version_code = codes.pop()
        code = str(int(version_code))
        targets, missing = {}, []
        for name in tracks:
            releases = listed.get(name, {}).get('releases', [])
            matched = [index for index, release in enumerate(releases) if holds(release, code)]
            if matched:
                targets[name] = matched
            else:
                held = '; '.join(describe_release(r) for r in releases) or 'no releases'
                missing.append(f'track {name} has no release with versionCode {code} (it has {held})')
        if missing:
            raise PlayError('Nothing was changed: ' + '; '.join(missing))
        if text is None:
            versions = {release_version(listed[name]['releases'][index].get('name'))
                        for name, indexes in targets.items() for index in indexes}
            if len(versions) != 1 or None in versions:
                raise PlayError(f'Cannot tell the app version from the names of the releases holding {code}; '
                                'give --version or --notes-file')
            path = notes_path(versions.pop(), notes_dir)
            text, source = load_notes(path), shown(path)
        lines = [f"What's new {NOTES_LANGUAGE} from {source} ({notes_length(text)} of {NOTES_LIMIT} characters):"]
        lines += [f'    {line}'.rstrip() for line in text.split('\n')]
        bodies = {}
        for name in tracks:
            body = copy.deepcopy(listed[name])
            changed = False
            for index, release in enumerate(body.get('releases', [])):
                if index not in targets[name]:
                    lines.append(f'track {name}: kept as it is: {describe_release(release)}')
                    continue
                old = current_notes(release)
                if old == text:
                    lines.append(f"track {name}: {describe_release(release)}: What's new already this text")
                    continue
                before = 'none' if not old else f'{notes_length(old)} characters'
                lines.append(f"track {name}: {describe_release(release)}: What's new {before} -> "
                             f'{notes_length(text)} characters')
                if old:
                    lines += [f'    was: {line}'.rstrip() for line in old.split('\n')]
                release['releaseNotes'] = notes_with(release.get('releaseNotes'), text)
                changed = True
            if changed:
                bodies[name] = body
        if dry_run:
            return lines, 'dry run: nothing was sent to Play' + ('' if bodies else ' (nothing would change)')
        if not bodies:
            return lines, 'nothing to change'
        for name, body in bodies.items():
            play.call('PUT', f'edits/{edit}/tracks/{name}', body)
        play.call('POST', f'edits/{edit}:validate')
        commit_edit(play, edit, retry_hint='Run notes --dry-run to see the live state before trying again',
                    cancel_review=cancel_review)
        committed = True
    finally:
        if not committed:
            play.discard_edit(edit)
    check = play.open_edit()
    try:
        fresh = {t.get('track'): t for t in play.call('GET', f'edits/{check}/tracks').get('tracks', [])}
    finally:
        play.discard_edit(check)
    wrong = []
    for name in bodies:
        matched = [r for r in fresh.get(name, {}).get('releases', []) if holds(r, code)]
        if not matched or any(current_notes(r) != text for r in matched):
            wrong.append(name)
    if wrong:
        raise VerifyError('The commit succeeded, but re-reading Play through a fresh edit shows other '
                          f"What's new text on {', '.join(wrong)}. Run notes --dry-run to compare again", lines)
    return lines, f"committed on {', '.join(bodies)}; a fresh edit shows the new text on every matched release"


def geo_check(play):
    """Return (report lines, problems) for every track and every active one-time purchase option."""
    lines, problems = [], []
    edit = play.open_edit()
    try:
        for track in play.call('GET', f'edits/{edit}/tracks').get('tracks', []):
            name = track['track']
            released = any(r.get('versionCodes') for r in track.get('releases', []))
            gaps = play.eu_gaps(edit, name)
            if gaps is None:
                if released and name != 'internal':
                    problems.append(f'track {name} has releases but no country list')
                lines.append(f'track {name}: no country list' + (' (internal testing has none)' if name == 'internal' else ''))
            elif gaps:
                problems.append(f'track {name} is missing {", ".join(gaps)}')
                lines.append(f'track {name}: missing {", ".join(gaps)}')
            else:
                lines.append(f'track {name}: all EU states')
    finally:
        play.discard_edit(edit)
    for product in play.one_time_products():
        restricted = sorted(EU_COUNTRIES & set(product.get('restrictedPaymentCountries', {}).get('regionCodes', [])))
        if restricted:
            problems.append(f'product {product.get("productId")} restricts payment methods in {", ".join(restricted)}')
            lines.append(f'product {product.get("productId")}: payment restricted in {", ".join(restricted)}')
        for option in product.get('purchaseOptions', []):
            label = f'{product.get("productId")}/{option.get("purchaseOptionId")}'
            if option.get('state') != 'ACTIVE':
                lines.append(f'product {label}: {option.get("state", "not active")}, skipped')
                continue
            available = {c.get('regionCode') for c in option.get('regionalPricingAndAvailabilityConfigs', [])
                         if c.get('availability') == 'AVAILABLE'}
            gaps = sorted(EU_COUNTRIES - available)
            if gaps:
                problems.append(f'product {label} is not available in {", ".join(gaps)}')
            lines.append(f'product {label}: ' + (f'missing {", ".join(gaps)}' if gaps else 'all EU states'))
    return lines, problems


PRODUCTION = 'production'
STAGED = ('inProgress', 'halted')
NOT_SENT_FOR_REVIEW = 'changesNotSentForReview'
# Play's default for a commit cancels whatever is in review (a production release, a listing change)
# and resubmits it with this edit, so its review starts over; for promote it would also send
# production a build Google hasn't approved for testers yet. Every commit refuses instead, unless a
# person asks to cancel (`cancel_review`, never offered by promote or rollout).
IN_REVIEW = 'changesInReviewBehavior=ERROR_IF_IN_REVIEW'
CANCEL_REVIEW = 'changesInReviewBehavior=CANCEL_IN_REVIEW_AND_SUBMIT'


def parse_percent(value):
    """A rollout percentage (0 < p <= 100) that Play can take as a userFraction, or PlayError."""
    try:
        percent = float(str(value).strip().rstrip('%'))
    except ValueError:
        raise PlayError(f'Rollout {value!r} is not a percentage (for example 20 or 100)') from None
    if not 0 < percent <= 100:
        raise PlayError(f'Rollout {value!r} must be above 0 and at most 100')
    if percent < 100 and not 0 < round(percent / 100, 4) < 1:
        raise PlayError(f'Rollout {value!r} is too close to 0 or 100 for a staged rollout')
    return percent


def commit_edit(play, edit, not_sent_for_review=None, retry_hint='', cancel_review=None):
    """Commit an edit without disturbing a review in progress, explaining what a person must do.

    not_sent_for_review and cancel_review are None for a command that has no such option and False
    when it has the option but it wasn't given; an error suggests an option only when it is False.
    """
    query = f'?{CANCEL_REVIEW if cancel_review else IN_REVIEW}' + \
        (f'&{NOT_SENT_FOR_REVIEW}=true' if not_sent_for_review else '')
    try:
        play.call('POST', f'edits/{edit}:commit{query}')
    except PlayError as error:
        if NOT_SENT_FOR_REVIEW in str(error) and not not_sent_for_review:
            raise PlayError(f'{error}. Play Console holds changes that were not sent for review, so this edit '
                            'cannot be sent on its own: open Publishing overview and send or remove them, then run '
                            'again' + ('' if not_sent_for_review is None else ' (or run again with '
                            '--not-sent-for-review and send everything for review from Publishing overview)'),
                            error.status) from None
        if error.status is not None and error.status >= 500:
            raise PlayError(f'{error}; whether Play applied the commit is unknown. {retry_hint}', error.status) from None
        if error.status == 400 and NOT_SENT_FOR_REVIEW not in str(error) and \
                any(word in str(error).lower() for word in ('review', 'precondition')):
            if cancel_review:
                raise PlayError(f'{error}. Play refused to withdraw the review in progress (Publishing overview) '
                                'even when asked to; nothing was committed. Run again once the review is done',
                                error.status) from None
            raise PlayError(f'{error}. Something is still in Google\'s review (Publishing overview), such as a '
                            'production or testing release or a listing change; nothing was committed. Run again '
                            'once the review is done' + ('' if cancel_review is None else ', or run again with '
                            '--cancel-review to withdraw what is in review and send it again together with this '
                            'change (its review starts over)'), error.status) from None
        raise
    except Exception as error:
        # A timeout or dropped connection can arrive after Play applied the commit.
        raise PlayError(f'The commit request failed ({error}); whether Play applied it is unknown. '
                        f'{retry_hint}') from None


def reread_production(play, lines):
    """Production's releases through a fresh edit; after a commit, a failed read is no failed release."""
    try:
        return production_snapshot(play).get(PRODUCTION, {}).get('releases', [])
    except Exception as error:
        raise VerifyError(f'The commit succeeded, but re-reading production failed ({error}). Read it again '
                          'before changing anything', lines) from None


def production_snapshot(play):
    edit = play.open_edit()
    try:
        return {t.get('track'): t for t in play.call('GET', f'edits/{edit}/tracks').get('tracks', [])}
    finally:
        play.discard_edit(edit)


def promote(play, version_code=None, from_track='alpha', rollout=100, dry_run=False, not_sent_for_review=False):
    """Release a build already released to testers to production, without rebuilding or uploading.

    The build is the release holding version_code (default: the newest completed one) on
    from_track, a testing track it was rolled out on, completed. Its name and What's new go with it.
    rollout 100 releases it to everyone (status completed); below 100 is a staged rollout
    (inProgress at that fraction) that keeps the release production serves now for everyone else.
    Play allows no staged rollout for an app's first production release. Refused: a build that
    isn't completed on from_track, one at or below what production holds, and a production country
    list missing an EU state. Play validates the edit; dry_run discards it there, so nothing changes.
    The commit fails, changing nothing, while anything is in Google's review, the testing release
    included: production gets only a build Google has approved for testers.
    """
    sources = parse_tracks(from_track)
    if len(sources) != 1:
        raise PlayError('Promote from one testing track')
    source = sources[0]
    percent = parse_percent(rollout)
    if version_code is not None and not 0 < int(version_code) <= MAX_VERSION_CODE:
        raise PlayError(f'versionCode {version_code} is outside 1..{MAX_VERSION_CODE}')
    edit = play.open_edit()
    committed = False
    try:
        listed = {t.get('track'): t for t in play.call('GET', f'edits/{edit}/tracks').get('tracks', [])}
        tested = [r for r in listed.get(source, {}).get('releases', []) if r.get('status') == 'completed']
        if version_code is None:
            if not tested:
                raise PlayError(f'Track {source} has no completed release to promote')
            chosen = max(tested, key=lambda r: max(int(c) for c in r.get('versionCodes', ['0'])))
        else:
            code = str(int(version_code))
            matched = [r for r in listed.get(source, {}).get('releases', []) if holds(r, code)]
            if not matched:
                held = '; '.join(describe_release(r) for r in listed.get(source, {}).get('releases', [])) or 'no releases'
                raise PlayError(f'Track {source} has no release with versionCode {code} (it has {held}). Release it '
                                'to testers first: a mobile-v* tag does that')
            chosen = matched[0]
            if chosen.get('status') != 'completed':
                raise PlayError(f'{describe_release(chosen)} on {source} is not completed: testers do not all have '
                                'it yet, so it cannot go to production')
        codes = [str(c) for c in chosen.get('versionCodes', [])]
        top = max(int(c) for c in codes)
        current = listed.get(PRODUCTION, {}).get('releases', [])
        live = [int(c) for r in current for c in r.get('versionCodes', [])]
        if live and top <= max(live):
            raise PlayError(f'Production already holds versionCode {max(live)} ({"; ".join(describe_release(r) for r in current)}); '
                            f'{top} is not newer. Use rollout to change a release already on production')
        serving = [r for r in current if r.get('status') == 'completed']
        if percent < 100 and not serving:
            raise PlayError("Play allows no staged rollout for an app's first production release: use rollout 100")
        gaps = play.eu_gaps(edit, PRODUCTION)
        if gaps is None:
            raise PlayError('Production has no country list. Set Test and release > Production > Countries / regions '
                            '(at least every EU state) in Play Console first')
        if gaps:
            raise PlayError(f'Production is not available in {", ".join(gaps)}. The EU geo-blocking rule needs every '
                            'EU state: add them in Play Console > Test and release > Production > Countries / regions')
        release = {'name': chosen.get('name') or f'{codes[0]}', 'versionCodes': codes}
        if chosen.get('releaseNotes'):
            release['releaseNotes'] = copy.deepcopy(chosen['releaseNotes'])
        if percent == 100:
            release['status'] = 'completed'
            releases = [release]
        else:
            release['status'] = 'inProgress'
            release['userFraction'] = round(percent / 100, 4)
            releases = [release] + [copy.deepcopy(r) for r in serving[:1]]
        lines = [f'promote {describe_release(chosen)} from {source} to production at {percent:g}%']
        lines += [f'production now: {describe_release(r)}' for r in current] or ['production now: no releases']
        lines += [f'production after: {describe_release(r)}' + (f' at {r["userFraction"]:.0%}' if r.get('userFraction') else '')
                  for r in releases]
        notes = current_notes(release)
        lines.append(f"What's new {NOTES_LANGUAGE}: " + (f'{notes_length(notes)} characters, from the {source} release'
                                                         if notes else 'none'))
        play.call('PUT', f'edits/{edit}/tracks/{PRODUCTION}', {'track': PRODUCTION, 'releases': releases})
        play.call('POST', f'edits/{edit}:validate')
        if dry_run:
            return lines, 'dry run: Play validated the release; nothing was committed'
        commit_edit(play, edit, bool(not_sent_for_review),
                    'Run promote --dry-run or read production before trying again')
        committed = True
    finally:
        if not committed:
            play.discard_edit(edit)
    fresh = reread_production(play, lines)
    landed = [r for r in fresh if holds(r, codes[0])]
    if not landed or landed[0].get('status') != release['status']:
        raise VerifyError('The commit succeeded, but re-reading production through a fresh edit shows '
                          f'{"; ".join(describe_release(r) for r in fresh) or "no releases"}', lines)
    sent = ('committed, not sent for review: send it from Play Console > Publishing overview'
            if not_sent_for_review else 'committed and sent for review; it goes live once Google approves it')
    return lines, sent


def rollout(play, action, dry_run=False, not_sent_for_review=False):
    """Change production's staged rollout: a percentage (raise it), complete, halt or resume.

    Acts on the one release that is inProgress or halted; the completed release serving everyone
    else is kept, and dropped only when the staged one completes.
    """
    action = str(action).strip().lower()
    percent = None if action in ('complete', 'halt', 'resume') else parse_percent(action)
    edit = play.open_edit()
    committed = False
    try:
        body = copy.deepcopy(next((t for t in play.call('GET', f'edits/{edit}/tracks').get('tracks', [])
                                   if t.get('track') == PRODUCTION), {'track': PRODUCTION, 'releases': []}))
        staged = [r for r in body.get('releases', []) if r.get('status') in STAGED]
        if len(staged) != 1:
            held = '; '.join(describe_release(r) for r in body.get('releases', [])) or 'no releases'
            raise PlayError(f'Production has no staged rollout to change (it has {held})')
        target = staged[0]
        before = describe_release(target) + (f' at {target["userFraction"]:.0%}' if target.get('userFraction') else '')
        if target['status'] == 'halted' and not target.get('userFraction') and action not in ('halt', 'resume'):
            raise PlayError(f'{before} is a halted full release: resume it, or promote a newer build')
        if action == 'complete' or percent == 100:
            target['status'] = 'completed'
            target.pop('userFraction', None)
            body['releases'] = [target]
        elif action == 'halt':
            if target['status'] == 'halted':
                return [f'production: {before}'], 'already halted'
            target['status'] = 'halted'
        elif action == 'resume':
            if target['status'] != 'halted':
                return [f'production: {before}'], 'not halted; nothing to resume'
            target['status'] = 'inProgress' if target.get('userFraction') else 'completed'
            if target['status'] == 'completed':
                body['releases'] = [target]
        else:
            fraction = round(percent / 100, 4)
            if fraction <= float(target.get('userFraction') or 0):
                raise PlayError(f'{before}: a rollout only goes up; give more than '
                                f'{float(target.get("userFraction") or 0):.0%}, or halt it')
            target['userFraction'] = fraction
            target['status'] = 'inProgress'
        after = describe_release(target) + (f' at {target["userFraction"]:.0%}' if target.get('userFraction') else '')
        lines = [f'production: {before} -> {after}']
        play.call('PUT', f'edits/{edit}/tracks/{PRODUCTION}', body)
        play.call('POST', f'edits/{edit}:validate')
        if dry_run:
            return lines, 'dry run: Play validated the change; nothing was committed'
        commit_edit(play, edit, bool(not_sent_for_review),
                    'Run rollout --dry-run or read production before trying again')
        committed = True
    finally:
        if not committed:
            play.discard_edit(edit)
    code = str(target['versionCodes'][0])
    landed = [r for r in reread_production(play, lines) if holds(r, code)]
    if not landed or landed[0].get('status') != target['status'] or \
            landed[0].get('userFraction') != target.get('userFraction'):
        raise VerifyError('The commit succeeded, but re-reading production through a fresh edit shows '
                          f'{describe_release(landed[0]) if landed else "the release gone"}', lines)
    return lines, 'committed; a fresh edit shows the change'


LISTING_DIR = MOBILE_DIR / 'store-listing'
TEXT_LIMITS = {'title': 30, 'shortDescription': 80, 'fullDescription': 4000}
IMAGE_TYPES = ['icon', 'featureGraphic', 'phoneScreenshots']
PNG_SIGNATURE = b'\x89PNG\r\n\x1a\n'


def png_size(data):
    """(width, height) from a PNG's IHDR chunk, or None when the bytes aren't a PNG."""
    if len(data) < 24 or data[:8] != PNG_SIGNATURE or data[12:16] != b'IHDR':
        return None
    return int.from_bytes(data[16:20], 'big'), int.from_bytes(data[20:24], 'big')


def load_listing(listing_dir=LISTING_DIR, language=None):
    """Read and validate listing.json and its images. Raises PlayError listing every problem."""
    listing_dir = Path(listing_dir)
    try:
        data = json.loads((listing_dir / 'listing.json').read_text())
    except (OSError, ValueError) as error:
        raise PlayError(f'Cannot read {listing_dir / "listing.json"}: {error}') from None
    problems = []
    text = {}
    for field, limit in TEXT_LIMITS.items():
        value = data.get(field)
        if not isinstance(value, str) or not value.strip():
            problems.append(f'{field} is missing')
            continue
        if len(value) > limit:
            problems.append(f'{field} is {len(value)} characters, over the {limit} limit')
        text[field] = value
    shots = data.get('screenshots')
    if not isinstance(shots, list):
        shots = []
    if not 2 <= len(shots) <= 8:
        problems.append(f'{len(shots)} phone screenshots; Play takes 2 to 8')
    wanted = [('icon', 'icon.png'), ('featureGraphic', 'feature-graphic.png')]
    wanted += [('phoneScreenshots', shot.get('file') if isinstance(shot, dict) else None) for shot in shots]
    images = {kind: [] for kind in IMAGE_TYPES}
    for kind, name in wanted:
        if not isinstance(name, str) or not name:
            problems.append(f'a {kind} entry has no file')
            continue
        path = listing_dir / name
        try:
            content = path.read_bytes()
        except OSError:
            problems.append(f'{name} does not exist')
            continue
        size = png_size(content)
        if size is None:
            problems.append(f'{name} is not a PNG')
            continue
        width, height = size
        if kind == 'icon' and size != (512, 512):
            problems.append(f'{name} is {width}x{height}; the icon must be 512x512')
        elif kind == 'featureGraphic' and size != (1024, 500):
            problems.append(f'{name} is {width}x{height}; the feature graphic must be 1024x500')
        elif kind == 'phoneScreenshots' and not (320 <= min(size) and max(size) <= 3840 and max(size) <= 2.3 * min(size)):
            problems.append(f'{name} is {width}x{height}; screenshots need sides of 320-3840 px and at most 2.3:1')
        images[kind].append({'file': name, 'data': content, 'sha256': hashlib.sha256(content).hexdigest()})
    if problems:
        raise PlayError('Store listing is not valid:\n  ' + '\n  '.join(problems))
    return {'language': language or data.get('language') or 'en-US', 'text': text, 'images': images}


def read_live_listing(play, edit, language):
    try:
        listing = play.call('GET', f'edits/{edit}/listings/{language}')
    except PlayError as error:
        if error.status != 404:
            raise
        listing = {}
    images = {kind: play.call('GET', f'edits/{edit}/listings/{language}/{kind}').get('images', [])
              for kind in IMAGE_TYPES}
    return {'listing': listing, 'images': images}


def compare_listing(local, live):
    """Fields and image types that differ, each with what a person needs to read about it."""
    text = {}
    for field in TEXT_LIMITS:
        old, new = live['listing'].get(field, ''), local['text'][field]
        if old != new:
            text[field] = (old, new)
    images = {}
    for kind in IMAGE_TYPES:
        remote = [(image.get('sha256') or '').lower() for image in live['images'].get(kind, [])]
        mine = local['images'][kind]
        rows = []
        for index in range(max(len(remote), len(mine))):
            name = mine[index]['file'] if index < len(mine) else f'live image {index + 1}'
            if index >= len(remote):
                rows.append((name, 'added'))
            elif index >= len(mine):
                rows.append((name, 'removed'))
            else:
                rows.append((name, 'same' if remote[index] == mine[index]['sha256'] else 'changed'))
        if any(state != 'same' for _, state in rows):
            images[kind] = rows
        else:
            images[kind] = None
    return {'text': text, 'images': images}


def describe_differences(play, local, differences, max_diff_lines=24):
    lines = [f'Store listing {local["language"]} for {play.package} (live on Play vs local):']
    for field in TEXT_LIMITS:
        if field not in differences['text']:
            lines.append(f'{field}: same')
            continue
        old, new = differences['text'][field]
        lines.append(f'{field}: changed ({len(old)} -> {len(new)} characters)')
        diff = list(difflib.unified_diff(old.splitlines(), new.splitlines(), 'live', 'local', n=0, lineterm=''))
        shown = [line for line in diff if not line.startswith('@@')]
        for line in shown[:max_diff_lines]:
            lines.append('    ' + (line if len(line) <= 160 else line[:157] + '...'))
        if len(shown) > max_diff_lines:
            lines.append(f'    ... {len(shown) - max_diff_lines} more diff lines')
    for kind in IMAGE_TYPES:
        rows = differences['images'][kind]
        if rows is None:
            lines.append(f'{kind}: same ({len(local["images"][kind])})')
            continue
        lines.append(f'{kind}: differs')
        for index, (name, state) in enumerate(rows, 1):
            lines.append(f'    {index}. {name}: {state}')
    if not differences['text'] and not any(differences['images'].values()):
        lines.append('in sync')
    return lines


def listing_diff(play, local):
    edit = play.open_edit()
    try:
        live = read_live_listing(play, edit, local['language'])
    finally:
        play.discard_edit(edit)
    differences = compare_listing(local, live)
    return differences, describe_differences(play, local, differences)


def listing_publish(play, local, confirm, cancel_review=False):
    """Apply only what differs in one edit, commit it, then verify through a fresh edit."""
    if confirm != play.package:
        raise PlayError(f'--confirm must be the package name ({play.package}); nothing was sent to Play')
    language = local['language']
    edit = play.open_edit()
    committed = False
    try:
        live = read_live_listing(play, edit, language)
        differences = compare_listing(local, live)
        lines = describe_differences(play, local, differences)
        changed_images = [kind for kind in IMAGE_TYPES if differences['images'][kind] is not None]
        if not differences['text'] and not changed_images:
            return lines, 'nothing to publish'
        if differences['text']:
            body = {'language': language, **local['text']}
            if live['listing'].get('video'):
                body['video'] = live['listing']['video']
            play.call('PUT', f'edits/{edit}/listings/{language}', body)
        for kind in changed_images:
            play.call('DELETE', f'edits/{edit}/listings/{language}/{kind}')
            for image in local['images'][kind]:
                uploaded = play.call('POST', f'edits/{edit}/listings/{language}/{kind}', upload=image['data'],
                                     content_type='image/png', timeout=300)
                sha = (uploaded.get('image', {}).get('sha256') or '').lower()
                if sha and sha != image['sha256']:
                    raise PlayError(f'Play reports a different SHA-256 for {image["file"]}')
        play.call('POST', f'edits/{edit}:validate')
        commit_edit(play, edit, retry_hint='Run `listing diff` to see the live state before publishing again',
                    cancel_review=cancel_review)
        committed = True
    finally:
        if not committed:
            play.discard_edit(edit)
    after, _ = listing_diff(play, local)
    if after['text'] or any(after['images'].values()):
        left = list(after['text']) + [kind for kind, rows in after['images'].items() if rows]
        raise VerifyError('The commit succeeded, but re-reading Play through a fresh edit still differs from '
                          'local in: ' + ', '.join(left) + '. Run `listing diff` to compare again', lines)
    return lines, 'committed; a fresh edit matches local text and image SHA-256s'


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest='command', required=True)
    version = commands.add_parser('version')
    version.add_argument('--config', type=Path, default=MOBILE_DIR / 'src-tauri/tauri.conf.json')
    version.add_argument('--tag')
    version.add_argument('--version-code')
    version.add_argument('--notes', choices=['required', 'optional'],
                         help="Also find the version's What's new file (required: fail without one) and "
                              'report it as notes_file; a file that exists must be valid either way')
    version.add_argument('--notes-dir', type=Path, default=WHATS_NEW_DIR)
    check = commands.add_parser('notes-check', help="Validate What's new files: one version's (which must "
                                                     'exist), or every file in the folder')
    check.add_argument('--version')
    check.add_argument('--notes-dir', type=Path, default=WHATS_NEW_DIR)
    for name in ['highest', 'next-code', 'upload', 'geo-check', 'notes', 'promote', 'rollout']:
        sub = commands.add_parser(name)
        sub.add_argument('--service-account', type=Path, required=True)
        sub.add_argument('--package', default=PACKAGE)
    nxt = commands.choices['next-code']
    nxt.add_argument('--version', required=True)
    nxt.add_argument('--version-code', type=int, required=True)
    nxt.add_argument('--version-code-source', required=True)
    nxt.add_argument('--newer-than-testers', action='store_true',
                     help='Fail unless --version is above every release on a track other than internal')
    nxt.add_argument('--movable', action='store_true',
                     help='Let a set code move to the next free one too (internal builds)')
    up = commands.choices['upload']
    up.add_argument('--aab', type=Path, required=True)
    up.add_argument('--track', required=True)
    up.add_argument('--status', choices=['draft', 'completed'], default='draft')
    up.add_argument('--version-code', type=int, required=True)
    up.add_argument('--release-name', required=True)
    up.add_argument('--notes-file', type=Path, help="The release's What's new (validated before any request)")
    up.add_argument('--expected-aab-sha256', help='Reject changed bytes before opening a Play edit')
    cancel_help = ('Commit even while something is in Google\'s review: Play withdraws it and sends it again '
                   'with this change, so its review starts over (default: refuse and commit nothing)')
    up.add_argument('--cancel-review', action='store_true', help=cancel_help)
    nts = commands.choices['notes']
    nts.description = set_release_notes.__doc__
    nts.add_argument('--track', required=True, help='Testing track id(s), comma-separated; production is refused')
    nts.add_argument('--version', help="App version: picks whats-new/<version>.txt and, without "
                                       "--version-code, the tag release named '<version> (<code>)'")
    nts.add_argument('--version-code', type=int, help='The versionCode of the release(s) to change')
    nts.add_argument('--notes-file', type=Path, help="Text to set instead of the version's whats-new file")
    nts.add_argument('--notes-dir', type=Path, default=WHATS_NEW_DIR)
    nts.add_argument('--dry-run', action='store_true', help='Read only: print what would change, commit nothing')
    nts.add_argument('--cancel-review', action='store_true', help=cancel_help)
    pro = commands.choices['promote']
    pro.description = promote.__doc__
    pro.add_argument('--version-code', type=int, help='The build to release (default: the newest completed '
                                                       'release on --from-track)')
    pro.add_argument('--from-track', default='alpha', help='The testing track it was released on (default alpha)')
    pro.add_argument('--rollout', default='100', help='Percent of users: 100 releases to everyone (default); '
                                                      'less is a staged rollout (not for the first release)')
    pro.add_argument('--dry-run', action='store_true', help='Play validates the release; nothing is committed')
    pro.add_argument('--not-sent-for-review', action='store_true',
                     help='Commit without sending for review (Play asks for this when Play Console holds '
                          'unsent changes); then send it from Publishing overview')
    rol = commands.choices['rollout']
    rol.description = rollout.__doc__
    rol.add_argument('action', help='A higher percentage (for example 50), complete, halt or resume')
    rol.add_argument('--dry-run', action='store_true', help='Play validates the change; nothing is committed')
    rol.add_argument('--not-sent-for-review', action='store_true', help='As for promote')
    store = commands.add_parser('listing', help='diff (default, read-only) or publish the store listing')
    store.add_argument('action', nargs='?', choices=['diff', 'publish'], default='diff')
    store.add_argument('--service-account', type=Path, required=True)
    store.add_argument('--package', default=PACKAGE)
    store.add_argument('--listing-dir', type=Path, default=LISTING_DIR)
    store.add_argument('--language', help="Default: listing.json's language, else en-US")
    store.add_argument('--confirm', help='publish only: the package name, to show you mean the live store page')
    store.add_argument('--cancel-review', action='store_true', help='publish only: ' + cancel_help)
    args = parser.parse_args(argv)
    try:
        if args.command == 'listing':
            if args.action == 'publish' and args.confirm != args.package:
                raise PlayError(f'listing publish needs --confirm {args.package}; nothing was sent to Play')
            local = load_listing(args.listing_dir, args.language)
            store_play = Play.from_file(args.service_account, package=args.package)
            if args.action == 'diff':
                print('\n'.join(listing_diff(store_play, local)[1]))
            else:
                try:
                    lines, result = listing_publish(store_play, local, args.confirm, args.cancel_review)
                except VerifyError as error:
                    print('\n'.join(error.lines))
                    raise
                print('\n'.join(lines))
                print(f'Publish: {result}')
            return 0
        if args.command == 'notes':
            notes_play = Play.from_file(args.service_account, package=args.package)
            try:
                lines, result = set_release_notes(notes_play, args.track, args.version, args.version_code,
                                                  args.notes_file, args.notes_dir, args.dry_run, args.cancel_review)
            except VerifyError as error:
                print('\n'.join(error.lines))
                raise
            print('\n'.join(lines))
            print(f'Notes: {result}')
            return 0
        if args.command in ('promote', 'rollout'):
            production_play = Play.from_file(args.service_account, package=args.package)
            try:
                if args.command == 'promote':
                    lines, result = promote(production_play, args.version_code, args.from_track, args.rollout,
                                            args.dry_run, args.not_sent_for_review)
                else:
                    lines, result = rollout(production_play, args.action, args.dry_run, args.not_sent_for_review)
            except VerifyError as error:
                print('\n'.join(error.lines))
                raise
            print('\n'.join(lines))
            print(f'{args.command.capitalize()}: {result}')
            return 0
        if args.command == 'notes-check':
            if args.version:
                notes = find_notes(args.version, args.notes_dir, required=True)
                print(f'{shown(notes["path"])}: {notes_length(notes["text"])} of {NOTES_LIMIT} characters')
                return 0
            lines, problems = check_notes_dir(args.notes_dir)
            print('\n'.join(lines))
            for problem in problems:
                print(problem, file=sys.stderr)
            return 1 if problems else 0
        if args.command == 'version':
            result = resolve_version(args.config, args.tag, args.version_code)
            if args.notes:
                notes = find_notes(result['version'], args.notes_dir, required=args.notes == 'required')
                result['notes_file'] = notes['path'] if notes else None
                result['notes_characters'] = notes_length(notes['text']) if notes else None
            print(json.dumps(result))
        elif args.command == 'highest':
            print(highest(Play.from_file(args.service_account, package=args.package)))
        elif args.command == 'next-code':
            print(json.dumps(choose_version_code(Play.from_file(args.service_account, package=args.package),
                                                 args.version, args.version_code, args.version_code_source,
                                                 args.newer_than_testers, args.movable)))
        elif args.command == 'geo-check':
            lines, problems = geo_check(Play.from_file(args.service_account, package=args.package))
            print('\n'.join(lines))
            if problems:
                for problem in problems:
                    print(f'EU geo-blocking: {problem}', file=sys.stderr)
                return 1
        else:
            notes = load_notes(args.notes_file) if args.notes_file else None
            result = upload(Play.from_file(args.service_account, package=args.package), args.aab,
                            args.track, args.status, args.version_code, args.release_name, notes, args.expected_aab_sha256,
                            args.cancel_review)
            print(json.dumps(result, indent=2))
    except (PlayError, OSError, ValueError, subprocess.SubprocessError) as error:
        print(f'Play {args.command} failed: {error}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
